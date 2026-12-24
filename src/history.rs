//! Keeps one record a day of what takes the most space, so a later run can
//! tell what grew.
//!
//! A record is a text file. The first line names the format, and every other
//! line holds a size in bytes, a path relative to the home folder and the time
//! of the newest change, with tabs between them. A folder has a slash after its
//! path. The empty path is the total, and `-` marks what could not be read.

use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::{OsStr, OsString},
    fmt::Write as _,
    fs::{self, DirBuilder, File},
    io::{self, BufRead, BufReader, Write as _},
    ops::Bound,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::DirBuilderExt,
    },
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use jiff::civil::Date;
use tempfile::NamedTempFile;

use crate::scan::{Entry, Large, SkipReason, Skipped};

const HEADER: &str = "tortu-history 2";
/// Has no times, and does not mark folders.
const FIRST_HEADER: &str = "tortu-history 1";
/// After this time a background scan must have failed, so another may start.
const LONGEST_SCAN: Duration = Duration::from_secs(60 * 60);

/// What a record knows about a file or folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Fact {
    pub(crate) bytes: u64,
    is_dir: bool,
    /// The newest change, in seconds after the start of 1970.
    modified: Option<u64>,
}

impl Fact {
    pub(crate) fn new(bytes: u64) -> Self {
        Self {
            bytes,
            ..Self::default()
        }
    }

    pub(crate) fn modified(&self) -> Option<SystemTime> {
        let time = Duration::from_secs(self.modified?);
        SystemTime::UNIX_EPOCH.checked_add(time)
    }
}

/// The sizes of one day.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Record {
    /// Each large file and folder. The empty path is the total.
    pub(crate) sizes: BTreeMap<PathBuf, Fact>,
    /// What could not be read, and so is missing from the sizes.
    pub(crate) unreadable: BTreeSet<PathBuf>,
}

impl Record {
    /// Makes a record from a scan of `home`.
    pub(crate) fn new(home: &Path, entries: &[Entry], skipped: &[Skipped]) -> Self {
        let relative = |path: &Path| path.strip_prefix(home).unwrap_or(path).to_path_buf();
        let total = entries.iter().map(|entry| entry.bytes).sum();
        let large = entries.iter().flat_map(|entry| &entry.large);
        let fact = |item: &Large| Fact {
            bytes: item.bytes,
            is_dir: item.is_dir,
            modified: item.modified.map(seconds),
        };
        Self {
            sizes: large
                .map(|item| (relative(&item.path), fact(item)))
                .chain([(PathBuf::new(), Fact::new(total))])
                .collect(),
            unreadable: skipped
                .iter()
                .filter(|item| matches!(item.reason, SkipReason::Unreadable(_)))
                .map(|item| relative(&item.path))
                .collect(),
        }
    }

    /// The part of the record at `path` and below it.
    pub(crate) fn inside(&self, path: &Path) -> Self {
        let sizes = self.sizes.range(path.to_path_buf()..);
        let unreadable = self.unreadable.range(path.to_path_buf()..);
        Self {
            sizes: sizes
                .take_while(|(it, _)| it.starts_with(path))
                .map(|(it, fact)| (it.clone(), *fact))
                .collect(),
            unreadable: unreadable
                .take_while(|it| it.starts_with(path))
                .cloned()
                .collect(),
        }
    }

    pub(crate) fn total(&self) -> u64 {
        let total = self.sizes.get(Path::new(""));
        total.map(|it| it.bytes).unwrap_or_default()
    }

    /// Whether `path` is a folder. The first version of the format tells it
    /// only through what is inside.
    pub(crate) fn is_dir(&self, path: &Path) -> bool {
        let after = (Bound::Excluded(path), Bound::Unbounded);
        let mut after = self.sizes.range::<Path, _>(after);
        self.sizes.get(path).is_some_and(|it| it.is_dir)
            || after.next().is_some_and(|(it, _)| it.starts_with(path))
    }

    fn to_text(&self) -> String {
        let mut text = format!("{HEADER}\n");
        for (path, fact) in &self.sizes {
            let slash = if fact.is_dir { "/" } else { "" };
            // Writing to a string cannot fail.
            let _ = write!(text, "{}\t{}{slash}", fact.bytes, encode(path));
            if let Some(modified) = fact.modified {
                let _ = write!(text, "\t{modified}");
            }
            text.push('\n');
        }
        for path in &self.unreadable {
            let _ = writeln!(text, "-\t{}", encode(path));
        }
        text
    }

