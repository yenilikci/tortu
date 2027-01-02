//! Moves files and folders to the Trash of the system. Nothing here deletes
//! them: a move that fails leaves them where they are.
//!
//! On macOS, a program of the system does it. On Linux, the Trash is a folder
//! with rules: <https://specifications.freedesktop.org/trash-spec/latest/>.

use std::{
    ffi::OsString,
    fmt::Write as _,
    fs::{self, DirBuilder, File},
    io::{self, Write as _},
    os::unix::{ffi::OsStrExt, fs::DirBuilderExt},
    path::{Path, PathBuf},
    process::Command,
};

use crate::history;

/// Comes with macOS since version 15.
const PROGRAM: &str = "/usr/bin/trash";

#[derive(Debug)]
pub(crate) struct Trash {
    pub(crate) folder: PathBuf,
    /// What moves things there, if the system has a program for it.
    pub(crate) program: Option<PathBuf>,
}

impl Trash {
    /// The Trash of the user. `xdg` is `XDG_DATA_HOME`.
    pub(crate) fn new(home: &Path, xdg: Option<OsString>, is_macos: bool) -> Self {
        if is_macos {
            return Self {
                folder: home.join(".Trash"),
                program: Some(PROGRAM.into()),
            };
        }
        let folder = history::data_folder(home, xdg, false).join("Trash");
        Self {
            folder: fs::canonicalize(&folder).unwrap_or(folder),
            program: None,
        }
    }

    /// Whether `path` is in the Trash, or in one that another disk or user has.
    pub(crate) fn has(&self, path: &Path) -> bool {
        let is_trash =
            |name: &[u8]| matches!(name, b".Trash" | b".Trashes") || name.starts_with(b".Trash-");
        let mut names = path.iter().map(OsStrExt::as_bytes);
        path.starts_with(&self.folder) || names.any(is_trash)
    }

    /// Moves `path`, which is a full path, to the Trash. A symbolic link moves
    /// itself, and not what it leads to.
    ///
    /// # Errors
    ///
    /// Returns an error if it could not be moved. It is still in its place then.
    pub(crate) fn take(&self, path: &Path) -> io::Result<()> {
        match &self.program {
            Some(program) => ask(program, path),
            None => self.put(path).map_err(explain),
        }
    }

    /// Moves `path` into the folder, with a note about where it comes from.
    fn put(&self, path: &Path) -> io::Result<()> {
        let (files, notes) = (self.folder.join("files"), self.folder.join("info"));
        for folder in [&files, &notes] {
            DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(folder)?;
        }
        let mut number = 1;
        let (place, note, mut file) = loop {
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            if number > 1 {
                name.push(format!(".{number}"));
            }
            let place = files.join(&name);
            name.push(".trashinfo");
            let note = notes.join(name);
            // Something without a note can be there too, and a move would
            // replace it.
            if fs::symlink_metadata(&place).is_err() {
                // The note reserves the name, so two programs never use one.
                match File::create_new(&note) {
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                    file => break (place, note, file?),
                }
            }
            number += 1;
        };
        let now = jiff::ZonedDateTime::now().strftime("%Y-%m-%dT%H:%M:%S");
        let text = format!("[Trash Info]\nPath={}\nDeletionDate={now}\n", encode(path));
        let result = file
            .write_all(text.as_bytes())
            .and_then(|()| fs::rename(path, place));
        if result.is_err() {
            // Nothing moved, so the note is wrong.
            let _ = fs::remove_file(note);
        }
        result
    }
}

/// Lets a program of the system move `path`.
fn ask(program: &Path, path: &Path) -> io::Result<()> {
    let too_old = |_| io::Error::other("this needs macOS 15 or newer");
    let output = Command::new(program).arg(path).output().map_err(too_old)?;
    let error = || io::Error::other(reason(&String::from_utf8_lossy(&output.stderr)).to_owned());
    output.status.success().then_some(()).ok_or_else(error)
}

/// Finds the sentence for the user in an error of macOS, which looks like
/// `[...] Error Domain=[...] Code=513 "[sentence]" UserInfo={[...]}`.
fn reason(error: &str) -> &str {
    let find = || {
        let (_, text) = error.split_once(" Code=")?;
        let (_, text) = text.split_once('"')?;
        Some(text.split_once("\" UserInfo")?.0)
    };
    find().unwrap_or("macOS did not move it")
}

fn explain(error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::CrossesDevices {
        return io::Error::new(error.kind(), "it is on another disk than the Trash");
    }
    error
}

