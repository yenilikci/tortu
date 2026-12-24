//! The time machine: folders as the record of an earlier day tells them.
//!
//! A record holds only what took [`LARGE_BYTES`](crate::scan::LARGE_BYTES) or
//! more, so the small things of that day are missing.

use std::{
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use jiff::civil::Date;

use crate::{
    forecast, format,
    growth::Comparison,
    history::{self, History, Record},
    report,
    scan::{Entry, Large, Stamp},
};

/// The records of the home folder.
#[derive(Debug)]
pub(crate) struct Records {
    /// Without symbolic links, as the aquarium has it.
    home: PathBuf,
    history: History,
}

impl Records {
    pub(crate) fn new(home: PathBuf, history: History) -> Self {
        Self { home, history }
    }

    /// The records of the user who runs this program.
    pub(crate) fn find() -> Self {
        let home = history::home();
        let history = History::of(&home);
        Self::new(home, history)
    }

    /// The newest record before `day`.
    ///
    /// # Errors
    ///
    /// Returns an error if the records cannot be listed.
    pub(crate) fn before(&self, day: Date) -> io::Result<Option<Past>> {
        let found = self.history.newest(|it| *it < day)?;
        self.look(found.record)
    }

    /// The oldest record after `day`, but not the one of today, because the
    /// aquarium shows today itself.
    ///
    /// # Errors
    ///
    /// Returns an error if the records cannot be listed.
    pub(crate) fn after(&self, day: Date) -> io::Result<Option<Past>> {
        let today = report::today();
        let found = self.history.oldest(|it| *it > day && *it < today)?;
        self.look(found.record)
    }

    /// When the disk is full, if the records are enough to tell.
    pub(crate) fn forecast(&self) -> Option<String> {
        forecast::tell(&self.home, &self.history)
    }

    fn look(&self, found: Option<(Date, Record)>) -> io::Result<Option<Past>> {
        let Some((day, record)) = found else {
            return Ok(None);
        };
        let earlier = self.history.newest(|it| *it < day)?.record;
        Ok(Some(Past {
            home: self.home.clone(),
            day,
            record,
            earlier,
        }))
    }
}

/// The home folder on an earlier day.
#[derive(Debug)]
pub(crate) struct Past {
    home: PathBuf,
    pub(crate) day: Date,
    record: Record,
    /// The record before, which tells what grew.
    earlier: Option<(Date, Record)>,
}

impl Past {
    /// Since when the growth of the entries counts.
    pub(crate) fn since(&self) -> Option<Date> {
        self.earlier.as_ref().map(|(day, _)| *day)
    }

    /// The same time of the day as now. What changed later on that day counts
    /// as new, like a date in the future.
    pub(crate) fn now(&self) -> SystemTime {
        let age = self.day.duration_until(report::today());
        SystemTime::now() - Duration::from_secs(age.as_secs().unsigned_abs())
    }

    /// The day, and how long ago it was.
    pub(crate) fn title(&self) -> String {
        let age = format::age(Some(self.now()), SystemTime::now());
        format!("{}, {age} ago", self.day)
    }

    /// Whether the record is about `folder`.
    pub(crate) fn covers(&self, folder: &Path) -> bool {
        folder.starts_with(&self.home)
    }

    /// What `folder` took, or nothing if it is not in the record: it did not
    /// exist, or it was too small.
    pub(crate) fn size(&self, folder: &Path) -> Option<u64> {
        let path = folder.strip_prefix(&self.home).ok()?;
        self.record.sizes.get(path).map(|fact| fact.bytes)
    }

    /// The entries of `folder`, and how much each of them grew.
    pub(crate) fn entries(&self, folder: &Path) -> Vec<(Entry, u64)> {
        let earlier = self.earlier.as_ref();
        let comparison = earlier.map(|(_, record)| Comparison::new(record, &self.record));
        let mut entries: Vec<(Entry, u64)> = Vec::new();
        for (path, fact) in &self.record.sizes {
            let (bytes, modified) = (fact.bytes, fact.modified());
            let is_dir = self.record.is_dir(path);
            let full = self.home.join(path);
            if let (Some(name), true) = (path.file_name(), full.parent() == Some(folder)) {
                let entry = Entry {
                    name: name.into(),
                    is_dir,
                    bytes,
                    modified,
                    large: Vec::new(),
                    stamp: Stamp::default(),
                };
                let grown = comparison.as_ref().map(|it| it.growth(path));
                entries.push((entry, grown.unwrap_or_default()));
            }
            // A folder comes right before everything in it.
            if let Some((entry, _)) = entries.last_mut()
                && full.starts_with(folder.join(&entry.name))
            {
                entry.large.push(Large {
                    path: full,
                    is_dir,
                    bytes,
                    modified,
                });
            }
        }
        entries
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;

    use jiff::ToSpan;
    use tempfile::{TempDir, tempdir};

    use super::*;

    /// Records of a home folder: how many days ago, and the lines.
    pub(crate) fn records(days: &[(i64, &str)]) -> (Records, PathBuf, TempDir) {
        let root = tempdir().unwrap();
        let home = fs::canonicalize(root.path()).unwrap();
        let history = History {
            folder: home.join("records"),
        };
        fs::create_dir(&history.folder).unwrap();
        for (ago, lines) in days {
            let day = report::today().checked_sub(ago.days()).unwrap();
            let file = history.folder.join(format!("{day}.tsv"));
            fs::write(file, format!("tortu-history 2\n{lines}")).unwrap();
        }
        (Records::new(home.clone(), history), home, root)
    }

    #[test]
    fn knows_what_is_inside_of_a_folder() {
        let lines = "9\t\n8\ta/\n7\ta/b/\n6\ta/b/c\n5\ta.b\n4\td\n";
        let (records, home, _root) = records(&[(1, lines)]);
        let past = records.before(report::today()).unwrap().unwrap();

        let entries = past.entries(&home);

        let inside = |index: usize| {
            let (entry, _): &(Entry, u64) = &entries[index];
            let large = entry.large.iter();
            let paths = large.map(|it| it.path.strip_prefix(&home).unwrap().to_str().unwrap());
            (entry.name.to_str().unwrap(), paths.collect::<Vec<_>>())
        };
        assert_eq!(inside(0), ("a", vec!["a", "a/b", "a/b/c"]));
        assert_eq!(inside(1), ("a.b", vec!["a.b"]));
        assert_eq!(inside(2), ("d", vec!["d"]));
        assert_eq!(past.entries(&home.join("a"))[0].0.large.len(), 2);
    }

    /// How many days ago the record is.
    fn ago(past: io::Result<Option<Past>>) -> Option<i64> {
        let hours = past
            .unwrap()?
            .day
            .duration_until(report::today())
            .as_hours();
        Some(hours / 24)
    }

    #[test]
    fn goes_from_record_to_record() {
        let (records, _, _root) = records(&[(0, ""), (1, ""), (3, ""), (4, "broken\n"), (9, "")]);
        let day = |ago: i64| report::today().checked_sub(ago.days()).unwrap();

        let before = [0, 1, 3, 9].map(|it| ago(records.before(day(it))));
        assert_eq!(before, [Some(1), Some(3), Some(9), None]);
        let after = [9, 3, 1, 0].map(|it| ago(records.after(day(it))));
        assert_eq!(after, [Some(3), Some(1), None, None]);

        fs::remove_dir_all(&records.history.folder).unwrap();
        assert!(records.before(day(0)).unwrap().is_none());
        fs::write(&records.history.folder, "in the way").unwrap();
        assert!(records.before(day(0)).is_err() && records.after(day(9)).is_err());
    }

    #[test]
    fn shows_a_folder_as_it_was() {
        let new = "900000000\t\n600000000\twork/\t86400\n500000000\twork/film.mov\t172800\n\
                   70000000\twork/old/\t0\n200000000\tdisk\n";
        let old = "300000000\t\n80000000\twork/film.mov\n70000000\twork/old/\n";
        let (records, home, _root) = records(&[(2, new), (5, old)]);
        let past = records.before(report::today()).unwrap().unwrap();

        let entries = |folder: &Path| {
            let entries = past.entries(folder).into_iter();
            let short = entries.map(|(it, grown)| {
                let days = it.modified.map(|date| {
                    let age = date.duration_since(SystemTime::UNIX_EPOCH).unwrap();
                    age.as_secs() / 86_400
                });
                let name = it.name.into_string().unwrap();
                (
                    name,
                    it.is_dir,
                    it.bytes / 1_000_000,
                    days,
                    grown / 1_000_000,
                )
            });
            short.collect::<Vec<_>>()
        };
        assert_eq!(
            entries(&home),
            [
                ("disk".into(), false, 200, None, 200),
                ("work".into(), true, 600, Some(1), 600)
            ]
        );
        assert_eq!(
            entries(&home.join("work")),
            [
                ("film.mov".into(), false, 500, Some(2), 420),
                ("old".into(), true, 70, Some(0), 0)
            ]
        );
        assert_eq!(entries(&home.join("gone")), []);
        assert_eq!(past.size(&home), Some(900_000_000));
        assert_eq!(past.size(&home.join("gone")), None);
        assert_eq!(past.size(Path::new("/")), None);
        assert!(past.covers(&home.join("gone")) && !past.covers(Path::new("/")));

        let then = past.now();
        let age = SystemTime::now().duration_since(then).unwrap();
        assert_eq!(age.as_secs() / 86_400, 2);
        assert_eq!(past.title(), format!("{}, 2 days ago", past.day));
        let days = past.day.duration_until(report::today());
        let more = past.since().unwrap().duration_until(report::today());
        assert_eq!((days.as_hours(), more.as_hours()), (48, 120));
    }

    #[test]
    fn the_first_record_shows_no_growth() {
        let (records, home, _root) = records(&[(2, "90000000\t\n90000000\tdisk\n")]);
        let past = records.before(report::today()).unwrap().unwrap();

        assert_eq!(past.since(), None);
        assert_eq!(past.entries(&home)[0].1, 0);
    }
}
