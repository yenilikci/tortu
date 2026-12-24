//! Runs the aquarium in a real terminal, and without one.

use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
};

use tempfile::tempdir;

mod common;

/// Opens the aquarium in a new terminal, which the program `script` makes.
fn in_a_terminal(folder: &Path, size: &str) -> Command {
    let tortu = env!("CARGO_BIN_EXE_tortu");
    let line = format!("stty {size}; exec '{tortu}' '{}'", folder.display());
    let mut command = Command::new("script");
    if cfg!(target_os = "macos") {
        command.args(["-q", "/dev/null", "sh", "-c", &line]);
    } else {
        command.args(["-qec", &line, "/dev/null"]);
    }
    command.env("TERM", "xterm-256color").env("HOME", folder);
    command.env_remove("XDG_DATA_HOME");
    command
}

#[test]
fn swims_until_the_user_quits_and_leaves_the_terminal_clean() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("fish.txt"), vec![7; 21_000_000]).unwrap();
    let records = common::records(root.path());
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("2020-01-01.tsv"), "tortu-history 1\n0\t\n").unwrap();
    let mut child = in_a_terminal(root.path(), "cols 100 rows 30")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut keys = child.stdin.take().unwrap();
    let mut screen = child.stdout.take().unwrap();

    // The name appears when the scan is done. Then the animals swim a little,
    // the aquarium shows an earlier day, and the user quits.
    let mut steps = [("fish.txt", "\t["), ("2020-01-01, ", "q")].into_iter();
    let mut next = steps.next();
    let mut shown = Vec::new();
    let mut part = [0; 4096];
    loop {
        let count = screen.read(&mut part).unwrap_or(0);
        if count == 0 {
            break;
        }
        shown.extend_from_slice(&part[..count]);
        let text = String::from_utf8_lossy(&shown);
        if let Some((sign, answer)) = next
            && text.contains(sign)
            && shown.len() > 200_000
        {
            keys.write_all(answer.as_bytes()).unwrap();
            next = steps.next();
        }
    }

    assert!(child.wait().unwrap().success());
    let text = String::from_utf8_lossy(&shown);
    assert!(text.contains("+21.0 MB"), "it did not show what grew");
    let (enter, leave) = (text.find("\u{1b}[?1049h"), text.rfind("\u{1b}[?1049l"));
    assert!(
        enter.is_some() && enter < leave,
        "the screen did not come back"
    );
}

#[test]
fn fails_with_a_message_without_a_terminal_or_a_folder() {
    let root = tempdir().unwrap();
    for (folder, expected) in [
        (root.path().to_path_buf(), "the aquarium needs a terminal"),
        (root.path().join("missing"), "No such file"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_tortu"))
            .arg(folder)
            .stdin(Stdio::null())
            .output()
            .unwrap();

        let error = String::from_utf8(output.stderr).unwrap();
        assert!(!output.status.success());
        assert!(error.starts_with("error: cannot show "), "{error}");
        assert!(error.contains(expected), "{error}");
    }
}
