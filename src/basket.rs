//! What the user wants to move to the Trash, and the rules for it.
//!
//! Entries go into the basket first, from any folder. Nothing moves before the
//! user says yes to the whole basket, and each entry is looked at again right
//! before its move: what changed since the scan stays where it is.

use std::{
    cmp::Reverse,
    collections::HashSet,
    env,
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
};

use crate::{
    format, history,
    scan::{self, Entry, Stamp},
    trash::Trash,
};

/// Folders below the home folder that belong to another program. Without them
/// it breaks, but it has a command that cleans them up.
const MANAGED: [(&str, &str, &str); 3] = [
    (
        "Library/Containers/com.docker.docker",
        "Docker",
        "docker system prune",
    ),
    (".local/share/docker", "Docker", "docker system prune"),
    (
        "Library/Developer/CoreSimulator",
        "Xcode",
        "xcrun simctl delete unavailable",
    ),
];

/// Folders that a tool can make again, and the file next to them that it needs.
/// Without that file, a folder only has the same name.
const REPLACEABLE: [(&str, &str, &str); 2] = [
    ("target", "Cargo.toml", "can be built again"),
    ("node_modules", "package.json", "can be installed again"),
];

/// Why something stays where it is.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Refusal {
    #[error("it is at the top of the disk, and the system may need it")]
    Top,
    #[error("your home folder is in it")]
    Home,
    #[error("it belongs to the Trash")]
    Trash,
    #[error("{0} needs it. To clean it up, run: {1}")]
    Managed(&'static str, &'static str),
    #[error("tortu cannot read everything in it")]
    Unread,
    #[error("it is in the basket already, with {0}")]
    Inside(String),
    #[error("it changed after the scan, or it is gone")]
    Changed,
    #[error("it or its last copy changed after they were compared")]
    LastCopy,
    #[error("{0}")]
    System(#[from] io::Error),
}

/// An entry in the basket.
#[derive(Debug)]
pub(crate) struct Item {
    pub(crate) path: PathBuf,
    pub(crate) entry: Entry,
    /// If it may only move because it has copies: where they are, and as what
    /// they were compared.
    pub(crate) copies: Vec<(PathBuf, Stamp)>,
}

#[derive(Debug)]
pub(crate) struct Basket {
    home: PathBuf,
    trash: Trash,
    /// Sorted, largest first.
    items: Vec<Item>,
}

impl Basket {
    /// An empty basket. `home` has no symbolic links in it.
    pub(crate) fn new(home: PathBuf, trash: Trash) -> Self {
        Self {
            home,
            trash,
            items: Vec::new(),
        }
    }

    /// An empty basket for the user who runs this program.
    pub(crate) fn find() -> Self {
        let home = history::home();
        let xdg = env::var_os("XDG_DATA_HOME");
        let trash = Trash::new(&home, xdg, cfg!(target_os = "macos"));
        Self::new(home, trash)
    }

    /// The items, largest first.
    pub(crate) fn items(&self) -> &[Item] {
        &self.items
    }

    pub(crate) fn bytes(&self) -> u64 {
        bytes(&self.items)
    }

    /// The path as the user knows it.
    pub(crate) fn name(&self, item: &Item) -> String {
        let slash = if item.entry.is_dir { "/" } else { "" };
        format!("{}{slash}", format::folder(&item.path, Some(&self.home)))
    }

    /// The item that `path` would move with: itself, or a folder around it.
    fn around(&self, path: &Path) -> Option<&Item> {
        self.items.iter().find(|item| path.starts_with(&item.path))
    }

    /// Whether `path` moves with the basket.
    pub(crate) fn holds(&self, path: &Path) -> bool {
        self.around(path).is_some()
    }

    /// The names of the items that are directly in `folder`.
    pub(crate) fn names_in(&self, folder: &Path) -> HashSet<&OsStr> {
        let items = self.items.iter().map(|item| item.path.as_path());
        let items = items.filter(|path| path.parent() == Some(folder));
        items.filter_map(Path::file_name).collect()
    }

    /// Puts an entry of `folder` into the basket, or takes it out again.
    ///
    /// # Errors
    ///
    /// Returns why the entry has to stay where it is.
    pub(crate) fn toggle(&mut self, folder: &Path, entry: &Entry) -> Result<(), Refusal> {
        let path = folder.join(&entry.name);
        if let Some(index) = self.items.iter().position(|item| item.path == path) {
            self.take_out(index);
            return Ok(());
        }
        self.put(path, entry, Vec::new())
    }

