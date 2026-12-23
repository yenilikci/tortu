//! Shows what is filling your disk as a terminal aquarium and helps you clean it up safely

use std::{
    cmp::Reverse,
    env,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::SystemTime,
};

use clap::{Parser, Subcommand};
use history::{History, Record};

mod animal;
mod app;
mod canvas;
mod format;
mod history;
mod noise;
mod scan;
mod scene;
mod tank;
mod theme;
mod ui;

#[cfg(not(unix))]
compile_error!("tortu supports macOS and Linux only");

/// Shows what is filling your disk as a terminal aquarium and helps you clean it up safely
#[derive(Parser)]
#[command(version, about, args_conflicts_with_subcommands = true)]
struct Cli {
    /// The folder to show as an aquarium.
    #[arg(default_value = ".")]
    folder: PathBuf,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// List what is in a folder, largest first.
    Scan {
        /// The folder to scan.
        #[arg(default_value = ".")]
        folder: PathBuf,
    },
    /// Save the sizes in your home folder, to see later what grew.
    ///
    /// Keeps one record a day of the files and folders of 10 MB or more. The
    /// records stay on this computer.
    Record,
}

/// Errors this program reports to the user.
#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("cannot scan {}: {source}", format::printable(path.as_os_str()))]
    Scan { path: PathBuf, source: io::Error },
    #[error("cannot show {}: {source}", format::printable(path.as_os_str()))]
    Show { path: PathBuf, source: io::Error },
    #[error("cannot find your home folder")]
    NoHome,
    #[error("cannot use the records in {}: {source}", format::printable(path.as_os_str()))]
    History { path: PathBuf, source: io::Error },
    #[error("cannot write the output: {0}")]
    Output(#[from] io::Error),
}

fn main() -> ExitCode {
    let (out, notes) = (&mut io::stdout().lock(), &mut io::stderr().lock());
    let cli = Cli::parse();
    let result = match cli.command {
        Some(Command::Scan { folder }) => list(&folder, out, notes),
        Some(Command::Record) => record(out, notes),
        None => app::run(&cli.folder).map_err(|source| Error::Show {
            path: cli.folder,
            source,
        }),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        // The reader has what it wanted, as in `tortu scan | head`.
        Err(Error::Output(err)) if err.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(notes, "error: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Scans `folder` to the end.
fn measure(folder: &Path) -> Result<(Vec<scan::Entry>, Vec<scan::Skipped>), Error> {
    let scan = scan::start(folder).map_err(|source| Error::Scan {
        path: folder.to_path_buf(),
        source,
    })?;
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    for event in &scan.events {
        match event {
            scan::Event::Entry(entry) => entries.push(entry),
            scan::Event::Skipped(item) => skipped.push(item),
        }
    }
    Ok((entries, skipped))
}

/// Writes the entries of `folder` to `out`, and what was left out to `notes`.
fn list(folder: &Path, out: &mut impl Write, notes: &mut impl Write) -> Result<(), Error> {
    let (mut entries, skipped) = measure(folder)?;
    entries.sort_by_key(|entry| Reverse(entry.bytes));

    let now = SystemTime::now();
    for entry in &entries {
        let (size, age) = (format::size(entry.bytes), format::age(entry.modified, now));
        writeln!(out, "{size:>8}  {age:<9}  {}", format::name(entry))?;
    }
    let total = entries.iter().map(|entry| entry.bytes).sum();
    writeln!(out, "{:>8}  {:<9}  total", format::size(total), "")?;

    if !skipped.is_empty() {
        writeln!(notes, "\nNot counted ({}):", skipped.len())?;
        for item in &skipped {
            let path = format::printable(item.path.as_os_str());
            writeln!(notes, "  {path}: {}", item.reason)?;
        }
    }
    Ok(())
}

/// Saves today's sizes and writes how the total changed to `out`.
fn record(out: &mut impl Write, notes: &mut impl Write) -> Result<(), Error> {
    let home = env::home_dir().ok_or(Error::NoHome)?;
    writeln!(notes, "Scanning {}", format::printable(home.as_os_str()))?;
    let (entries, skipped) = measure(&home)?;
    let record = Record::new(&home, entries, skipped);

    let xdg = env::var_os("XDG_DATA_HOME");
    let folder = history::data_folder(&home, xdg, cfg!(target_os = "macos"));
    let history = History { folder };
    let today = jiff::ZonedDateTime::now().date();
    let previous = history
        .save(today, &record)
        .and_then(|()| history.before(today))
        .map_err(|source| Error::History {
            path: history.folder.clone(),
            source,
        })?;

    let total = record.total();
    writeln!(out, "Your home folder takes {}.", format::size(total))?;
    match &previous.record {
        Some((day, old)) => {
            let change = format::change(old.total(), total);
            writeln!(out, "Since {day}: {change}")?;
            if old.unreadable != record.unreadable {
                let note = "The change is not exact: access differed between the days.";
                writeln!(notes, "{note}")?;
            }
        }
        None => writeln!(out, "This is the first record. Run it again another day.")?,
    }
    for (path, error) in &previous.damaged {
        let path = format::printable(path.as_os_str());
        writeln!(notes, "Ignored a damaged record, {path}: {error}")?;
    }
    if !record.unreadable.is_empty() {
        let count = record.unreadable.len();
        let hint = "`tortu scan ~` lists them.";
        writeln!(notes, "Not counted: {count} unreadable. {hint}")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
