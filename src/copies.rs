//! Finds files with the same content.
//!
//! Only files of the same length can be equal, so most files are never read.
//! The rest is compared part by part, until it differs. There are no hashes:
//! the user may remove a file because of the answer, so it has to be right.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File, Metadata},
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc::{self, Receiver, SendError, Sender, TryRecvError},
    thread,
};

use crate::scan::{self, Stamp};

/// How much of a file is in the memory at once.
const PART: u64 = 256 * 1024;

/// Files that have a copy, each with the number of its group and its stamp from
/// before the comparison.
#[derive(Clone, Debug, Default)]
pub(crate) struct Groups(HashMap<PathBuf, (usize, Stamp)>);

impl Groups {
    fn add(&mut self, group: Vec<(PathBuf, Stamp)>) {
        let last = self.0.values().map(|(number, _)| number).max();
        let number = last.map_or(0, |last| last + 1);
        let group = group.into_iter();
        self.0
            .extend(group.map(|(path, stamp)| (path, (number, stamp))));
    }

    pub(crate) fn has(&self, path: &Path) -> bool {
        self.0.contains_key(path)
    }

    /// The other files with the content of `path`, in the order of their names.
    pub(crate) fn others(&self, path: &Path) -> Vec<&Path> {
        let same = self.group(path).map(|(other, _)| other);
        let mut others: Vec<_> = same.filter(|other| *other != path).collect();
        others.sort_unstable();
        others
    }

    /// All files with the content of `path`, as they were when they were
    /// compared.
    pub(crate) fn group(&self, path: &Path) -> impl Iterator<Item = (&Path, Stamp)> {
        let number = self.0.get(path).map(|(number, _)| *number);
        let same = self.0.iter().filter(move |(_, it)| Some(it.0) == number);
        same.map(|(path, (_, stamp))| (path.as_path(), *stamp))
    }

    /// Forgets what is not in its place any more, and files whose last copy it
    /// was.
    fn forget(&mut self, gone: &Path) {
        self.0.retain(|path, _| !path.starts_with(gone));
        let mut counts = HashMap::new();
        for (group, _) in self.0.values() {
            *counts.entry(*group).or_insert(0) += 1;
        }
        self.0.retain(|_, (group, _)| counts[group] > 1);
    }
}

#[derive(Debug)]
enum Event {
    /// How much of the work is done.
    Percent(u64),
    /// Files with the same content.
    Group(Vec<(PathBuf, Stamp)>),
}

/// The copies in a folder. Dropping it stops the thread that compares.
#[derive(Debug)]
pub(crate) struct Copies {
    pub(crate) folder: PathBuf,
    pub(crate) groups: Rc<Groups>,
    /// How much is compared, or nothing when all of it is.
    pub(crate) percent: Option<u64>,
    events: Receiver<Event>,
}

impl Copies {
    /// Compares `files`, which are all in `folder`, on another thread.
    ///
    /// # Errors
    ///
    /// Returns an error if the thread cannot start.
    pub(crate) fn start(folder: &Path, files: Vec<PathBuf>) -> io::Result<Self> {
        let (events, receiver) = mpsc::channel();
        let compare = move || {
            // An error means nobody needs the rest.
            let _ = run(files, &events);
        };
        thread::Builder::new()
            .name("compare".into())
            .spawn(compare)?;
        Ok(Self {
            folder: folder.into(),
            groups: Rc::default(),
            percent: Some(0),
            events: receiver,
        })
    }

