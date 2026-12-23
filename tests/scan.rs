//! Runs the program the way a user does.

use std::{
    fs::{self, Permissions},
    io,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};

use tempfile::{TempDir, tempdir};

fn tortu_scan(folder: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tortu"));
    command.arg("scan").arg(folder);
    command
}

/// The exit status, and the text on standard output and standard error.
fn run(folder: &Path) -> (bool, String, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = tortu_scan(folder).output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (status.success(), text(stdout), text(stderr))
}

/// A folder with a small file and a larger subfolder.
fn sample() -> TempDir {
    let root = tempdir().unwrap();
    fs::write(root.path().join("small"), [7; 10]).unwrap();
    fs::create_dir(root.path().join("large")).unwrap();
    fs::write(root.path().join("large/file"), vec![7; 500_000]).unwrap();
    root
}

#[test]
fn lists_the_largest_entry_first_and_the_total_last() {
    let root = sample();

    let (success, out, err) = run(root.path());

    assert!(success);
    // Every row starts its age at column 10 and its name at column 21.
    let rows: Vec<_> = out
        .lines()
        .map(|line| (line[10..21].trim_end(), &line[21..]))
        .collect();
    assert_eq!(
        rows,
        [("today", "large/"), ("today", "small"), ("", "total")]
    );
    assert_eq!(err, "");
}

#[test]
fn lists_what_it_could_not_read_on_standard_error() {
    let root = sample();
    let large = root.path().join("large");
    fs::set_permissions(&large, Permissions::from_mode(0o000)).unwrap();

    let (success, _, err) = run(root.path());
    fs::set_permissions(&large, Permissions::from_mode(0o700)).unwrap();

    assert!(success);
    assert!(err.contains("Not counted (1):"), "{err}");
    assert!(err.contains("large: Permission denied"), "{err}");
}

#[test]
fn never_prints_control_characters_from_a_name() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("a\u{1b}[31mred"), "").unwrap();

    let (_, out, _) = run(root.path());

    assert!(out.contains("a\u{FFFD}[31mred"), "{out}");
}

#[test]
fn fails_with_a_message_when_the_folder_is_missing() {
    let root = tempdir().unwrap();

    let (success, out, err) = run(&root.path().join("missing"));

    assert!(!success);
    assert_eq!(out, "");
    assert!(err.starts_with("error: cannot scan "), "{err}");
    assert!(err.contains("missing: No such file"), "{err}");
}

#[test]
fn is_quiet_when_the_reader_stops_early() {
    let root = sample();
    let (reader, writer) = io::pipe().unwrap();
    drop(reader);

    let output = tortu_scan(root.path()).stdout(writer).output().unwrap();

    assert!(output.status.success());
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
}
