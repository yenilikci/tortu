//! Measures how much disk space each entry of a folder takes.

use std::{
    collections::HashSet,
    ffi::OsString,
    fs::{self, DirEntry, Metadata, ReadDir},
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::SystemTime,
};

/// `st_blocks` counts 512-byte units, whatever the block size of the disk is.
const BLOCK_BYTES: u64 = 512;

/// Files and folders of at least this size are listed one by one.
pub(crate) const LARGE_BYTES: u64 = 10_000_000;

/// A direct child of the scanned folder, with everything inside it added up.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub(crate) name: OsString,
    pub(crate) is_dir: bool,
    /// Space taken on disk, which is less than the length for sparse files and
    /// for files that are only in the cloud.
    pub(crate) bytes: u64,
    /// The newest change to a file inside. A folder's own date says only when
    /// an entry was last added or removed, so it counts only without files.
    pub(crate) modified: Option<SystemTime>,
    /// The entry and everything inside it that takes [`LARGE_BYTES`] or more.
    pub(crate) large: Vec<Large>,
    pub(crate) stamp: Stamp,
}

/// Tells whether an entry is still what the scan saw. Two stamps are equal if
/// it is the same file or folder, and nothing in it was added, removed, renamed
/// or written in between.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stamp {
    /// The disk and the number of the file on it, which a new file with the
    /// same name does not have.
    pub(crate) id: (u64, u64),
    /// Files and folders, with the entry itself.
    items: u64,
    /// Unlike the size of an entry, it counts every hard link, so it does not
    /// depend on what was scanned before.
    bytes: u64,
    /// The newest change to anything, in seconds and nanoseconds. A program can
    /// set the date of a file back, but not this one.
    changed: (i64, i64),
    /// What the scan left out, so nobody knows what is in it.
    pub(crate) left_out: u64,
}

impl Stamp {
    fn new(metadata: &Metadata) -> Self {
        let id = (metadata.dev(), metadata.ino());
        let mut stamp = Self {
            id,
            ..Self::default()
        };
        stamp.add(metadata);
        stamp
    }

    fn add(&mut self, metadata: &Metadata) {
        self.items += 1;
        self.bytes += metadata.blocks() * BLOCK_BYTES;
        let changed = (metadata.ctime(), metadata.ctime_nsec());
        self.changed = self.changed.max(changed);
    }
}

#[cfg(test)]
impl Entry {
    /// The date for tests.
    pub(crate) fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(20_000 * 86_400)
    }

    /// An entry that changed some days before [`Entry::now`]. A slash at the
    /// end of the name makes it a folder.
    pub(crate) fn example(name: &str, bytes: u64, days: u64) -> Self {
        let age = std::time::Duration::from_secs(days * 86_400);
        Self {
            name: name.trim_end_matches('/').into(),
            is_dir: name.ends_with('/'),
            bytes,
            modified: Some(Self::now() - age),
            large: Vec::new(),
            stamp: Stamp::default(),
        }
    }
}

/// A file or folder that takes at least [`LARGE_BYTES`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Large {
    pub(crate) path: PathBuf,
    pub(crate) is_dir: bool,
    pub(crate) bytes: u64,
    /// As in [`Entry`].
    pub(crate) modified: Option<SystemTime>,
}

#[cfg(test)]
impl Large {
    /// A file or folder of an unknown age. A slash at the end of the path makes
    /// it a folder.
    pub(crate) fn example(path: &str, bytes: u64) -> Self {
        Self {
            path: path.trim_end_matches('/').into(),
            is_dir: path.ends_with('/'),
            bytes,
            modified: None,
        }
    }
}

/// Something the scan left out of the sizes.
#[derive(Debug)]
pub(crate) struct Skipped {
    pub(crate) path: PathBuf,
    pub(crate) reason: SkipReason,
}

/// Why the scan left something out.
#[derive(Debug, thiserror::Error)]
pub(crate) enum SkipReason {
    #[error("{0}")]
    Unreadable(io::Error),
    #[error("on another disk")]
    OtherDisk,
}

/// What a running scan reports. The channel closes when the scan is done.
#[derive(Debug)]
pub(crate) enum Event {
    Entry(Entry),
    Skipped(Skipped),
}

/// A running scan. Dropping it stops the thread at the next folder.
#[derive(Debug)]
pub(crate) struct Scan {
    pub(crate) events: Receiver<Event>,
    is_stopped: Arc<AtomicBool>,
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.is_stopped.store(true, Ordering::Relaxed);
    }
}