    /// Reads what [`Self::to_text`] wrote, or returns the number of the first
    /// line that is wrong.
    fn from_text(text: &str) -> Result<Self, usize> {
        let mut lines = text.lines().zip(1_usize..);
        if !matches!(lines.next(), Some((HEADER | FIRST_HEADER, _))) {
            return Err(1);
        }
        let mut record = Self::default();
        for (line, number) in lines {
            record.add_line(line).ok_or(number)?;
        }
        Ok(record)
    }

    fn add_line(&mut self, line: &str) -> Option<()> {
        let mut parts = line.split('\t');
        let (size, path) = (parts.next()?, parts.next()?);
        let modified = parts.next().map(str::parse).transpose().ok()?;
        let name = path.strip_suffix('/');
        let place = decode(name.unwrap_or(path))?;
        if size == "-" {
            self.unreadable.insert(place);
        } else {
            let fact = Fact {
                bytes: size.parse().ok()?,
                is_dir: name.is_some(),
                modified,
            };
            self.sizes.insert(place, fact);
        }
        Some(())
    }
}

/// The folder that holds the records.
#[derive(Debug)]
pub(crate) struct History {
    pub(crate) folder: PathBuf,
}

/// The first usable record of some days.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub(crate) record: Option<(Date, Record)>,
    /// Records that came before it and could not be used, and why.
    pub(crate) damaged: Vec<(PathBuf, io::Error)>,
}

impl History {
    /// The records of the user with this home folder.
    pub(crate) fn of(home: &Path) -> Self {
        let xdg = env::var_os("XDG_DATA_HOME");
        let folder = data_folder(home, xdg, cfg!(target_os = "macos"));
        Self {
            folder: folder.join("tortu/history"),
        }
    }

    /// Saves the record of `date`, and replaces an earlier one of that day.
    ///
    /// # Errors
    ///
    /// Returns an error if the folder or the file cannot be written. An
    /// earlier record is still complete then.
    pub(crate) fn save(&self, date: Date, record: &Record) -> io::Result<()> {
        self.create_folder()?;
        // Written elsewhere and then renamed, so no record is ever half done.
        // The temporary file starts out readable by the user only.
        let mut file = NamedTempFile::new_in(&self.folder)?;
        file.write_all(record.to_text().as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(self.file(date))?;
        // This scan is done, whoever started it. Without a mark, there is
        // nothing to remove.
        let _ = fs::remove_file(self.mark());
        Ok(())
    }

    /// Names of files are private, so only the user may read the records.
    fn create_folder(&self) -> io::Result<()> {
        let mut folder = DirBuilder::new();
        folder.recursive(true).mode(0o700).create(&self.folder)
    }

    /// A file that is there while a scan runs in the background.
    fn mark(&self) -> PathBuf {
        self.folder.join("scanning")
    }

    /// Marks that a background scan starts, or returns false if one is running
    /// already. Every new terminal window may ask for one.
    ///
    /// # Errors
    ///
    /// Returns an error if the folder or the mark cannot be written.
    pub(crate) fn claim_scan(&self) -> io::Result<bool> {
        self.create_folder()?;
        let started = fs::metadata(self.mark()).and_then(|mark| mark.modified());
        let age = started.ok().and_then(|time| time.elapsed().ok());
        if age.is_some_and(|age| age > LONGEST_SCAN) {
            fs::remove_file(self.mark())?;
        }
        match File::create_new(self.mark()) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
            mark => mark.map(|_| true),
        }
    }

    /// Finds the newest record of the days that `is_wanted` accepts. Neither a
    /// damaged record nor a missing folder is an error.
    ///
    /// # Errors
    ///
    /// Returns an error if the folder cannot be listed.
    pub(crate) fn newest(&self, is_wanted: impl Fn(&Date) -> bool) -> io::Result<Found> {
        let days = self.days()?.into_iter().rev();
        Ok(self.first(days.filter(is_wanted)))
    }

