//! Finds what made the home folder grow or shrink between two records.

use std::{
    cmp::Reverse,
    collections::BTreeMap,
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    slice,
};

use jiff::civil::Date;

use crate::{
    history::Record,
    scan::{Entry, LARGE_BYTES, Skipped},
};

/// The sizes in a record that can be compared.
type Sizes<'a> = BTreeMap<&'a Path, u64>;

/// Two records, without what only one of the two scans could read. That would
/// look like growth when a folder becomes readable.
#[derive(Debug)]
pub(crate) struct Comparison<'a> {
    before: Sizes<'a>,
    after: Sizes<'a>,
    /// How many files and folders only one of the two scans could read.
    pub(crate) left_out: usize,
}

/// How many bytes a file or folder grew or shrank.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Difference<'a> {
    pub(crate) path: &'a Path,
    pub(crate) bytes: u64,
}

impl<'a> Comparison<'a> {
    pub(crate) fn new(before: &'a Record, after: &'a Record) -> Self {
        let left_out = before.unreadable.symmetric_difference(&after.unreadable);
        Self {
            before: readable_in_both(before, after),
            after: readable_in_both(after, before),
            left_out: left_out.count(),
        }
    }

    /// The size of the whole home folder before and after.
    pub(crate) fn total(&self) -> (u64, u64) {
        let total = |sizes: &Sizes<'_>| sizes.get(Path::new("")).copied().unwrap_or_default();
        (total(&self.before), total(&self.after))
    }

    /// What explains the growth, the most first.
    pub(crate) fn grown(&self) -> Vec<Difference<'a>> {
        causes(&self.before, &self.after)
    }

    /// What explains the space that became free, the most first.
    pub(crate) fn shrunk(&self) -> Vec<Difference<'a>> {
        causes(&self.after, &self.before)
    }

    /// How much the file or folder at `path` grew, or 0 if it did not or nobody
    /// knows.
    pub(crate) fn growth(&self, path: &Path) -> u64 {
        let after = self.after.get(path).copied().unwrap_or_default();
        growth(self.before.get(path), after).unwrap_or_default()
    }
}

/// The sizes of `record` without what the scan of `other` could not read.
fn readable_in_both<'a>(record: &'a Record, other: &Record) -> Sizes<'a> {
    let sizes = record.sizes.iter();
    let mut sizes: Sizes<'a> = sizes
        .map(|(path, fact)| (path.as_path(), fact.bytes))
        .collect();
    for hidden in other.unreadable.difference(&record.unreadable) {
        // Not in a record means too small to matter.
        let Some(bytes) = sizes.get(hidden.as_path()).copied() else {
            continue;
        };
        sizes.retain(|path, size| {
            if hidden.starts_with(path) {
                *size = size.saturating_sub(bytes);
            }
            !path.starts_with(hidden)
        });
    }
    sizes
}

/// Follows the growth from the top down to the files and folders that explain
/// it. It stops at a folder when no few things inside explain at least 80%.
fn causes<'a>(before: &Sizes<'a>, after: &Sizes<'a>) -> Vec<Difference<'a>> {
    let mut parts: BTreeMap<&Path, Vec<Difference<'a>>> = BTreeMap::new();
    for (path, bytes) in after {
        if let Some(folder) = path.parent()
            && let Some(bytes) = growth(before.get(path), *bytes)
        {
            parts
                .entry(folder)
                .or_default()
                .push(Difference { path, bytes });
        }
    }

    let mut causes = Vec::new();
    // A list instead of recursion: deep folders must not overflow the stack.
    let mut open = parts.remove(Path::new("")).unwrap_or_default();
    while let Some(whole) = open.pop() {
        let mut inside = parts.remove(whole.path).unwrap_or_default();
        inside.retain(|part| part.bytes >= whole.bytes / 5);
        let explained: u64 = inside.iter().map(|part| part.bytes).sum();
        if explained >= whole.bytes / 5 * 4 {
            open.append(&mut inside);
        } else {
            causes.push(whole);
        }
    }
    causes.sort_by_key(|cause| Reverse(cause.bytes));
    causes
}