/// Scans `root` on its own thread and reports each entry once it is measured.
///
/// # Errors
///
/// Returns an error if `root` is not a readable folder or the thread cannot
/// start. Problems below `root` are reported as [`Event::Skipped`] instead.
pub(crate) fn start(root: &Path) -> io::Result<Scan> {
    let device = fs::metadata(root)?.dev();
    let items = fs::read_dir(root)?;
    let root = root.to_path_buf();
    let (events, receiver) = mpsc::channel();
    let mut scanner = Scanner::new(device, events);
    let is_stopped = Arc::clone(&scanner.is_stopped);
    let scan = move || {
        // An error means nobody needs the rest.
        let _ = scanner.run(&root, items);
    };
    thread::Builder::new().name("scan".into()).spawn(scan)?;
    Ok(Scan {
        events: receiver,
        is_stopped,
    })
}

/// Looks at one file or folder again, as a scan does.
///
/// # Errors
///
/// Returns an error if it is not there any more or cannot be inspected.
pub(crate) fn stamp(path: &Path) -> io::Result<Option<Stamp>> {
    let metadata = fs::symlink_metadata(path)?;
    // Without a receiver, the scanner would stop. The stamp has the number of
    // what was left out, and nobody needs the names.
    let (events, _receiver) = mpsc::channel();
    let mut scanner = Scanner::new(metadata.dev(), events);
    let entry = scanner.measure(path.to_path_buf(), &metadata);
    Ok(entry.ok().map(|entry| entry.stamp))
}

/// The [`Scan`] was dropped, so nobody needs the rest.
#[derive(Debug)]
struct Stopped;

struct Scanner {
    device: u64,
    /// Files with more than one hard link that are already in a size.
    counted: HashSet<(u64, u64)>,
    /// How many things were left out so far.
    left_out: u64,
    events: Sender<Event>,
    is_stopped: Arc<AtomicBool>,
}

/// A folder inside an entry, while the entry is measured.
struct Folder {
    path: PathBuf,
    /// Index of the folder that contains this one.
    parent: usize,
    bytes: u64,
    /// The date of the folder itself.
    modified: Option<SystemTime>,
    /// The newest date of a file inside.
    newest: Option<SystemTime>,
}

impl Folder {
    /// Adds a file inside, or everything in a folder inside.
    fn add(&mut self, bytes: u64, newest: Option<SystemTime>) {
        self.bytes += bytes;
        self.newest = self.newest.max(newest);
    }

    fn modified(&self) -> Option<SystemTime> {
        self.newest.or(self.modified)
    }
}

impl Scanner {
    fn new(device: u64, events: Sender<Event>) -> Self {
        Self {
            device,
            counted: HashSet::new(),
            left_out: 0,
            events,
            is_stopped: Arc::default(),
        }
    }

    fn run(&mut self, root: &Path, items: ReadDir) -> Result<(), Stopped> {
        for item in items {
            if let Some((item, metadata)) = self.inspect(root, item)? {
                let entry = self.measure(item.path(), &metadata)?;
                self.send(Event::Entry(entry))?;
            }
        }
        Ok(())
    }

    /// Adds up the item at `path` and, for a folder, everything below it.
    fn measure(&mut self, path: PathBuf, metadata: &Metadata) -> Result<Entry, Stopped> {
        let is_dir = metadata.is_dir();
        let name = path.file_name().unwrap_or_default().to_os_string();
        let mut stamp = Stamp::new(metadata);
        let left_out = self.left_out;
        let mut large = Vec::new();
        // The entry itself, then every folder below it. A list instead of
        // recursion: deep folders must not overflow the stack.
        let mut folders = vec![Folder {
            path,
            parent: 0,
            bytes: self.allocated(metadata),
            modified: metadata.modified().ok(),
            newest: None,
        }];
        let mut index = 0;
        while is_dir && index < folders.len() {
            if self.is_stopped.load(Ordering::Relaxed) {
                return Err(Stopped);
            }
            let path = folders[index].path.clone();
            match fs::read_dir(&path) {
                Ok(items) => {
                    for item in items {
                        let Some((item, metadata)) = self.inspect(&path, item)? else {
                            continue;
                        };
                        let (path, bytes) = (item.path(), self.allocated(&metadata));
                        let modified = metadata.modified().ok();
                        stamp.add(&metadata);
                        if metadata.is_dir() {
                            folders.push(Folder {
                                path,
                                parent: index,
                                bytes,
                                modified,
                                newest: None,
                            });
                        } else {
                            folders[index].add(bytes, modified);
                            if bytes >= LARGE_BYTES {
                                large.push(Large {
                                    path,
                                    is_dir: false,
                                    bytes,
                                    modified,
                                });
                            }
                        }
                    }
                }
                Err(error) => self.skip_unreadable(path, error)?,
            }
            index += 1;
        }
        // Every folder comes after its parent, so going backwards adds up all
        // levels.
        for index in (1..folders.len()).rev() {
            let Folder {
                parent,
                bytes,
                newest,
                ..
            } = folders[index];
            folders[parent].add(bytes, newest);
        }
        let (bytes, modified) = (folders[0].bytes, folders[0].modified());
        let folders = folders.into_iter().filter(|it| it.bytes >= LARGE_BYTES);
        large.extend(folders.enumerate().map(|(index, folder)| Large {
            modified: folder.modified(),
            path: folder.path,
            // The first one is the entry itself.
            is_dir: is_dir || index > 0,
            bytes: folder.bytes,
        }));
        stamp.left_out = self.left_out - left_out;
        Ok(Entry {
            name,
            is_dir,
            bytes,
            modified,
            large,
            stamp,
        })
    }