/// Writes a path as in a web address, where everything but plain letters,
/// digits and a few signs becomes `%` and two hexadecimal digits.
fn encode(path: &Path) -> String {
    let mut text = String::new();
    for byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(byte) {
            text.push(char::from(*byte));
        } else {
            // Writing to a string cannot fail.
            let _ = write!(text, "%{byte:02X}");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use tempfile::{TempDir, tempdir};

    use super::*;

    /// A Trash in a temporary folder. No test uses the one of the user.
    fn trash() -> (Trash, TempDir) {
        let root = tempdir().unwrap();
        let trash = Trash::new(root.path(), None, false);
        (trash, root)
    }

    /// The names in a folder of the Trash.
    fn names(trash: &Trash, folder: &str) -> Vec<String> {
        let items = fs::read_dir(trash.folder.join(folder)).unwrap();
        let mut names: Vec<_> = items
            .map(|item| item.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn finds_the_trash_of_the_system() {
        let home = Path::new("/no/home");
        let macos = Trash::new(home, Some("/data".into()), true);
        assert_eq!(macos.folder, Path::new("/no/home/.Trash"));
        assert_eq!(macos.program.as_deref(), Some(Path::new(PROGRAM)));

        let linux = Trash::new(home, None, false);
        assert_eq!(linux.folder, Path::new("/no/home/.local/share/Trash"));
        assert_eq!(linux.program, None);
        let linux = Trash::new(home, Some("/no/data".into()), false);
        assert_eq!(linux.folder, Path::new("/no/data/Trash"));
    }

    #[test]
    fn moves_a_folder_with_everything_in_it_and_notes_where_it_was() {
        let (trash, root) = trash();
        let path = root.path().join("ü 100%");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("note"), "kept").unwrap();

        trash.take(&path).unwrap();

        assert!(!path.exists());
        let inside = trash.folder.join("files/ü 100%/note");
        assert_eq!(fs::read_to_string(inside).unwrap(), "kept");
        let note = trash.folder.join("info/ü 100%.trashinfo");
        let note = fs::read_to_string(note).unwrap();
        let lines: Vec<_> = note.lines().collect();
        assert_eq!(lines[0], "[Trash Info]");
        assert!(lines[1].starts_with("Path=/"), "{note}");
        assert!(lines[1].ends_with("/%C3%BC%20100%25"), "{note}");
        let date = lines[2].strip_prefix("DeletionDate=").unwrap();
        assert!(date.parse::<jiff::civil::DateTime>().is_ok(), "{note}");
        let mode = fs::metadata(&trash.folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "only the user can look inside");
    }

    #[test]
    fn never_replaces_what_is_in_the_trash() {
        let (trash, root) = trash();
        let path = root.path().join("a.txt");
        for text in ["one", "two"] {
            fs::write(&path, text).unwrap();
            trash.take(&path).unwrap();
        }
        // A file without a note, and a note without a file.
        fs::write(trash.folder.join("files/a.txt.3"), "lost").unwrap();
        fs::write(trash.folder.join("info/a.txt.4.trashinfo"), "").unwrap();
        fs::write(&path, "three").unwrap();
        trash.take(&path).unwrap();

        let files = ["a.txt", "a.txt.2", "a.txt.3", "a.txt.5"];
        assert_eq!(names(&trash, "files"), files);
        let texts = files.map(|name| {
            let path = trash.folder.join("files").join(name);
            fs::read_to_string(path).unwrap()
        });
        assert_eq!(texts, ["one", "two", "lost", "three"]);
    }

    #[test]
    fn moves_a_link_and_not_what_it_leads_to() {
        let (trash, root) = trash();
        let (target, link) = (root.path().join("target"), root.path().join("link"));
        fs::create_dir(&target).unwrap();
        symlink(&target, &link).unwrap();

        trash.take(&link).unwrap();

        assert!(target.is_dir());
        assert_eq!(names(&trash, "files"), ["link"]);
        assert!(trash.folder.join("files/link").is_symlink());
    }

    #[test]
    fn leaves_no_note_when_nothing_moved() {
        let (trash, root) = trash();

        assert!(trash.take(&root.path().join("missing")).is_err());

        for folder in ["files", "info"] {
            assert_eq!(names(&trash, folder), Vec::<String>::new());
        }
    }

    #[test]
    fn says_when_the_trash_is_on_another_disk() {
        let error = explain(io::ErrorKind::CrossesDevices.into());
        assert_eq!(error.to_string(), "it is on another disk than the Trash");
    }

    #[test]
    fn asks_the_program_of_the_system() {
        let (_, root) = trash();
        let path = root.path().join("a file");
        fs::write(&path, "").unwrap();
        let asks = |script: &str| {
            let program = root.path().join("program");
            fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
            let trash = Trash {
                folder: root.path().join(".Trash"),
                program: Some(program),
            };
            trash.take(&path)
        };

        let error = asks("echo no >&2; exit 5").unwrap_err();
        assert_eq!(error.to_string(), "macOS did not move it");
        let long =
            r#"echo 'x Error Domain=NSCocoaErrorDomain Code=513 "“a” is locked." UserInfo={}' >&2"#;
        let error = asks(&format!("{long}; exit 5")).unwrap_err();
        assert_eq!(error.to_string(), "“a” is locked.");
        assert!(path.exists());
        asks(r#"[ $# = 1 ] && mv "$1" "$1.moved""#).unwrap();
        assert!(!path.exists());

        let error = ask(&root.path().join("missing"), &path).unwrap_err();
        assert_eq!(error.to_string(), "this needs macOS 15 or newer");
    }
}