    /// Puts an entry into the basket that moves only if one of its copies stays.
    /// `group` has the entry and its copies, as they were when they were compared.
    ///
    /// # Errors
    ///
    /// Returns why the entry has to stay where it is.
    pub(crate) fn put_copy(
        &mut self,
        path: PathBuf,
        entry: &Entry,
        mut group: Vec<(PathBuf, Stamp)>,
    ) -> Result<(), Refusal> {
        let all = group.len();
        group.retain(|it| *it != (path.clone(), entry.stamp));
        if group.len() == all {
            return Err(Refusal::LastCopy);
        }
        self.put(path, entry, group)
    }

    fn put(
        &mut self,
        path: PathBuf,
        entry: &Entry,
        copies: Vec<(PathBuf, Stamp)>,
    ) -> Result<(), Refusal> {
        self.check(&path, entry)?;
        // What is inside moves with it, and must not count twice.
        self.items.retain(|item| !item.path.starts_with(&path));
        let entry = entry.clone();
        self.items.push(Item {
            path,
            entry,
            copies,
        });
        self.items.sort_by_key(|item| Reverse(item.entry.bytes));
        Ok(())
    }

    pub(crate) fn take_out(&mut self, index: usize) {
        self.items.remove(index);
    }

    /// Whether a file is in the Trash, where it is no copy that anybody keeps.
    pub(crate) fn is_in_trash(&self, path: &Path) -> bool {
        self.trash.has(path)
    }

    /// Everything that keeps an entry out of the basket.
    fn check(&self, path: &Path, entry: &Entry) -> Result<(), Refusal> {
        if path.parent() == Some(Path::new("/")) {
            return Err(Refusal::Top);
        }
        if self.home.starts_with(path) {
            return Err(Refusal::Home);
        }
        let trash = &self.trash.folder;
        if path.starts_with(trash) || trash.starts_with(path) {
            return Err(Refusal::Trash);
        }
        if let Some((program, command)) = self.manager(path) {
            return Err(Refusal::Managed(program, command));
        }
        if entry.stamp.left_out > 0 {
            return Err(Refusal::Unread);
        }
        match self.around(path) {
            Some(item) => Err(Refusal::Inside(self.name(item))),
            None => Ok(()),
        }
    }

    /// The program that needs `path` or something in it, and the command that
    /// cleans it up.
    fn manager(&self, path: &Path) -> Option<(&'static str, &'static str)> {
        let mut managed = MANAGED.iter().map(|it| (self.home.join(it.0), it.1, it.2));
        let (_, program, command) = managed.find(|(folder, ..)| {
            path.starts_with(folder) || folder.starts_with(path) && folder.exists()
        })?;
        Some((program, command))
    }

    /// What helps to decide about an entry, if there is something to know.
    pub(crate) fn hint(&self, path: &Path, entry: &Entry) -> Option<String> {
        if let Some((program, command)) = self.manager(path) {
            return Some(Refusal::Managed(program, command).to_string());
        }
        let is_replaceable = |(name, file, _): &&(&str, &str, &str)| {
            entry.is_dir && entry.name == *name && path.with_file_name(file).is_file()
        };
        let (.., hint) = REPLACEABLE.iter().find(is_replaceable)?;
        Some((*hint).into())
    }

    /// Moves the largest item to the Trash, or tells why it stays. It is not in
    /// the basket any more then. Returns nothing if the basket is empty.
    pub(crate) fn move_next(&mut self) -> Option<(Item, Result<(), Refusal>)> {
        if self.items.is_empty() {
            return None;
        }
        let item = self.items.remove(0);
        let result = self.move_to_trash(&item);
        Some((item, result))
    }

    fn move_to_trash(&self, item: &Item) -> Result<(), Refusal> {
        let stamp = scan::stamp(&item.path).ok().flatten();
        if stamp != Some(item.entry.stamp) {
            return Err(Refusal::Changed);
        }
        let stays = |(path, stamp): &(PathBuf, Stamp)| {
            !self.holds(path) && scan::stamp(path).ok().flatten() == Some(*stamp)
        };
        if !item.copies.is_empty() && !item.copies.iter().any(stays) {
            return Err(Refusal::LastCopy);
        }
        Ok(self.trash.take(&item.path)?)
    }
}