    /// Reads the metadata of `item`, or reports why it does not count.
    /// Does not follow symbolic links.
    fn inspect(
        &mut self,
        folder: &Path,
        item: io::Result<DirEntry>,
    ) -> Result<Option<(DirEntry, Metadata)>, Stopped> {
        let item = match item {
            Ok(item) => item,
            Err(error) => {
                self.skip_unreadable(folder.to_path_buf(), error)?;
                return Ok(None);
            }
        };
        match item.metadata() {
            Ok(metadata) if metadata.dev() == self.device => Ok(Some((item, metadata))),
            Ok(_) => {
                self.skip(item.path(), SkipReason::OtherDisk)?;
                Ok(None)
            }
            Err(error) => {
                self.skip_unreadable(item.path(), error)?;
                Ok(None)
            }
        }
    }

    /// Bytes `metadata` takes on disk. A file with several hard links takes its
    /// space once, so only the first link counts.
    fn allocated(&mut self, metadata: &Metadata) -> u64 {
        let has_links = !metadata.is_dir() && metadata.nlink() > 1;
        if has_links && !self.counted.insert((metadata.dev(), metadata.ino())) {
            return 0;
        }
        metadata.blocks() * BLOCK_BYTES
    }

    fn skip_unreadable(&mut self, path: PathBuf, error: io::Error) -> Result<(), Stopped> {
        // Deleted while the scan was running: nothing is left to count.
        if error.kind() == io::ErrorKind::NotFound {
            return Ok(());
        }
        self.skip(path, SkipReason::Unreadable(error))
    }

    fn skip(&mut self, path: PathBuf, reason: SkipReason) -> Result<(), Stopped> {
        self.left_out += 1;
        self.send(Event::Skipped(Skipped { path, reason }))
    }

    fn send(&self, event: Event) -> Result<(), Stopped> {
        self.events.send(event).map_err(|_| Stopped)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{File, Permissions},
        os::unix::fs::{PermissionsExt, symlink},
        time::Duration,
    };

    use tempfile::tempdir;

    use super::*;

    const MIB: u64 = 1024 * 1024;

    /// Writes data to the disk, so the file takes the space at once.
    fn fill(path: &Path, bytes: u64) {
        let data = vec![7; usize::try_from(bytes).unwrap()];
        fs::write(path, data).unwrap();
        File::open(path).unwrap().sync_all().unwrap();
    }

    fn scan(root: &Path) -> (Vec<Entry>, Vec<Skipped>) {
        collect(&start(root).unwrap().events)
    }

    fn collect(events: &Receiver<Event>) -> (Vec<Entry>, Vec<Skipped>) {
        let (mut entries, mut skipped) = (Vec::new(), Vec::new());
        for event in events {
            match event {
                Event::Entry(entry) => entries.push(entry),
                Event::Skipped(item) => skipped.push(item),
            }
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        (entries, skipped)
    }

    /// `bytes` is `expected` plus at most a little for folders and rounding.
    fn assert_about(bytes: u64, expected: u64) {
        let range = expected..expected + MIB / 4;
        assert!(range.contains(&bytes), "{bytes} is not about {expected}");
    }

    #[test]
    fn adds_up_everything_inside_a_folder() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("photos/2023/may")).unwrap();
        fill(&root.path().join("photos/2023/may/a.raw"), 2 * MIB);
        fill(&root.path().join("photos/b.raw"), MIB);
        fill(&root.path().join("video.mov"), MIB);

        let (entries, skipped) = scan(root.path());

