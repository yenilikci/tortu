//! Runs `tortu record` and `tortu summary` on a home folder made for the test.

use std::{
    fs::{self, Permissions},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use tempfile::{TempDir, tempdir};

mod common;

use common::{DATA, records};

/// The exit status, and the text on standard output and standard error.
fn record(home: &Path) -> (bool, String, String) {
    run("record", home)
}

fn run(command: &str, home: &Path) -> (bool, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_tortu"))
        .arg(command)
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

/// The names of the files next to the records, in order.
fn files(home: &Path) -> Vec<String> {
    let files = fs::read_dir(records(home)).unwrap();
    let mut names: Vec<_> = files
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn saves_the_first_record() {
    let home = home(&[]);

    let (success, out, err) = record(home.path());

    assert!(success, "{err}");
    assert!(out.starts_with("Your home folder takes 12.0 MB."), "{out}");
    assert!(out.contains("There is no older record"), "{out}");
    let files = files(home.path());
    assert_eq!(files.len(), 1);
    let text = fs::read_to_string(records(home.path()).join(&files[0])).unwrap();
    let paths: Vec<_> = text
        .lines()
        .skip(1)
        .map(|line| line.split('\t').nth(1).unwrap())
        .collect();
    assert_eq!(paths, ["", "work/", "work/video"]);
    assert_eq!(text.lines().last().unwrap().split('\t').count(), 3);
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

#[test]
fn a_summary_scans_in_the_background_once() {
    let home = tempdir().unwrap();
    fs::write(home.path().join("video"), vec![7; 12_000_000]).unwrap();

    let (success, out, err) = run("summary", home.path());

    assert!(success, "{err}");
    assert_eq!(out, "There is no record of your home folder yet.\n");
    assert!(err.contains("Scanning in the background"), "{err}");
    let end = Instant::now() + Duration::from_secs(30);
    while files(home.path()).contains(&"scanning".into()) {
        assert!(Instant::now() < end, "the scan did not finish");
        thread::sleep(Duration::from_millis(20));
    }

    let (success, out, err) = run("summary", home.path());

    assert!(success, "{err}");
    assert!(
        out.starts_with("Your home folder took 12.0 MB on "),
        "{out}"
    );
    assert!(out.contains("There is no older record"), "{out}");
    assert_eq!(err, "", "the record is of today");
}

#[test]
fn a_summary_shows_the_newest_two_records() {
    let home = home(&[
        ("2020-01-01.tsv", "tortu-history 1\n20000000\t\n"),
        ("2020-01-02.tsv", "broken"),
        (
            "2020-01-03.tsv",
            "tortu-history 1\n1020000000\t\n1000000000\tfilms\n",
        ),
        ("2020-01-04.tsv", "broken"),
        ("scanning", ""),
    ]);
    let before = files(home.path());

    let (success, out, err) = run("summary", home.path());

    assert!(success, "{err}");
    let lines: Vec<_> = out.lines().collect();
    assert_eq!(
        lines,
        [
            "Your home folder took 1.0 GB on 2020-01-03.",
            "Since 2020-01-01: +1.0 GB",
            "  +1.0 GB  ~/films",
        ]
    );
    assert_eq!(err.matches("Ignored a damaged record").count(), 2, "{err}");
    assert!(!err.contains("Scanning"), "another scan is running: {err}");
    assert_eq!(files(home.path()), before);
}

#[test]
fn tells_when_the_disk_is_full_if_the_records_grow_steadily() {
    let home = home(&[]);
    let today = jiff::ZonedDateTime::now().date();
    for (ago, bytes) in [(9, 9_000_000), (6, 9_500_000), (3, 10_000_000)] {
        let day = today.checked_sub(jiff::ToSpan::days(ago)).unwrap();
        let text = format!("tortu-history 1\n{bytes}\t\n");
        fs::write(records(home.path()).join(format!("{day}.tsv")), text).unwrap();
    }

    // The first one saves the record of today, and then there are enough.
    for command in ["record", "summary"] {
        let (success, out, err) = run(command, home.path());

        assert!(success, "{err}");
        let start = "At the pace of the last 30 days, the disk ";
        assert!(out.lines().last().unwrap().starts_with(start), "{out}");
    }
}

#[test]
fn a_summary_fails_when_the_records_cannot_be_used() {
    let home = tempdir().unwrap();
    fs::write(home.path().join(DATA.0), "in the way").unwrap();

    let (success, _, err) = run("summary", home.path());

    assert!(!success);
    assert!(err.contains("error: cannot use the records in "), "{err}");
}

#[test]
fn a_summary_says_when_it_cannot_start_a_scan() {
    let home = home(&[("2020-01-01.tsv", "tortu-history 1\n20000000\t\n")]);
    let folder = records(home.path());
    fs::set_permissions(&folder, Permissions::from_mode(0o500)).unwrap();

    let (success, out, err) = run("summary", home.path());
    fs::set_permissions(&folder, Permissions::from_mode(0o700)).unwrap();

    assert!(!success);
    assert!(out.contains(" took 20.0 MB on 2020-01-01."), "{out}");
    assert!(err.contains("error: cannot use the records in "), "{err}");
}