    /// Takes what was found since the last call, and tells whether it is new.
    pub(crate) fn receive(&mut self) -> bool {
        let mut is_new = false;
        while self.percent.is_some() {
            match self.events.try_recv() {
                Ok(Event::Percent(percent)) => self.percent = Some(percent),
                Ok(Event::Group(group)) => {
                    Rc::make_mut(&mut self.groups).add(group);
                    is_new = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.percent = None,
            }
        }
        is_new
    }

    /// Forgets a file or folder that moved to the Trash.
    pub(crate) fn forget(&mut self, gone: &Path) {
        Rc::make_mut(&mut self.groups).forget(gone);
    }
}

/// Reports the groups of equal files, the longest files first.
fn run(files: Vec<PathBuf>, events: &Sender<Event>) -> Result<(), SendError<Event>> {
    let mut lengths: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
    let mut stamps = HashMap::new();
    let mut ids = HashSet::new();
    for path in files {
        // Before anything is read, so that a later change shows.
        let stamp = scan::stamp(&path).ok().flatten();
        if let (Some(length), Some(stamp)) = (length(&path), stamp) {
            // The same file can be in two places, and is no copy of itself.
            if ids.insert(stamp.id) {
                stamps.insert(path.clone(), stamp);
                lengths.entry(length).or_default().push(path);
            }
        }
    }
    lengths.retain(|_, files| files.len() > 1);
    let work = |length: u64, files: usize| length * u64::try_from(files).unwrap_or(u64::MAX);
    let all: u64 = lengths
        .iter()
        .map(|(length, it)| work(*length, it.len()))
        .sum();
    let mut done = 0;
    for (length, files) in lengths.into_iter().rev() {
        let mut groups = vec![files];
        let mut start = 0;
        while start < length && !groups.is_empty() {
            let count = |groups: &[Vec<PathBuf>]| groups.iter().map(Vec::len).sum::<usize>();
            let before = count(&groups);
            groups = groups.into_iter().flat_map(|it| split(it, start)).collect();
            // Nobody has to read the rest of a file that is different.
            let end = (start + PART).min(length);
            let after = count(&groups);
            done += work(end - start, before) + work(length - end, before - after);
            events.send(Event::Percent(done * 100 / all.max(1)))?;
            start = end;
        }
        for group in groups {
            let group = group.into_iter().map(|path| (stamps[&path], path));
            let group = group.map(|(stamp, path)| (path, stamp)).collect();
            events.send(Event::Group(group))?;
        }
    }
    Ok(())
}

/// Divides files into the groups that are equal in the part from `start`. A
/// file that is not equal to any other one is not in the result.
fn split(files: Vec<PathBuf>, start: u64) -> impl Iterator<Item = Vec<PathBuf>> {
    let mut groups: Vec<(Vec<u8>, Vec<PathBuf>)> = Vec::new();
    for path in files {
        // Without its content, nobody knows whether it is equal.
        let Ok(part) = read(&path, start) else {
            continue;
        };
        match groups.iter_mut().find(|(other, _)| *other == part) {
            Some((_, group)) => group.push(path),
            None => groups.push((part, vec![path])),
        }
    }
    let groups = groups.into_iter().map(|(_, group)| group);
    groups.filter(|group| group.len() > 1)
}

fn read(path: &Path, start: u64) -> io::Result<Vec<u8>> {
    // Again before every part, because the system can move a file to the cloud
    // at any time.
    length(path).ok_or(io::ErrorKind::NotFound)?;
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut part = Vec::new();
    file.take(PART).read_to_end(&mut part)?;
    Ok(part)
}

/// The length of a file that can be read without a download.
fn length(path: &Path) -> Option<u64> {
    let metadata = fs::symlink_metadata(path).ok()?;
    (metadata.is_file() && !is_in_cloud(&metadata)).then_some(metadata.len())
}

/// Whether the content, or a part of it, is only in the cloud.
fn is_in_cloud(metadata: &Metadata) -> bool {
    #[cfg(target_os = "macos")]
    let is_dataless = {
        // `SF_DATALESS` in `sys/stat.h`.
        std::os::macos::fs::MetadataExt::st_flags(metadata) & 0x4000_0000 != 0
    };
    #[cfg(not(target_os = "macos"))]
    let is_dataless = false;
    is_dataless || metadata.blocks() == 0
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use tempfile::tempdir;

    use super::*;

    /// Two parts and a little more.
    const LENGTH: usize = 600_000;

    fn wait(copies: &mut Copies) {
        while copies.percent.is_some() {
            copies.receive();
        }
    }

    #[test]
    fn a_file_is_no_copy_of_itself() {
        let root = tempdir().unwrap();
        let [one, again] = ["one", "again"].map(|name| root.path().join(name));
        fs::write(&one, vec![7; LENGTH]).unwrap();
        fs::hard_link(&one, &again).unwrap();
        let mut copies = Copies::start(root.path(), vec![one.clone(), again]).unwrap();
        wait(&mut copies);
        assert!(!copies.groups.has(&one));
    }

    #[test]
    fn finds_files_with_the_same_content() {
        let root = tempdir().unwrap();
        let mut last = vec![7; LENGTH];
        last[LENGTH - 1] = 8;
        let mut first = vec![7; LENGTH];
        first[0] = 8;
        let files = [
            ("a", vec![7; LENGTH]),
            ("b", last.clone()),
            ("c", vec![7; LENGTH]),
            ("d", vec![7; LENGTH + 1]),
            ("e", first),
            ("f", last),
            ("g", vec![7; LENGTH]),
            ("locked", vec![7; LENGTH]),
        ];
        let paths: Vec<_> = files
            .iter()
            .map(|(name, _)| root.path().join(name))
            .collect();
        for ((_, content), path) in files.iter().zip(&paths) {
            fs::write(path, content).unwrap();
        }
        fs::set_permissions(&paths[7], fs::Permissions::from_mode(0o000)).unwrap();
        let link = root.path().join("link");
        symlink(&paths[0], &link).unwrap();
        let missing = root.path().join("missing");
        let all = paths.iter().cloned().chain([link, missing]).collect();

        let mut copies = Copies::start(root.path(), all).unwrap();
        wait(&mut copies);

        let others = |copies: &Copies, index: usize| -> Vec<PathBuf> {
            let others = copies.groups.others(&paths[index]);
            others.into_iter().map(Path::to_path_buf).collect()
        };
        assert_eq!(others(&copies, 0), [paths[2].clone(), paths[6].clone()]);
        assert_eq!(others(&copies, 1), [paths[5].clone()]);
        assert_eq!(copies.groups.0.len(), 5);
        assert!(!copies.groups.has(&paths[3]) && !copies.groups.has(&paths[4]));

        copies.forget(&paths[5]);
        copies.forget(&paths[2]);
        assert!(!copies.groups.has(&paths[1]), "it was the last copy");
        assert_eq!(others(&copies, 0), [paths[6].clone()]);
        copies.forget(root.path());
        assert!(copies.groups.0.is_empty());
    }

    #[test]
    fn tells_how_much_is_done() {
        let root = tempdir().unwrap();
        let paths = ["a", "b", "c"].map(|name| root.path().join(name));
        for (path, byte) in paths.iter().zip([7, 7, 8]) {
            fs::write(path, vec![byte; LENGTH]).unwrap();
        }
        let (events, receiver) = mpsc::channel();

        run(paths.to_vec(), &events).unwrap();

        let percents = receiver.try_iter().filter_map(|event| match event {
            Event::Percent(percent) => Some(percent),
            Event::Group(_) => None,
        });
        assert_eq!(percents.collect::<Vec<_>>(), [62, 91, 100]);
        drop(receiver);
        assert!(
            run(paths.to_vec(), &events).is_err(),
            "nobody needs the rest"
        );
    }

    #[test]
    fn never_reads_what_is_only_in_the_cloud() {
        let root = tempdir().unwrap();
        let paths = ["a", "b"].map(|name| root.path().join(name));
        for path in &paths {
            // It has a length, but takes no space, as a file in the cloud.
            File::create(path).unwrap().set_len(20_000_000).unwrap();
        }

        assert!(paths.iter().all(|path| length(path).is_none()));
        assert!(read(&paths[0], 0).is_err());
        assert_eq!(split(paths.to_vec(), 0).count(), 0);
    }
}