        assert!(skipped.is_empty());
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "photos");
        assert!(entries[0].is_dir);
        assert_about(entries[0].bytes, 3 * MIB);
        assert_eq!(entries[1].name, "video.mov");
        assert!(!entries[1].is_dir);
        assert_about(entries[1].bytes, MIB);
    }

    #[test]
    fn lists_large_files_and_the_folders_that_hold_them() {
        let root = tempdir().unwrap();
        let at = |path| root.path().join(path);
        fs::create_dir_all(at("work/old/tiny")).unwrap();
        fill(&at("work/old/video"), 12 * MIB);
        fill(&at("work/old/tiny/note"), MIB);
        fill(&at("disk.img"), 11 * MIB);

        let (entries, _) = scan(root.path());

        let mut large: Vec<_> = entries.into_iter().flat_map(|entry| entry.large).collect();
        large.sort();
        let paths: Vec<_> = large
            .iter()
            .map(|item| (item.path.clone(), item.is_dir))
            .collect();
        assert_eq!(
            paths,
            [
                (at("disk.img"), false),
                (at("work"), true),
                (at("work/old"), true),
                (at("work/old/video"), false)
            ]
        );
        for (item, mib) in large.iter().zip([11, 13, 13, 12]) {
            assert_about(item.bytes, mib * MIB);
        }
    }

    #[test]
    fn counts_the_space_on_disk_not_the_length() {
        let root = tempdir().unwrap();
        let sparse = File::create(root.path().join("disk.img")).unwrap();
        sparse.set_len(1024 * MIB).unwrap();

        let (entries, _) = scan(root.path());

        assert_about(entries[0].bytes, 0);
    }

    #[test]
    fn counts_a_file_with_two_hard_links_once() {
        let root = tempdir().unwrap();
        fill(&root.path().join("a"), MIB);
        fs::create_dir(root.path().join("folder")).unwrap();
        fs::hard_link(root.path().join("a"), root.path().join("folder/b")).unwrap();

        let (entries, _) = scan(root.path());

        assert_eq!(entries.len(), 2);
        assert_about(entries.iter().map(|entry| entry.bytes).sum(), MIB);
    }

    #[test]
    fn does_not_follow_symbolic_links() {
        let outside = tempdir().unwrap();
        fill(&outside.path().join("big"), MIB);
        let root = tempdir().unwrap();
        let folder = root.path().join("folder");
        fs::create_dir(&folder).unwrap();
        symlink(outside.path(), folder.join("outside")).unwrap();
        symlink(root.path(), folder.join("loop")).unwrap();

        let (entries, skipped) = scan(root.path());

        assert!(skipped.is_empty());
        assert_about(entries[0].bytes, 0);
    }

    #[test]
    fn a_folder_is_as_old_as_the_newest_file_inside() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("folder/sub")).unwrap();
        let newest = SystemTime::UNIX_EPOCH + Duration::from_secs(2_000_000);
        for (name, seconds) in [("folder/old", 1_000_000), ("folder/sub/new", 2_000_000)] {
            let path = root.path().join(name);
            fill(&path, 10 * MIB);
            let date = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
            let file = File::options().write(true).open(path).unwrap();
            file.set_modified(date).unwrap();
        }

        let (entries, _) = scan(root.path());

        assert_eq!(entries[0].modified, Some(newest));
        let old = entries[0]
            .large
            .iter()
            .filter(|it| it.modified != Some(newest));
        let old: Vec<_> = old.map(|it| it.path.clone()).collect();
        assert_eq!(old, [root.path().join("folder/old")]);
    }

    #[test]
    fn a_stamp_tells_whether_something_changed() {
        let root = tempdir().unwrap();
        let at = |path: &str| root.path().join(path);
        fs::create_dir_all(at("folder/sub")).unwrap();
        fs::write(at("folder/sub/a"), "one").unwrap();
        fs::write(at("folder/b"), "two").unwrap();
        // Counted with the file before it, so its size depends on the scan.
        fs::hard_link(at("folder/b"), at("before")).unwrap();
        let (entries, _) = scan(root.path());
        let folder = at("folder");
        let entry = entries.iter().find(|it| it.is_dir).unwrap();
        assert_eq!(stamp(&folder).unwrap(), Some(entry.stamp));

        let changes: [(&str, &dyn Fn() -> io::Result<()>); 6] = [
            ("written", &|| fs::write(at("folder/sub/a"), "six")),
            ("dated back", &|| {
                File::open(at("folder/sub/a"))?.set_modified(SystemTime::UNIX_EPOCH)
            }),
            ("added", &|| fs::write(at("folder/sub/c"), "")),
            ("renamed", &|| {
                fs::rename(at("folder/sub/c"), at("folder/sub/d"))
            }),
            ("removed", &|| fs::remove_file(at("folder/sub/d"))),
            ("replaced", &|| {
                fs::rename(&folder, at("old"))?;
                fs::create_dir_all(at("folder/sub"))
            }),
        ];
        for (name, change) in changes {
            let before = stamp(&folder).unwrap();
            change().unwrap();
            assert_ne!(stamp(&folder).unwrap(), before, "{name}");
        }
        assert!(stamp(&at("missing")).is_err());
    }

    /// Scans a folder whose subfolder `locked` has the permissions `mode`, and
    /// returns what was skipped, relative to `locked`.
    fn skipped_with_mode(mode: u32) -> Vec<PathBuf> {
        let root = tempdir().unwrap();
        let locked = root.path().join("folder/locked");
        fs::create_dir_all(&locked).unwrap();
        File::create(locked.join("file")).unwrap();
        fs::set_permissions(&locked, Permissions::from_mode(mode)).unwrap();

        let (entries, skipped) = scan(root.path());
        // Restored before the checks, so the temporary folder can be removed.
        fs::set_permissions(&locked, Permissions::from_mode(0o700)).unwrap();

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].stamp.left_out, 1);
        skipped
            .into_iter()
            .map(|item| {
                assert!(matches!(item.reason, SkipReason::Unreadable(_)));
                item.path.strip_prefix(&locked).unwrap().to_path_buf()
            })
            .collect()
    }

    // These two need a normal user: root can read everything.
    #[test]
    fn reports_a_folder_it_cannot_list() {
        assert_eq!(skipped_with_mode(0o000), [Path::new("")]);
    }

    #[test]
    fn reports_a_file_it_cannot_inspect() {
        assert_eq!(skipped_with_mode(0o400), [Path::new("file")]);
    }

    #[test]
    fn reports_an_error_in_the_middle_of_a_listing() {
        let (events, receiver) = mpsc::channel();
        let mut scanner = Scanner::new(0, events);
        let error = io::ErrorKind::PermissionDenied.into();

        let item = scanner.inspect(Path::new("folder"), Err(error)).unwrap();
        drop(scanner);

        assert!(item.is_none());
        let (_, skipped) = collect(&receiver);
        assert_eq!(skipped[0].path, Path::new("folder"));
    }

    #[test]
    fn does_not_report_what_was_deleted_during_the_scan() {
        let (events, receiver) = mpsc::channel();
        let mut scanner = Scanner::new(0, events);

        let gone = io::ErrorKind::NotFound.into();
        scanner.skip_unreadable("gone".into(), gone).unwrap();
        drop(scanner);

        let (_, skipped) = collect(&receiver);
        assert!(skipped.is_empty());
    }

    /// Runs over a folder with one file, as if the folder were on `device`.
    fn run_on(device: impl Fn(u64) -> u64, events: Sender<Event>) -> Result<(), Stopped> {
        let root = tempdir().unwrap();
        File::create(root.path().join("file")).unwrap();
        let actual = fs::metadata(root.path()).unwrap().dev();
        let items = fs::read_dir(root.path()).unwrap();
        Scanner::new(device(actual), events).run(root.path(), items)
    }

    #[test]
    fn stays_on_the_disk_of_the_root() {
        let (events, receiver) = mpsc::channel();

        run_on(|actual| actual + 1, events).unwrap();

        let (entries, skipped) = collect(&receiver);
        assert!(entries.is_empty());
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].reason.to_string(), "on another disk");
    }

    #[test]
    fn stops_inside_a_folder_when_the_scan_is_dropped() {
        let root = tempdir().unwrap();
        fs::create_dir(root.path().join("folder")).unwrap();
        let (events, receiver) = mpsc::channel();
        let mut scanner = Scanner::new(fs::metadata(root.path()).unwrap().dev(), events);
        drop(Scan {
            events: receiver,
            is_stopped: Arc::clone(&scanner.is_stopped),
        });
        let item = fs::read_dir(root.path()).unwrap().next().unwrap().unwrap();
        let metadata = item.metadata().unwrap();

        assert!(scanner.measure(item.path(), &metadata).is_err());
    }

    #[test]
    fn stops_when_nobody_listens() {
        let (events, receiver) = mpsc::channel();
        drop(receiver);

        assert!(run_on(|actual| actual, events).is_err());
    }

    #[test]
    fn refuses_a_root_that_is_not_a_folder() {
        let root = tempdir().unwrap();
        let file = root.path().join("file");
        File::create(&file).unwrap();

        assert!(start(&file).is_err());
        assert!(start(&root.path().join("missing")).is_err());
    }
}
