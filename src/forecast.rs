//! Estimates when the disk is full, from the records of the last days.

use std::path::Path;

use jiff::{ToSpan, civil::Date};

use crate::{history::History, report};

/// How many days back the records count. Older ones tell little about today.
const DAYS: i32 = 30;
/// A few records of a few days are only chance.
const FEWEST_RECORDS: usize = 4;
const FEWEST_DAYS: i32 = 7;

/// Tells when the disk of the home folder is full, or nothing if the records are
/// too few or do not grow steadily.
pub(crate) fn tell(home: &Path, history: &History) -> Option<String> {
    let start = report::today().checked_sub(DAYS.days()).ok()?;
    let pace = pace(&history.totals_after(start).ok()?)?;
    let disk = rustix::fs::statvfs(home).ok()?;
    let free = disk.f_bavail.saturating_mul(disk.f_frsize);
    let end = when(free / pace);
    Some(format!(
        "At the pace of the last {DAYS} days, the disk {end}."
    ))
}

/// How much of the disk with `folder` nobody can use any more, in percent.
pub(crate) fn percent_used(folder: &Path) -> Option<u8> {
    let disk = rustix::fs::statvfs(folder).ok()?;
    let used = disk.f_blocks.saturating_sub(disk.f_bavail);
    u8::try_from(used * 100 / disk.f_blocks.max(1)).ok()
}

/// How many bytes a day the totals grow. This is the median of the growth
/// between every two days, so one large download does not change much.
fn pace(totals: &[(Date, u64)]) -> Option<u64> {
    let mut paces = Vec::new();
    for (index, (day, bytes)) in totals.iter().enumerate() {
        for (earlier, before) in &totals[..index] {
            let days = i128::from(days_between(*earlier, *day));
            paces.push((i128::from(*bytes) - i128::from(*before)) / days);
        }
    }
    let (first, last) = (totals.first()?.0, totals.last()?.0);
    if totals.len() < FEWEST_RECORDS || days_between(first, last) < FEWEST_DAYS {
        return None;
    }
    paces.sort_unstable();
    // Steady growth: at least three of four pairs grow.
    let is_steady = paces[paces.len() / 4] > 0;
    let median = u64::try_from(paces[paces.len() / 2]).ok()?;
    is_steady.then_some(median)
}

fn days_between(earlier: Date, later: Date) -> i32 {
    (later - earlier).get_days()
}

/// The end of a sentence about the disk. The further away, the less exact.
fn when(days: u64) -> String {
    let (count, unit) = match days {
        0 => return "is full in less than a day".into(),
        1 => return "is full in about 1 day".into(),
        2..14 => (days, "days"),
        14..60 => (days / 7, "weeks"),
        60..730 => (days / 30, "months"),
        _ => return "has room for more than 2 years".into(),
    };
    format!("is full in about {count} {unit}")
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    const GB: u64 = 1_000_000_000;

    /// Totals in GB, each with its day in December.
    fn pace_of(totals: &[(i8, u64)]) -> Option<u64> {
        let total = |(day, size): &(i8, u64)| (date(2026, 12, *day), size * GB);
        pace(&totals.iter().map(total).collect::<Vec<_>>())
    }

    #[test]
    fn steady_growth_has_a_pace() {
        let steady = [(1, 100), (3, 104), (8, 114), (11, 120)];
        assert_eq!(pace_of(&steady), Some(2 * GB));
        // 300 GB came on one day and left again.
        let with_a_jump = [(1, 100), (2, 102), (3, 404), (4, 106), (8, 114), (11, 120)];
        assert_eq!(pace_of(&with_a_jump), Some(2 * GB));
    }

    #[test]
    fn says_nothing_without_enough_steady_growth() {
        assert_eq!(pace_of(&[]), None);
        assert_eq!(pace_of(&[(1, 100), (5, 110), (20, 130)]), None);
        assert_eq!(pace_of(&[(1, 100), (2, 110), (3, 120), (7, 130)]), None);
        let up_and_down = [(1, 100), (4, 140), (8, 90), (12, 130), (16, 95), (20, 120)];
        assert_eq!(pace_of(&up_and_down), None);
        assert_eq!(pace_of(&[(1, 100), (5, 90), (9, 80), (13, 70)]), None);
        assert_eq!(pace_of(&[(1, 100), (5, 100), (9, 100), (13, 100)]), None);
    }

    #[test]
    fn reads_how_full_a_disk_is() {
        let used = percent_used(&std::env::temp_dir());
        assert!(used.is_some_and(|it| it <= 100), "{used:?}");
        assert_eq!(percent_used(Path::new("/no/such/folder")), None);
    }

    #[test]
    fn is_less_exact_the_further_away_it_is() {
        for (days, text) in [
            (0, "is full in less than a day"),
            (1, "is full in about 1 day"),
            (13, "is full in about 13 days"),
            (14, "is full in about 2 weeks"),
            (59, "is full in about 8 weeks"),
            (60, "is full in about 2 months"),
            (729, "is full in about 24 months"),
            (730, "has room for more than 2 years"),
        ] {
            assert_eq!(when(days), text);
        }
    }
}
