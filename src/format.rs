//! Turns scan values into text that is safe to print.

use std::{cmp::Ordering, ffi::OsStr, time::SystemTime};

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
    let Some(modified) = modified else {
        return "unknown".into();
    };
    let days = now
        .duration_since(modified)
        .map_or(0, |age| age.as_secs() / SECONDS_PER_DAY);
    match days {
        0 => "today".into(),
        1 => "1 day".into(),
        2..60 => format!("{days} days"),
        60..730 => format!("{} months", days / 30),
        _ => format!("{} years", days / 365),
    }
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
}
