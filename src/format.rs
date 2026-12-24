//! Turns scan values into text that is safe to print.

use std::{cmp::Ordering, ffi::OsStr, path::Path, time::SystemTime};

use ratatui::text::Span;

use crate::scan::Entry;

const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

/// Formats a size in decimal units, as Finder does, rounded down.
pub(crate) fn size(bytes: u64) -> String {
    let mut divisor = 1;
    let mut unit = "B";
    for next in ["kB", "MB", "GB", "TB"] {
        if bytes / divisor < 1000 {
            break;
        }
        divisor *= 1000;
        unit = next;
    }
    if divisor == 1 {
        return format!("{bytes} B");
    }
    let tenths = bytes / (divisor / 10);
    format!("{}.{} {unit}", tenths / 10, tenths % 10)
}

/// Counts items in words.
pub(crate) fn items(count: usize) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} item{plural}")
}

/// Formats how a size changed, with its sign.
pub(crate) fn change(before: u64, after: u64) -> String {
    let difference = size(after.abs_diff(before));
    match after.cmp(&before) {
        Ordering::Less => format!("-{difference}"),
        Ordering::Equal => "no change".into(),
        Ordering::Greater => format!("+{difference}"),
    }
}

/// Formats how long ago `modified` was. A date in the future counts as today.
pub(crate) fn age(modified: Option<SystemTime>, now: SystemTime) -> String {
    match days_since(modified, now) {
        None => "unknown".into(),
        Some(0) => "today".into(),
        Some(1) => "1 day".into(),
        Some(days @ 2..60) => format!("{days} days"),
        Some(days @ 60..730) => format!("{} months", days / 30),
        Some(days) => format!("{} years", days / 365),
    }
}

/// Full days from `modified` to `now`, and 0 for a date in the future.
pub(crate) fn days_since(modified: Option<SystemTime>, now: SystemTime) -> Option<u64> {
    let age = now.duration_since(modified?).unwrap_or_default();
    Some(age.as_secs() / SECONDS_PER_DAY)
}

/// How many columns a terminal needs for `text`.
pub(crate) fn columns(text: &str) -> usize {
    Span::raw(text).width()
}

/// Cuts the middle out of a text that needs more than `max` columns. The end
/// of a file name tells its kind, and often its version, so it stays.
pub(crate) fn shorten(text: &str, max: usize) -> String {
    if columns(text) <= max {
        return text.into();
    }
    let end = max / 3;
    let head: String = start(text.chars(), max.saturating_sub(end + 1)).collect();
    let tail: Vec<char> = start(text.chars().rev(), end).collect();
    let tail: String = tail.into_iter().rev().collect();
    format!("{head}…{tail}")
}

/// The first characters that fit in `room` columns.
fn start(text: impl Iterator<Item = char>, room: usize) -> impl Iterator<Item = char> {
    text.scan(0, move |used, c| {
        *used += columns(c.encode_utf8(&mut [0; 4]));
        (*used <= room).then_some(c)
    })
}

/// The path of a folder, with `~` for the home folder.
pub(crate) fn folder(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(inside) if inside.as_os_str().is_empty() => "~".into(),
        Some(inside) => format!("~/{}", printable(inside.as_os_str())),
        None => printable(path.as_os_str()),
    }
}

/// The name of an entry, with a slash after a folder.
pub(crate) fn name(entry: &Entry) -> String {
    title(&entry.name, entry.is_dir)
}

/// The same for something that is not an entry.
pub(crate) fn title(name: &OsStr, is_dir: bool) -> String {
    let slash = if is_dir { "/" } else { "" };
    format!("{}{slash}", printable(name))
}

/// Makes a file name or path safe to print. Anyone can put escape sequences in
/// a file name, and those could move the cursor or hide the real name.
pub(crate) fn printable(name: &OsStr) -> String {
    name.to_string_lossy()
        .chars()
        .map(|c| if is_unsafe(c) { '\u{FFFD}' } else { c })
        .collect()
}

/// Control characters, and the marks that reverse the direction of text.
fn is_unsafe(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn size_picks_the_unit_and_rounds_down() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(999), "999 B");
        assert_eq!(size(1000), "1.0 kB");
        assert_eq!(size(999_999), "999.9 kB");
        assert_eq!(size(1_850_000_000), "1.8 GB");
        assert_eq!(size(12_000_000_000_000_000), "12000.0 TB");
    }

    #[test]
    fn change_shows_the_direction() {
        assert_eq!(change(1_000_000, 9_300_000_000), "+9.2 GB");
        assert_eq!(change(2_500_000, 1_000_000), "-1.5 MB");
        assert_eq!(change(5, 5), "no change");
    }

    #[test]
    fn age_uses_days_months_and_years() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(5000 * SECONDS_PER_DAY);
        let ago = |days| Some(now - Duration::from_secs(days * SECONDS_PER_DAY));
        assert_eq!(age(ago(0), now), "today");
        assert_eq!(age(ago(1), now), "1 day");
        assert_eq!(age(ago(59), now), "59 days");
        assert_eq!(age(ago(60), now), "2 months");
        assert_eq!(age(ago(730), now), "2 years");
        assert_eq!(age(None, now), "unknown");
    }

    #[test]
    fn a_date_in_the_future_is_today() {
        let now = SystemTime::UNIX_EPOCH;
        assert_eq!(age(Some(now + Duration::from_secs(90_000)), now), "today");
    }

    #[test]
    fn printable_removes_terminal_control_but_keeps_text() {
        assert_eq!(
            printable(OsStr::new("a\u{1b}[2Jb\n")),
            "a\u{FFFD}[2Jb\u{FFFD}"
        );
        assert_eq!(
            printable(OsStr::new("a\u{202E}gpj.exe")),
            "a\u{FFFD}gpj.exe"
        );
        assert_eq!(printable(OsStr::new("İstanbul 🐟")), "İstanbul 🐟");
    }

    #[test]
    fn shorten_keeps_the_start_and_the_end_of_a_name() {
        assert_eq!(shorten("notes.md", 8), "notes.md");
        assert_eq!(shorten("a-very-long-report.pdf", 12), "a-very-….pdf");
        assert_eq!(shorten("報告書報告書.pdf", 11), "報告書…pdf");
        for max in 1..30 {
            assert!(columns(&shorten("報告書-a-very-long-name.tar.gz", max)) <= max);
        }
    }

    #[test]
    fn folder_shows_the_home_folder_as_a_tilde() {
        let home = Some(Path::new("/home/me"));
        assert_eq!(folder(Path::new("/home/me"), home), "~");
        assert_eq!(folder(Path::new("/home/me/a/b"), home), "~/a/b");
        assert_eq!(folder(Path::new("/home/meter"), home), "/home/meter");
        assert_eq!(folder(Path::new("/tmp"), None), "/tmp");
    }

    #[test]
    fn name_marks_a_folder() {
        assert_eq!(name(&Entry::example("photos/", 1, 0)), "photos/");
        assert_eq!(name(&Entry::example("photo.jpg", 1, 0)), "photo.jpg");
    }
}
