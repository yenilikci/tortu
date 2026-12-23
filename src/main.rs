//! Shows what is filling your disk as a terminal aquarium and helps you clean it up safely

use std::{
    cmp::Reverse,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::SystemTime,
};

use clap::{Parser, Subcommand};

mod format;
mod scan;

#[cfg(not(unix))]
compile_error!("tortu supports macOS and Linux only");

/// Shows what is filling your disk as a terminal aquarium and helps you clean it up safely
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List what is in a folder, largest first.
    Scan {
        /// The folder to scan.
        #[arg(default_value = ".")]
        folder: PathBuf,
    },
}

/// Errors this program reports to the user.
#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("cannot scan {}: {source}", format::printable(path.as_os_str()))]
    Scan { path: PathBuf, source: io::Error },
    #[error("cannot write the output: {0}")]
    Output(#[from] io::Error),
}

fn main() -> ExitCode {
    let Command::Scan { folder } = Cli::parse().command;
    match list(&folder, &mut io::stdout().lock(), &mut io::stderr().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        // The reader has what it wanted, as in `tortu scan | head`.
        Err(Error::Output(err)) if err.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Writes the entries of `folder` to `out`, and what was left out to `notes`.
fn list(folder: &Path, out: &mut impl Write, notes: &mut impl Write) -> Result<(), Error> {
    let events = scan::start(folder).map_err(|source| Error::Scan {
        path: folder.to_path_buf(),
        source,
    })?;
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    for event in events {
        match event {
            scan::Event::Entry(entry) => entries.push(entry),
            scan::Event::Skipped(item) => skipped.push(item),
        }
    }
    entries.sort_by_key(|entry| Reverse(entry.bytes));

    let now = SystemTime::now();
    for entry in &entries {
        writeln!(
            out,
            "{:>8}  {:<9}  {}{}",
            format::size(entry.bytes),
            format::age(entry.modified, now),
            format::printable(&entry.name),
            if entry.is_dir { "/" } else { "" },
        )?;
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
