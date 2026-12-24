//! The daily record of the home folder, and what changed since another day.

use std::{
    env,
    io::{self, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use jiff::civil::Date;

use crate::{
    Error, forecast, format,
    growth::{Baseline, Comparison},
    history::{Found, History, Record},
    measure,
};

/// How many files and folders the report names at most.
const GROWN: usize = 5;
const SHRUNK: usize = 3;

/// The home folder and its records.
struct Home {
    path: PathBuf,
    history: History,
}

impl Home {
    fn find() -> Result<Self, Error> {
        let path = env::home_dir().ok_or(Error::NoHome)?;
        let history = History::of(&path);
        Ok(Self { path, history })
    }

    /// Starts `tortu record` in the background, or returns false if it runs
    /// already.
    fn start_scan(&self) -> io::Result<bool> {
        if !self.history.claim_scan()? {
            return Ok(false);
        }
        let mut record = Command::new(env::current_exe()?);
        // In a group of its own, so that it goes on when the terminal closes.
        record.arg("record").process_group(0);
        // Not in the current folder, which may be on a disk to eject.
        record.current_dir(&self.path);
        record.stdin(Stdio::null());
        record.stdout(Stdio::null()).stderr(Stdio::null());
        // Nothing waits for it, because this program ends first.
        record.spawn()?;
        Ok(true)
    }

    /// Writes when the disk is full, if the records are enough to tell.
    fn write_forecast(&self, out: &mut impl Write) -> io::Result<()> {
        forecast::tell(&self.path, &self.history).map_or(Ok(()), |it| writeln!(out, "{it}"))
    }

    fn error(&self, source: io::Error) -> Error {
        let path = self.history.folder.clone();
        Error::History { path, source }
    }
}

/// Saves today's sizes, and writes what changed since the record before to
/// `out`.
pub(crate) fn record(out: &mut impl Write, notes: &mut impl Write) -> Result<(), Error> {
    let home = Home::find()?;
    let path = format::printable(home.path.as_os_str());
    writeln!(notes, "Scanning {path}")?;
    let (entries, skipped) = measure(&home.path)?;
    let record = Record::new(&home.path, &entries, &skipped);

    let today = today();
    let previous = home
        .history
        .save(today, &record)
        .and_then(|()| home.history.newest(|day| *day < today))
        .map_err(|source| home.error(source))?;

    let total = format::size(record.total());
    writeln!(out, "Your home folder takes {total}.")?;
    write_changes(&home.path, &previous, &record, out, notes)?;
    home.write_forecast(out)?;
    if !record.unreadable.is_empty() {
        let count = record.unreadable.len();
        let hint = "`tortu scan ~` lists them.";
        writeln!(notes, "Not counted: {count} unreadable. {hint}")?;
    }
    Ok(())
}

/// Writes what the newest record tells, without a scan. If it is not of today,
/// a scan starts in the background, so this never takes long.
pub(crate) fn summary(out: &mut impl Write, notes: &mut impl Write) -> Result<(), Error> {
    let home = Home::find()?;
    let find = |is_wanted: &dyn Fn(&Date) -> bool| {
        let newest = home.history.newest(is_wanted);
        newest.map_err(|source| home.error(source))
    };
    let today = today();
    let newest = find(&|day| *day <= today)?;
    if let Some((day, record)) = &newest.record {
        let total = format::size(record.total());
        writeln!(out, "Your home folder took {total} on {day}.")?;
        let previous = find(&|it| it < day)?;
        write_changes(&home.path, &previous, record, out, notes)?;
        home.write_forecast(out)?;
    } else {
        writeln!(out, "There is no record of your home folder yet.")?;
    }
    write_damaged(&newest, notes)?;

    let is_current = newest.record.is_some_and(|(day, _)| day == today);
    if !is_current && home.start_scan().map_err(|source| home.error(source))? {
        writeln!(notes, "Scanning in the background for the next summary.")?;
    }
    Ok(())
}

/// The newest record before today. The aquarium works without one, so nothing
/// here is an error.
pub(crate) fn baseline() -> Option<Baseline> {
    let home = Home::find().ok()?;
    let today = today();
    let newest = home.history.newest(|day| *day < today).ok()?;
    let (day, record) = newest.record?;
    Baseline::new(&home.path, day, record).ok()
}

pub(crate) fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// Writes what changed from the previous record to `record`.
fn write_changes(
    home: &Path,
    previous: &Found,
    record: &Record,
    out: &mut impl Write,
    notes: &mut impl Write,
) -> io::Result<()> {
    match &previous.record {
        Some((day, old)) => write_change(home, *day, &Comparison::new(old, record), out, notes)?,
        None => writeln!(out, "There is no older record to compare it with yet.")?,
    }
    write_damaged(previous, notes)
}

fn write_damaged(newest: &Found, notes: &mut impl Write) -> io::Result<()> {
    for (path, error) in &newest.damaged {
        let path = format::printable(path.as_os_str());
        writeln!(notes, "Ignored a damaged record, {path}: {error}")?;
    }
    Ok(())
}

fn write_change(
    home: &Path,
    day: Date,
    comparison: &Comparison<'_>,
    out: &mut impl Write,
    notes: &mut impl Write,
) -> io::Result<()> {
    let (before, after) = comparison.total();
    writeln!(out, "Since {day}: {}", format::change(before, after))?;
    let (grown, shrunk) = (comparison.grown(), comparison.shrunk());
    let grown = grown
        .iter()
        .take(GROWN)
        .map(|it| (it, format::change(0, it.bytes)));
    let shrunk = shrunk
        .iter()
        .take(SHRUNK)
        .map(|it| (it, format::change(it.bytes, 0)));
    for (it, change) in grown.chain(shrunk) {
        let path = format::folder(&home.join(it.path), Some(home));
        writeln!(out, "{change:>9}  {path}")?;
    }
    if comparison.left_out > 0 {
        let count = comparison.left_out;
        let why = "only one of the two scans could read them.";
        writeln!(notes, "Left out of the change: {count}, because {why}")?;
    }
    Ok(())
}