    /// Finds the oldest record, in the same way as [`Self::newest`].
    ///
    /// # Errors
    ///
    /// Returns an error if the folder cannot be listed.
    pub(crate) fn oldest(&self, is_wanted: impl Fn(&Date) -> bool) -> io::Result<Found> {
        let days = self.days()?.into_iter();
        Ok(self.first(days.filter(is_wanted)))
    }

    /// The days that have a record.
    fn days(&self) -> io::Result<BTreeSet<Date>> {
        let mut days = BTreeSet::new();
        let files = match fs::read_dir(&self.folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(days),
            files => files?,
        };
        for file in files {
            days.extend(day_of(&file?.file_name()));
        }
        Ok(days)
    }

    /// The size of the home folder on each day after `day`. Damaged records are
    /// left out.
    ///
    /// # Errors
    ///
    /// Returns an error if the folder cannot be listed.
    pub(crate) fn totals_after(&self, day: Date) -> io::Result<Vec<(Date, u64)>> {
        let days = self.days()?.into_iter().filter(|it| *it > day);
        let total = |day: Date| Some((day, read_total(&self.file(day))?));
        Ok(days.filter_map(total).collect())
    }

    fn file(&self, day: Date) -> PathBuf {
        self.folder.join(format!("{day}.tsv"))
    }

    /// Reads the records until one is usable.
    fn first(&self, days: impl Iterator<Item = Date>) -> Found {
        let mut found = Found::default();
        for day in days {
            let path = self.file(day);
            match read(&path) {
                Ok(record) => {
                    found.record = Some((day, record));
                    break;
                }
                Err(error) => found.damaged.push((path, error)),
            }
        }
        found
    }
}

/// The home folder without symbolic links. If there is none, this is `/`, where
/// a user has no records and no Trash.
pub(crate) fn home() -> PathBuf {
    let home = env::home_dir().and_then(|home| fs::canonicalize(home).ok());
    home.unwrap_or("/".into())
}

/// Where this system keeps the data of programs. `xdg` is `XDG_DATA_HOME`,
/// which counts only as a full path.
pub(crate) fn data_folder(home: &Path, xdg: Option<OsString>, is_macos: bool) -> PathBuf {
    match xdg.map(PathBuf::from).filter(|path| path.is_absolute()) {
        _ if is_macos => home.join("Library/Application Support"),
        Some(xdg) => xdg,
        None => home.join(".local/share"),
    }
}

/// Seconds after the start of 1970, or 0 for an earlier time.
fn seconds(time: SystemTime) -> u64 {
    let since = time.duration_since(SystemTime::UNIX_EPOCH);
    since.unwrap_or_default().as_secs()
}

/// The day in a file name like `2026-12-24.tsv`, or nothing for other files.
fn day_of(name: &OsStr) -> Option<Date> {
    let name = name.to_str()?.strip_suffix(".tsv")?;
    // Other ways to write the same day are not from this program.
    name.parse()
        .ok()
        .filter(|day: &Date| day.to_string() == name)
}

fn read(path: &Path) -> io::Result<Record> {
    Record::from_text(&fs::read_to_string(path)?).map_err(|line| {
        let message = format!("line {line} is not valid");
        io::Error::new(io::ErrorKind::InvalidData, message)
    })
}

/// Reads only the total, which is on the first line after the name of the
/// format. A record can have many thousand lines.
fn read_total(path: &Path) -> Option<u64> {
    let lines = BufReader::new(File::open(path).ok()?).lines().take(2);
    let start = lines.collect::<io::Result<Vec<_>>>().ok()?.join("\n");
    let record = Record::from_text(&start).ok()?;
    record.sizes.get(Path::new("")).map(|total| total.bytes)
}

/// Writes a path as one line of text. Control characters, `%` and bytes that
/// are not UTF-8 become `%` and two hexadecimal digits.
fn encode(path: &Path) -> String {
    let mut text = String::new();
    for chunk in path.as_os_str().as_bytes().utf8_chunks() {
        for c in chunk.valid().chars() {
            if c.is_ascii_control() || c == '%' {
                let _ = write!(text, "%{:02X}", u32::from(c));
            } else {
                text.push(c);
            }
        }
        for byte in chunk.invalid() {
            let _ = write!(text, "%{byte:02X}");
        }
    }
    text
}