/// How much something grew, if it certainly grew enough to matter.
fn growth(before: Option<&u64>, after: u64) -> Option<u64> {
    // What is not in a record may have been almost large enough for it.
    let most = before.copied().unwrap_or(LARGE_BYTES);
    let is_certain = after.saturating_sub(most) >= LARGE_BYTES;
    is_certain.then(|| after - before.copied().unwrap_or_default())
}

/// The newest record before today, to compare with what the aquarium scans.
#[derive(Debug)]
pub(crate) struct Baseline {
    pub(crate) day: Date,
    record: Record,
    home: PathBuf,
    device: u64,
}

impl Baseline {
    /// # Errors
    ///
    /// Returns an error if the home folder cannot be read.
    pub(crate) fn new(home: &Path, day: Date, record: Record) -> io::Result<Self> {
        Ok(Self {
            day,
            record,
            // As the aquarium has it, without symbolic links.
            home: fs::canonicalize(home)?,
            device: fs::metadata(home)?.dev(),
        })
    }

    /// Whether `folder` is on the disk of the record. Other disks are not in a
    /// record, so everything on them would look new.
    pub(crate) fn has_disk_of(&self, folder: &Path) -> bool {
        fs::metadata(folder).is_ok_and(|it| it.dev() == self.device)
    }

