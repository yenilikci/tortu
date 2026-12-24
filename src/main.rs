//! Shows what is filling your disk as a terminal aquarium and helps you clean it up safely

use std::{
    cmp::Reverse,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::SystemTime,
};

use clap::{Parser, Subcommand};

mod animal;
mod app;
mod basket;
mod canvas;
mod copies;
mod forecast;
mod format;
mod growth;
mod history;
mod noise;
mod past;
mod report;
mod review;
mod scan;
mod scene;
mod search;
mod tank;
mod theme;
mod trash;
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
    /// Save the sizes in your home folder, and show what grew since another day.
    ///
    /// Keeps one record a day of the files and folders of 10 MB or more. The
    /// records stay on this computer.
    Record,
    /// Show at once what the last record tells, for the start of a terminal.
    ///
    /// If there is no record of today yet, one is made in the background.
    Summary,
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
        Some(Command::Record) => report::record(out, notes),
        Some(Command::Summary) => report::summary(out, notes),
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

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
