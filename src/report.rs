//! The daily record of the home folder, and what changed since another day.

use std::{
    env,
    io::{self, Write},
    path::{Path, PathBuf},
};

use jiff::civil::Date;

use crate::{
    Error, format,
    growth::Comparison,
    history::{self, History, Newest, Record},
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
        let xdg = env::var_os("XDG_DATA_HOME");
        let folder = history::data_folder(&path, xdg, cfg!(target_os = "macos"));
        let history = History { folder };
        Ok(Self { path, history })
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
    let record = Record::new(&home.path, entries, skipped);

    let today = jiff::ZonedDateTime::now().date();
    let previous = home
        .history
        .save(today, &record)
        .and_then(|()| home.history.newest(|day| *day < today))
        .map_err(|source| home.error(source))?;

    let total = format::size(record.total());
    writeln!(out, "Your home folder takes {total}.")?;
    write_changes(&home.path, &previous, &record, out, notes)?;
    if !record.unreadable.is_empty() {
        let count = record.unreadable.len();
        let hint = "`tortu scan ~` lists them.";
        writeln!(notes, "Not counted: {count} unreadable. {hint}")?;
    }
    Ok(())
}

/// Writes what changed from the previous record to `record`.
fn write_changes(
    home: &Path,
    previous: &Newest,
    record: &Record,
    out: &mut impl Write,
    notes: &mut impl Write,
) -> io::Result<()> {
    match &previous.record {
        Some((day, old)) => write_change(home, *day, &Comparison::new(old, record), out, notes)?,
        None => writeln!(out, "This is the first record. Run it again another day.")?,
    }
    for (path, error) in &previous.damaged {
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