/// How much space some items take.
pub(crate) fn bytes(items: &[Item]) -> u64 {
    items.iter().map(|item| item.entry.bytes).sum()
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt};

    use tempfile::{TempDir, tempdir};

    use super::*;

    /// A home folder with these files, and a basket whose Trash is in it.
    fn sample(files: &[&str]) -> (Basket, PathBuf, TempDir) {
        let root = tempdir().unwrap();
        let home = fs::canonicalize(root.path()).unwrap().join("home");
        fs::create_dir(&home).unwrap();
        for file in files {
            let path = home.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, *file).unwrap();
        }
        let trash = Trash::new(&home, None, false);
        (Basket::new(home.clone(), trash), home, root)
    }

    /// The entry at `path`, as a scan of its folder finds it.
    fn entry(path: &Path) -> Entry {
        let scan = scan::start(path.parent().unwrap()).unwrap();
        let entries = scan.events.iter().filter_map(|event| match event {
            scan::Event::Entry(entry) => Some(entry),
            scan::Event::Skipped(_) => None,
        });
        let name = path.file_name().unwrap();
        entries.into_iter().find(|it| it.name == name).unwrap()
    }

    fn toggle(basket: &mut Basket, path: &Path) -> Result<(), String> {
        let folder = path.parent().unwrap();
        let result = basket.toggle(folder, &entry(path));
        result.map_err(|refusal| refusal.to_string())
    }

    fn names(basket: &Basket) -> Vec<String> {
        basket.items().iter().map(|it| basket.name(it)).collect()
    }

    #[test]
    fn puts_an_entry_in_and_takes_it_out() {
        let (mut basket, home, _root) = sample(&["docs/a", "docs/b"]);
        toggle(&mut basket, &home.join("docs/a")).unwrap();
        toggle(&mut basket, &home.join("docs/b")).unwrap();
        assert_eq!(basket.items().len(), 2);
        assert!(basket.bytes() > 0);

        toggle(&mut basket, &home.join("docs/a")).unwrap();

        assert_eq!(names(&basket), ["~/docs/b"]);
        assert!(basket.holds(&home.join("docs/b")));
        assert!(!basket.holds(&home.join("docs")));
        assert!(home.join("docs/a").exists() && home.join("docs/b").exists());
    }

    #[test]
    fn a_folder_replaces_what_is_inside() {
        let (mut basket, home, _root) = sample(&["docs/a", "docs/sub/b", "docs2/c"]);
        for path in ["docs/a", "docs/sub", "docs2/c", "docs"] {
            toggle(&mut basket, &home.join(path)).unwrap();
        }
        let mut names = names(&basket);
        names.sort();
        assert_eq!(names, ["~/docs/", "~/docs2/c"]);

        let error = toggle(&mut basket, &home.join("docs/sub")).unwrap_err();
        assert_eq!(error, "it is in the basket already, with ~/docs/");
        assert!(basket.holds(&home.join("docs/sub/b")));
    }

    #[test]
    fn keeps_what_is_at_the_top_of_the_disk() {
        let (mut basket, ..) = sample(&[]);
        let usr = Entry::example("usr/", 1, 1);
        let error = basket.toggle(Path::new("/"), &usr).unwrap_err();
        assert!(matches!(error, Refusal::Top));
        assert!(basket.items().is_empty());
    }

    #[test]
    fn keeps_the_home_folder_and_everything_around_it() {
        let (mut basket, home, _root) = sample(&["a"]);
        for path in [home.as_path(), home.parent().unwrap()] {
            let name = path.file_name().unwrap().to_str().unwrap();
            let entry = Entry::example(&format!("{name}/"), 1, 1);
            let result = basket.toggle(path.parent().unwrap(), &entry);
            let error = result.unwrap_err().to_string();
            assert_eq!(error, "your home folder is in it");
        }
    }

    #[test]
    fn keeps_the_trash_and_what_is_in_it() {
        let (mut basket, home, _root) = sample(&[".local/share/Trash/files/a"]);
        for path in [".local", ".local/share/Trash", ".local/share/Trash/files/a"] {
            let error = toggle(&mut basket, &home.join(path)).unwrap_err();
            assert_eq!(error, "it belongs to the Trash");
        }
        assert!(basket.is_in_trash(&home.join(".local/share/Trash/files/a")));
        for path in ["/mnt/.Trash-1000/files/a", "/Volumes/usb/.Trashes/501/a"] {
            assert!(basket.is_in_trash(Path::new(path)));
        }
        assert!(!basket.is_in_trash(&home.join("Trash/a")));
    }

    #[test]
    fn keeps_what_another_program_needs_and_shows_its_command() {
        let docker = "Library/Containers/com.docker.docker/Data/Docker.raw";
        let (mut basket, home, _root) = sample(&[docker, "Library/Developer/Xcode/a"]);
        let expected = "Docker needs it. To clean it up, run: docker system prune";
        for path in [docker, "Library/Containers", "Library"] {
            let path = home.join(path);
            assert_eq!(toggle(&mut basket, &path).unwrap_err(), expected);
            let hint = basket.hint(&path, &entry(&path));
            assert_eq!(hint.as_deref(), Some(expected));
        }

        // There are no simulators, so nothing in this folder is needed.
        let developer = home.join("Library/Developer");
        assert_eq!(basket.hint(&developer, &entry(&developer)), None);
        toggle(&mut basket, &developer).unwrap();
        fs::create_dir(developer.join("CoreSimulator")).unwrap();
        let error = toggle(&mut basket, &developer.join("CoreSimulator")).unwrap_err();
        assert!(error.ends_with("run: xcrun simctl delete unavailable"));
    }

    #[test]
    fn keeps_what_it_cannot_read() {
        let (mut basket, home, _root) = sample(&["docs/locked/a"]);
        let locked = home.join("docs/locked");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

        let result = toggle(&mut basket, &home.join("docs"));
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();

        assert_eq!(result.unwrap_err(), "tortu cannot read everything in it");
    }

    #[test]
    fn knows_what_can_be_made_again() {
        let (basket, home, _root) = sample(&[
            "app/Cargo.toml",
            "app/target/debug/app",
            "site/package.json",
            "site/node_modules/a/index.js",
            "photos/target/moon.jpg",
            "notes/Cargo.toml",
            "notes/target",
        ]);
        let hint = |path| basket.hint(&home.join(path), &entry(&home.join(path)));

        assert_eq!(hint("app/target").unwrap(), "can be built again");
        assert_eq!(hint("site/node_modules").unwrap(), "can be installed again");
        assert_eq!(hint("photos/target"), None, "nothing can build photos");
        assert_eq!(hint("notes/target"), None, "it is a file");
    }

    #[test]
    fn moves_everything_to_the_trash_and_the_largest_first() {
        let (mut basket, home, _root) = sample(&["docs/a", "b"]);
        fs::write(home.join("b"), vec![7; 500_000]).unwrap();
        toggle(&mut basket, &home.join("docs")).unwrap();
        toggle(&mut basket, &home.join("b")).unwrap();
        assert_eq!(names(&basket), ["~/b", "~/docs/"]);

        for name in ["b", "docs"] {
            let (item, result) = basket.move_next().unwrap();
            assert_eq!(item.path, home.join(name));
            assert!(result.is_ok());
            assert!(!item.path.exists());
        }

        assert!(basket.move_next().is_none());
        let trash = home.join(".local/share/Trash/files");
        assert_eq!(fs::read_to_string(trash.join("docs/a")).unwrap(), "docs/a");
        assert!(trash.join("b").exists());
    }

    #[test]
    fn leaves_what_changed_or_is_gone() {
        let (mut basket, home, _root) = sample(&["docs/a", "b"]);
        fs::write(home.join("b"), vec![7; 500_000]).unwrap();
        toggle(&mut basket, &home.join("b")).unwrap();
        toggle(&mut basket, &home.join("docs")).unwrap();
        fs::remove_file(home.join("b")).unwrap();
        fs::write(home.join("docs/new"), "written after the scan").unwrap();

        for _ in ["b", "docs"] {
            let (_, result) = basket.move_next().unwrap();
            assert!(matches!(result, Err(Refusal::Changed)));
        }

        assert!(home.join("docs/new").exists());
        assert!(!home.join(".local").exists(), "nothing touched the Trash");
    }
}