/// Reads what [`encode`] wrote.
fn decode(text: &str) -> Option<PathBuf> {
    let mut parts = text.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let (code, rest) = part.split_at_checked(2)?;
        bytes.push(u8::from_str_radix(code, 16).ok()?);
        bytes.extend(rest.as_bytes());
    }
    Some(OsString::from_vec(bytes).into())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use jiff::civil::date;
    use tempfile::tempdir;

    use super::*;
    use crate::scan::Stamp;

    fn record(total: u64) -> Record {
        Record {
            sizes: [(PathBuf::new(), Fact::new(total))].into(),
            unreadable: BTreeSet::new(),
        }
    }

    fn history(root: &Path) -> History {
        History {
            folder: root.join("data/history"),
        }
    }

    #[test]
    fn a_record_holds_paths_below_home_and_the_total() {
        let disk = Large {
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_millis(7500)),
            ..Large::example("/home/work/disk", 20)
        };
        let entries = vec![
            Entry {
                name: "work".into(),
                is_dir: true,
                bytes: 30,
                modified: None,
                large: vec![Large::example("/home/work/", 30), disk],
                stamp: Stamp::default(),
            },
            Entry {
                name: "note".into(),
                is_dir: false,
                bytes: 5,
                modified: None,
                large: Vec::new(),
                stamp: Stamp::default(),
            },
        ];
        let denied = SkipReason::Unreadable(io::ErrorKind::PermissionDenied.into());
        let skipped = [
            ("/home/locked", denied),
            ("/home/usb", SkipReason::OtherDisk),
        ]
        .map(|(path, reason)| Skipped {
            path: path.into(),
            reason,
        });

        let record = Record::new(Path::new("/home"), &entries, &skipped);

        assert_eq!(record.total(), 35);
        assert_eq!(record.unreadable, ["locked".into()].into());
        let text = record.to_text();
        let lines: Vec<_> = text.lines().skip(1).collect();
        assert_eq!(
            lines,
            ["35\t", "30\twork/", "20\twork/disk\t7", "-\tlocked"]
        );
        let modified = record.sizes[Path::new("work/disk")].modified();
        assert_eq!(
            modified,
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(7))
        );
        assert_eq!(record.sizes[Path::new("work")].modified(), None);
    }

    #[test]
    fn reads_the_first_version_of_the_format() {
        let text = "tortu-history 1\n35\t\n30\twork\n9\twork-2\n20\twork/disk\n";
        let record = Record::from_text(text).unwrap();

        assert_eq!(record.total(), 35);
        let folders = ["work", "work/disk", "work-2", "missing"];
        let folders = folders.map(|path| record.is_dir(Path::new(path)));
        assert_eq!(folders, [true, false, false, false]);
        let record = Record::from_text("tortu-history 2\n30\twork/\t5\n").unwrap();
        assert!(record.is_dir(Path::new("work")), "all in it is small");
    }

    #[test]
    fn reads_back_every_name_a_disk_can_hold() {
        let names: [&[u8]; 6] = [
            b"plain/file.txt",
            b"tab\tand\nline",
            b"100%25",
            b"\x1b[31mred",
            b"not utf-8 \xff\xfe",
            "İstanbul 🐟".as_bytes(),
        ];
        let paths = names.map(|name| PathBuf::from(OsStr::from_bytes(name)));
        let record = Record {
            sizes: paths.iter().cloned().zip((1..).map(Fact::new)).collect(),
            unreadable: paths.into(),
        };

        let text = record.to_text();

        assert_eq!(text.lines().count(), 1 + 6 + 6);
        assert!(text.contains("İstanbul 🐟"), "{text}");
        assert_eq!(Record::from_text(&text), Ok(record));
    }

    #[test]
    fn names_the_first_line_that_is_wrong() {
        for (text, line) in [
            ("", 1),
            ("tortu-history 3\n", 1),
            ("tortu-history 1\n5\ta\nno tab\n", 3),
            ("tortu-history 1\nmany\ta\n", 2),
            ("tortu-history 1\n5\ta%4\n", 2),
            ("tortu-history 1\n5\ta%zz\n", 2),
            ("tortu-history 1\n5\ta%1é\n", 2),
            ("tortu-history 2\n5\ta\t1\n5\ta\tlater\n", 3),
        ] {
            assert_eq!(Record::from_text(text), Err(line), "{text}");
        }
    }

    #[test]
    fn saves_one_private_file_a_day() {
        let root = tempdir().unwrap();
        let history = history(root.path());
        let day = date(2026, 12, 24);

        history.save(day, &record(1)).unwrap();
        history.save(day, &record(2)).unwrap();

        let files: Vec<_> = fs::read_dir(&history.folder).unwrap().collect();
        assert_eq!(files.len(), 1);
        let file = history.folder.join("2026-12-24.tsv");
        assert_eq!(read(&file).unwrap(), record(2));
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(&history.folder), 0o700);
    }

    #[test]
    fn one_background_scan_runs_at_a_time() {
        let root = tempdir().unwrap();
        let history = history(root.path());

        assert!(history.claim_scan().unwrap());
        assert!(!history.claim_scan().unwrap());

        history.save(date(2026, 12, 24), &record(1)).unwrap();
        assert!(history.claim_scan().unwrap(), "the first one is done");

        let hours_ago = SystemTime::now() - LONGEST_SCAN * 2;
        let mark = File::options().write(true).open(history.mark()).unwrap();
        mark.set_modified(hours_ago).unwrap();
        assert!(history.claim_scan().unwrap(), "the second one failed");
        assert!(!history.claim_scan().unwrap());
    }

    #[test]
    fn finds_nothing_before_the_first_record() {
        let root = tempdir().unwrap();
        let newest = history(root.path()).newest(|_| true).unwrap();
        assert_eq!(newest.record, None);

        fs::create_dir(root.path().join("data")).unwrap();
        fs::write(history(root.path()).folder, "in the way").unwrap();
        assert!(history(root.path()).newest(|_| true).is_err());
    }

    #[test]
    fn finds_the_newest_usable_record() {
        let root = tempdir().unwrap();
        let history = history(root.path());
        for (day, total) in [(1, 10), (2, 20), (3, 30), (4, 40)] {
            history.save(date(2026, 12, day), &record(total)).unwrap();
        }
        let damaged = history.folder.join("2026-12-03.tsv");
        fs::write(&damaged, "tortu-history 1\nbroken").unwrap();
        fs::write(history.folder.join("notes.tsv"), "").unwrap();

        let newest = history.newest(|day| day.day() < 4).unwrap();

        assert_eq!(newest.record, Some((date(2026, 12, 2), record(20))));
        assert_eq!(newest.damaged.len(), 1);
        assert_eq!(newest.damaged[0].0, damaged);
        assert_eq!(newest.damaged[0].1.to_string(), "line 2 is not valid");
        let none = history.newest(|day| day.day() < 1).unwrap();
        assert_eq!(none.record, None);
    }

    #[test]
    fn reads_the_totals_of_some_days() {
        let root = tempdir().unwrap();
        let history = history(root.path());
        for (day, total) in [(1, 10), (2, 20), (3, 30), (4, 40), (5, 50)] {
            history.save(date(2026, 12, day), &record(total)).unwrap();
        }
        // One is damaged, one has no total, and one has another name.
        fs::write(history.file(date(2026, 12, 3)), "tortu-history 1\n").unwrap();
        fs::write(history.file(date(2026, 12, 4)), [0xff, 0xff]).unwrap();
        fs::rename(
            history.file(date(2026, 12, 5)),
            history.folder.join("20261205.tsv"),
        )
        .unwrap();

        let totals = history.totals_after(date(2026, 12, 1)).unwrap();

        assert_eq!(totals, [(date(2026, 12, 2), 20)]);
    }

    #[test]
    fn keeps_data_where_the_system_expects_it() {
        let folder = |xdg: Option<&str>, is_macos| {
            data_folder(Path::new("/home"), xdg.map(OsString::from), is_macos)
        };
        let macos = Path::new("/home/Library/Application Support");
        let linux = Path::new("/home/.local/share");
        assert_eq!(folder(Some("/data"), true), macos);
        assert_eq!(folder(None, false), linux);
        assert_eq!(folder(Some("relative"), false), linux);
        assert_eq!(folder(Some("/data"), false), Path::new("/data"));
    }
}
