//! Runs `tortu record` on a home folder made for the test.

use std::{
    fs::{self, Permissions},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

use tempfile::{TempDir, tempdir};

/// The first folder below home on the way to the records, and the rest.
const DATA: (&str, &str) = if cfg!(target_os = "macos") {
    ("Library", "Application Support/tortu/history")
} else {
    (".local", "share/tortu/history")
};

fn records(home: &Path) -> PathBuf {
    home.join(DATA.0).join(DATA.1)
}

/// The exit status, and the text on standard output and standard error.
fn record(home: &Path) -> (bool, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_tortu"))
        .arg("record")
        .env("HOME", home)
        .env_remove("XDG_DATA_HOME")
        .output()
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (
        output.status.success(),
        text(output.stdout),
        text(output.stderr),
    )
}

/// A home folder with one large file, and old records with the given text.
fn home(old: &[(&str, &str)]) -> TempDir {
    let home = tempdir().unwrap();
    fs::create_dir(home.path().join("work")).unwrap();
    fs::write(home.path().join("work/video"), vec![7; 12_000_000]).unwrap();
    fs::create_dir_all(records(home.path())).unwrap();
    for (name, text) in old {
        fs::write(records(home.path()).join(name), text).unwrap();
    }
    home
}

#[test]
fn saves_the_first_record() {
    let home = home(&[]);

    let (success, out, err) = record(home.path());

    assert!(success, "{err}");
    assert!(out.starts_with("Your home folder takes 12.0 MB."), "{out}");
    assert!(out.contains("This is the first record."), "{out}");
    let files: Vec<_> = fs::read_dir(records(home.path())).unwrap().collect();
    assert_eq!(files.len(), 1);
    let text = fs::read_to_string(files[0].as_ref().unwrap().path()).unwrap();
    let paths: Vec<_> = text
        .lines()
        .skip(1)
        .map(|line| line.split_once('\t').unwrap().1)
        .collect();
    assert_eq!(paths, ["", "work", "work/video"]);
}

#[test]
fn compares_with_the_newest_usable_record() {
    let old = "tortu-history 1\n82000000\t\n60000000\told/film\n60000000\told\n";
    let home = home(&[("2020-01-01.tsv", old), ("2020-01-02.tsv", "broken")]);
    fs::write(home.path().join("work/disk"), vec![7; 50_000_000]).unwrap();

    let (success, out, err) = record(home.path());

    assert!(success, "{err}");
    let lines: Vec<_> = out.lines().skip(1).collect();
    assert_eq!(
        lines,
        [
            "Since 2020-01-01: -19.9 MB",
            " +50.0 MB  ~/work/disk",
            " -60.0 MB  ~/old/film",
        ],
        "{out}"
    );
    assert!(err.contains("2020-01-02.tsv: line 1 is not valid"), "{err}");
}

#[test]
fn a_locked_folder_does_not_count_as_a_change() {
    let old = "tortu-history 1\n42000000\t\n30000000\tlocked\n";
    let home = home(&[("2020-01-01.tsv", old)]);
    let locked = home.path().join("locked");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, Permissions::from_mode(0o000)).unwrap();

    let (success, out, err) = record(home.path());
    fs::set_permissions(&locked, Permissions::from_mode(0o700)).unwrap();

    assert!(success, "{err}");
    assert!(!out.contains("locked"), "{out}");
    assert!(err.contains("Left out of the change: 1, "), "{err}");
    assert!(err.contains("Not counted: 1 "), "{err}");
}

#[test]
fn fails_when_the_records_cannot_be_saved() {
    let home = tempdir().unwrap();
    fs::write(home.path().join(DATA.0), "in the way").unwrap();

    let (success, out, err) = record(home.path());

    assert!(!success);
    assert_eq!(out, "");
    assert!(err.contains("error: cannot use the records in "), "{err}");
}