    /// How much an entry of `folder` grew since the record, or 0 if it did not
    /// or nobody knows. `skipped` is what the scan of the entry left out.
    pub(crate) fn growth(&self, folder: &Path, entry: &Entry, skipped: &[Skipped]) -> u64 {
        let path = folder.join(&entry.name);
        let Ok(path) = path.strip_prefix(&self.home) else {
            return 0;
        };
        let was_hidden = |it: &Path| self.record.unreadable.contains(it);
        if path.ancestors().any(was_hidden) {
            return 0;
        }
        let before = self.record.inside(path);
        let after = Record::new(&self.home, slice::from_ref(entry), skipped);
        Comparison::new(&before, &after).growth(path)
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use tempfile::tempdir;

    use super::*;
    use crate::{
        history::Fact,
        scan::{Large, SkipReason},
    };

    const MB: u64 = 1_000_000;

    /// A record with sizes in MB, and with paths that could not be read.
    fn record(sizes: &[(&str, u64)], unreadable: &[&str]) -> Record {
        let fact = |(path, size): &(&str, u64)| (path.into(), Fact::new(size * MB));
        let sizes = sizes.iter().map(fact);
        Record {
            sizes: sizes.collect(),
            unreadable: unreadable.iter().map(PathBuf::from).collect(),
        }
    }

    /// Paths and changes in MB.
    fn short(differences: &[Difference<'_>]) -> Vec<(String, u64)> {
        let short = |it: &Difference<'_>| (it.path.display().to_string(), it.bytes / MB);
        differences.iter().map(short).collect()
    }

    #[test]
    fn goes_down_to_the_folder_that_grew() {
        let before = record(&[("", 100), ("a", 50), ("a/b", 40), ("a/b/c", 20)], &[]);
        // Many files of 1 MB are not in a record, only the folder is.
        let after = record(
            &[("", 1150), ("a", 1100), ("a/b", 1060), ("a/b/c", 1020)],
            &[],
        );

        let comparison = Comparison::new(&before, &after);

        assert_eq!(comparison.total(), (100 * MB, 1150 * MB));
        assert_eq!(short(&comparison.grown()), [("a/b/c".into(), 1000)]);
        assert_eq!(comparison.shrunk(), []);
        assert_eq!(comparison.left_out, 0);
    }

    #[test]
    fn stops_where_the_growth_spreads_out() {
        let before = record(&[("", 0), ("a", 0)], &[]);
        let few = record(
            &[("", 100), ("a", 100), ("a/x", 50), ("a/y", 35), ("a/z", 15)],
            &[],
        );
        let many = record(
            &[("", 100), ("a", 100), ("a/x", 40), ("a/y", 35), ("a/z", 15)],
            &[],
        );

        let grown = |after| short(&Comparison::new(&before, after).grown());

        assert_eq!(grown(&few), [("a/x".into(), 50), ("a/y".into(), 35)]);
        assert_eq!(grown(&many), [("a".into(), 100)]);
    }

    #[test]
    fn tells_what_grew_and_what_shrank() {
        let before = record(&[("", 900), ("old", 500), ("same", 300), ("work", 90)], &[]);
        let after = record(
            &[("", 700), ("new", 200), ("same", 300), ("work", 190)],
            &[],
        );

        let comparison = Comparison::new(&before, &after);

        assert_eq!(
            short(&comparison.grown()),
            [("new".into(), 200), ("work".into(), 100)]
        );
        assert_eq!(short(&comparison.shrunk()), [("old".into(), 500)]);
    }

    #[test]
    fn ignores_growth_that_is_too_small_to_be_sure_of() {
        // `new` may have had 9 MB before, which is not in a record.
        let before = record(&[("", 100), ("a", 50)], &[]);
        let after = record(&[("", 128), ("a", 59), ("new", 19)], &[]);

        assert_eq!(Comparison::new(&before, &after).grown(), []);
    }

    #[test]
    fn a_folder_that_became_readable_did_not_grow() {
        let locked = record(&[("", 100), ("a", 60)], &["a/locked", "a/small"]);
        let open = record(
            &[
                ("", 930),
                ("a", 890),
                ("a/locked", 800),
                ("a/locked/x", 700),
            ],
            &[],
        );

        let opened = Comparison::new(&locked, &open);
        let closed = Comparison::new(&open, &locked);

        assert_eq!(opened.total(), (100 * MB, 130 * MB));
        assert_eq!(short(&opened.grown()), [("a".into(), 30)]);
        assert_eq!(closed.total(), (130 * MB, 100 * MB));
        assert_eq!(short(&closed.shrunk()), [("a".into(), 30)]);
        assert_eq!((opened.left_out, closed.left_out), (2, 2));
    }

    #[test]
    fn compares_an_entry_with_the_record() {
        let root = tempdir().unwrap();
        let home = fs::canonicalize(root.path()).unwrap();
        let old = record(
            &[("", 900), ("a", 100), ("a/b", 50), ("ab", 700)],
            &["a/locked", "closed"],
        );
        let baseline = Baseline::new(root.path(), date(2026, 12, 24), old).unwrap();
        let grown = |folder: &str, name: &str, sizes: &[(&str, u64)], skipped: &[Skipped]| {
            let large = |(path, size): &(&str, u64)| Large {
                path: home.join(path),
                ..Large::example("", size * MB)
            };
            let entry = Entry {
                large: sizes.iter().map(large).collect(),
                ..Entry::example(name, sizes[0].1 * MB, 0)
            };
            baseline.growth(&home.join(folder), &entry, skipped) / MB
        };
        let locked = Skipped {
            path: home.join("a/locked"),
            reason: SkipReason::Unreadable(io::ErrorKind::PermissionDenied.into()),
        };

        assert_eq!(grown("", "a/", &[("a", 160)], &[locked]), 60);
        let opened = [("a", 960), ("a/locked", 800)];
        assert_eq!(grown("", "a/", &opened, &[]), 60, "it was locked before");
        assert_eq!(grown("a", "b/", &[("a/b", 90)], &[]), 40);
        assert_eq!(grown("a", "b/", &[("a/b", 40)], &[]), 0, "it shrank");
        assert_eq!(grown("a", "new/", &[("a/new", 70)], &[]), 70);
        assert_eq!(grown("closed", "x/", &[("closed/x", 70)], &[]), 0);
        assert_eq!(grown("/other", "a/", &[("/other/a", 500)], &[]), 0);
    }

    #[test]
    fn a_record_is_about_one_disk() {
        let root = tempdir().unwrap();
        let day = date(2026, 12, 24);
        let mut baseline = Baseline::new(root.path(), day, Record::default()).unwrap();
        assert!(baseline.has_disk_of(root.path()));
        assert!(!baseline.has_disk_of(&root.path().join("missing")));

        baseline.device += 1;
        assert!(!baseline.has_disk_of(root.path()));
        assert!(Baseline::new(&root.path().join("missing"), day, Record::default()).is_err());
    }
}
