//! Keeps one record a day of what takes the most space, so a later run can
//! tell what grew.
//!
//! A record is a text file. The first line names the format, and every other
//! line holds a size in bytes, a tab and a path relative to the home folder.
//! The empty path is the total, and `-` marks what could not be read.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{OsStr, OsString},
    fmt::Write as _,
    fs::{self, DirBuilder, File},
    io::{self, Write as _},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::DirBuilderExt,
    },
    path::{Path, PathBuf},
    time::Duration,
};

use jiff::civil::Date;
use tempfile::NamedTempFile;

use crate::scan::{Entry, SkipReason, Skipped};

const HEADER: &str = "tortu-history 1";
/// After this time a background scan must have failed, so another may start.
const LONGEST_SCAN: Duration = Duration::from_secs(60 * 60);

/// The sizes of one day.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Record {
    /// Bytes of each large file and folder. The empty path is the total.
    pub(crate) sizes: BTreeMap<PathBuf, u64>,
    /// What could not be read, and so is missing from the sizes.
    pub(crate) unreadable: BTreeSet<PathBuf>,
}

impl Record {
    /// Makes a record from a scan of `home`.
    pub(crate) fn new(home: &Path, entries: &[Entry], skipped: &[Skipped]) -> Self {
        let relative = |path: &Path| path.strip_prefix(home).unwrap_or(path).to_path_buf();
        let total = entries.iter().map(|entry| entry.bytes).sum();
        let large = entries.iter().flat_map(|entry| &entry.large);
        Self {
            sizes: large
                .map(|item| (relative(&item.path), item.bytes))
                .chain([(PathBuf::new(), total)])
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
                .map(|(it, bytes)| (it.clone(), *bytes))
                .collect(),
            unreadable: unreadable
                .take_while(|it| it.starts_with(path))
                .cloned()
                .collect(),
        }
    }

    pub(crate) fn total(&self) -> u64 {
        self.sizes.get(Path::new("")).copied().unwrap_or_default()
    }

    fn to_text(&self) -> String {
        let mut text = format!("{HEADER}\n");
        for (path, bytes) in &self.sizes {
            // Writing to a string cannot fail.
            let _ = writeln!(text, "{bytes}\t{}", encode(path));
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
        if lines.next() != Some((HEADER, 1)) {
            return Err(1);
        }
        let mut record = Self::default();
        for (line, number) in lines {
            record.add_line(line).ok_or(number)?;
        }
        Ok(record)
    }

    fn add_line(&mut self, line: &str) -> Option<()> {
        let (size, path) = line.split_once('\t')?;
        let path = decode(path)?;
        if size == "-" {
            self.unreadable.insert(path);
        } else {
            self.sizes.insert(path, size.parse().ok()?);
        }
        Some(())
    }
}

/// The folder that holds the records.
pub(crate) struct History {
    pub(crate) folder: PathBuf,
}

/// The newest usable record of some days.
#[derive(Debug, Default)]
pub(crate) struct Newest {
    pub(crate) record: Option<(Date, Record)>,
    /// Newer records that could not be used, and why.
    pub(crate) damaged: Vec<(PathBuf, io::Error)>,
}

impl History {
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
        file.persist(self.folder.join(format!("{date}.tsv")))?;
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
    pub(crate) fn newest(&self, is_wanted: impl Fn(&Date) -> bool) -> io::Result<Newest> {
        let mut days = BTreeSet::new();
        let files = match fs::read_dir(&self.folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Newest::default()),
            files => files?,
        };
        for file in files {
            days.extend(day_of(&file?.file_name()).filter(&is_wanted));
        }
        let mut newest = Newest::default();
        for day in days.into_iter().rev() {
            let path = self.folder.join(format!("{day}.tsv"));
            match read(&path) {
                Ok(record) => {
                    newest.record = Some((day, record));
                    break;
                }
                Err(error) => newest.damaged.push((path, error)),
            }
        }
        Ok(newest)
    }
}

/// Where this system keeps the data of programs. `xdg` is `XDG_DATA_HOME`,
/// which counts only as a full path.
pub(crate) fn data_folder(home: &Path, xdg: Option<OsString>, is_macos: bool) -> PathBuf {
    let base = match xdg.map(PathBuf::from).filter(|path| path.is_absolute()) {
        _ if is_macos => home.join("Library/Application Support"),
        Some(xdg) => xdg,
        None => home.join(".local/share"),
    };
    base.join("tortu/history")
}

/// The day in a file name like `2026-12-24.tsv`, or nothing for other files.
fn day_of(name: &OsStr) -> Option<Date> {
    name.to_str()?.strip_suffix(".tsv")?.parse().ok()
}

fn read(path: &Path) -> io::Result<Record> {
    Record::from_text(&fs::read_to_string(path)?).map_err(|line| {
        let message = format!("line {line} is not valid");
        io::Error::new(io::ErrorKind::InvalidData, message)
    })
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
    use crate::scan::Large;

    fn record(total: u64) -> Record {
        Record {
            sizes: [(PathBuf::new(), total)].into(),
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
        let large = |path: &str, bytes| Large {
            path: path.into(),
            bytes,
        };
        let entries = vec![
            Entry {
                name: "work".into(),
                is_dir: true,
                bytes: 30,
                modified: None,
                large: vec![large("/home/work", 30), large("/home/work/disk", 20)],
            },
            Entry {
                name: "note".into(),
                is_dir: false,
                bytes: 5,
                modified: None,
                large: Vec::new(),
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
        assert_eq!(
            record.sizes,
            [("", 35), ("work", 30), ("work/disk", 20)]
                .map(|(path, bytes)| (path.into(), bytes))
                .into()
        );
        assert_eq!(record.unreadable, ["locked".into()].into());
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
            sizes: paths.iter().cloned().zip(1..).collect(),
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
            ("tortu-history 2\n", 1),
            ("tortu-history 1\n5\ta\nno tab\n", 3),
            ("tortu-history 1\nmany\ta\n", 2),
            ("tortu-history 1\n5\ta%4\n", 2),
            ("tortu-history 1\n5\ta%zz\n", 2),
            ("tortu-history 1\n5\ta%1é\n", 2),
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

        let hours_ago = std::time::SystemTime::now() - LONGEST_SCAN * 2;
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
    fn keeps_data_where_the_system_expects_it() {
        let folder = |xdg: Option<&str>, is_macos| {
            data_folder(Path::new("/home"), xdg.map(OsString::from), is_macos)
        };
        let macos = Path::new("/home/Library/Application Support/tortu/history");
        let linux = Path::new("/home/.local/share/tortu/history");
        assert_eq!(folder(Some("/data"), true), macos);
        assert_eq!(folder(None, false), linux);
        assert_eq!(folder(Some("relative"), false), linux);
        assert_eq!(
            folder(Some("/data"), false),
            Path::new("/data/tortu/history")
        );
    }
}
