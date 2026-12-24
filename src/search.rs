//! The sonar: finds entries by their name, size and age.
//!
//! A search is a few words, and an entry has to fit all of them: `>500mb` is a
//! size, `>1y` is an age, `=` is a file with a copy, and every other word is a
//! part of the name.

use std::{ffi::OsStr, path::PathBuf, rc::Rc, time::SystemTime};

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::{copies::Groups, format, scan::Entry};

/// The units of a size, in bytes.
const SIZES: [(&str, u64); 5] = [
    ("b", 1),
    ("kb", 1_000),
    ("mb", 1_000_000),
    ("gb", 1_000_000_000),
    ("tb", 1_000_000_000_000),
];
/// The units of an age, in days.
const AGES: [(&str, u64); 4] = [("d", 1), ("w", 7), ("mo", 30), ("y", 365)];

/// What the user looks for.
#[derive(Debug)]
pub(crate) struct Search {
    rules: Vec<Rule>,
    /// The time that the ages count from.
    now: SystemTime,
    /// The files that have a copy.
    pub(crate) copies: Rc<Groups>,
}

#[derive(Debug)]
enum Rule {
    /// A part of the name, as [`fold`] returns it.
    Name(String),
    Size(Limit),
    /// In days.
    Age(Limit),
    /// Another file has the same content.
    Copy,
}

#[derive(Debug)]
struct Limit {
    /// The number is the least that fits. Otherwise everything below it fits.
    is_least: bool,
    number: u64,
}

impl Limit {
    fn fits(&self, number: u64) -> bool {
        (number >= self.number) == self.is_least
    }
}

/// What the sonar hears from an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Echo {
    /// The entry itself fits.
    pub(crate) is_match: bool,
    /// How many large files and folders inside fit.
    pub(crate) inside: usize,
}

impl Search {
    /// Reads the words of the user, or returns nothing if one of them is not
    /// clear.
    pub(crate) fn parse(text: &str, now: SystemTime) -> Option<Self> {
        let rules = text.split_whitespace().map(rule).collect::<Option<_>>()?;
        Some(Self {
            rules,
            now,
            copies: Rc::default(),
        })
    }

    /// Whether somebody has to compare the files for this search.
    pub(crate) fn needs_copies(&self) -> bool {
        self.rules.iter().any(|rule| matches!(rule, Rule::Copy))
    }

    /// Without any words, there is nothing to look for.
    pub(crate) fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Listens to an entry, and to what is known about the inside of it.
    pub(crate) fn echo(&self, entry: &Entry) -> Option<Echo> {
        // The list has the entry itself too, and a folder comes before
        // everything in it.
        let own = entry.large.iter().map(|it| &it.path).min();
        let inside = entry.large.iter().filter(|it| {
            let name = it.path.file_name().unwrap_or_default();
            let path = Some(&it.path);
            path != own && self.fits(path, name, it.is_dir, it.bytes, it.modified)
        });
        let echo = Echo {
            is_match: self.fits(own, &entry.name, entry.is_dir, entry.bytes, entry.modified),
            inside: inside.count(),
        };
        (echo.is_match || echo.inside > 0).then_some(echo)
    }

    /// `path` is known only for what is large.
    fn fits(
        &self,
        path: Option<&PathBuf>,
        name: &OsStr,
        is_dir: bool,
        bytes: u64,
        modified: Option<SystemTime>,
    ) -> bool {
        self.rules.iter().all(|rule| match rule {
            Rule::Name(part) => fold(&format::title(name, is_dir)).contains(part),
            Rule::Size(limit) => limit.fits(bytes),
            Rule::Age(limit) => {
                format::days_since(modified, self.now).is_some_and(|days| limit.fits(days))
            }
            Rule::Copy => path.is_some_and(|path| self.copies.has(path)),
        })
    }
}

/// Reads one word. A number needs its unit, because `>5` can be a size or an
/// age.
fn rule(word: &str) -> Option<Rule> {
    let word = fold(word);
    let (is_least, amount) = match (word.strip_prefix('>'), word.strip_prefix('<')) {
        (Some(amount), _) => (true, amount),
        (_, Some(amount)) => (false, amount),
        _ if word == "=" => return Some(Rule::Copy),
        _ => return Some(Rule::Name(word)),
    };
    let (digits, unit) = amount.split_at(amount.find(char::is_alphabetic)?);
    let find = |units: &[(&str, u64)]| units.iter().find(|it| it.0 == unit).map(|it| it.1);
    let limit = |unit| {
        let number = count(digits, unit)?;
        Some(Limit { is_least, number })
    };
    match (find(&SIZES), find(&AGES)) {
        (Some(unit), _) => limit(unit).map(Rule::Size),
        (_, Some(unit)) => limit(unit).map(Rule::Age),
        _ => None,
    }
}

/// How much `digits` of a unit are, for example `1.5` or `1,5`.
fn count(digits: &str, unit: u64) -> Option<u64> {
    let (whole, part) = digits.split_once(['.', ',']).unwrap_or((digits, ""));
    let number: u64 = format!("{whole}{part}").parse().ok()?;
    let parts = 10_u64.checked_pow(u32::try_from(part.len()).ok()?)?;
    Some(number.checked_mul(unit)? / parts)
}

/// Letters without their case and their marks, so that `ozet` finds `Özet`.
/// Unicode has two ways to write such a letter, and a file name can use either.
fn fold(text: &str) -> String {
    let letters = text.nfd().filter(|letter| !is_combining_mark(*letter));
    let letters = letters.flat_map(char::to_lowercase);
    // The one without a dot is a letter of its own, but its capital is `I`.
    letters.map(|it| if it == 'ı' { 'i' } else { it }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::Large;

    const MB: u64 = 1_000_000;

    fn search(text: &str) -> Search {
        Search::parse(text, Entry::now()).unwrap()
    }

    /// Whether the text finds an entry with this name, size and age.
    fn finds(text: &str, (name, bytes, days): (&str, u64, u64)) -> bool {
        let echo = search(text).echo(&Entry::example(name, bytes, days));
        echo.is_some_and(|it| it.is_match)
    }

    #[test]
    fn finds_a_part_of_the_name() {
        for text in ["film", ".MP4", "fi mp4", "holiday-f", "", "  "] {
            assert!(finds(text, ("Holiday-Film.mp4", MB, 0)), "{text}");
        }
        for text in ["films", "film .mov", "mp4/"] {
            assert!(!finds(text, ("Holiday-Film.mp4", MB, 0)), "{text}");
        }
        assert!(finds("/", ("photos/", MB, 0)), "a slash finds folders");
        assert!(search(" ").is_empty() && !search("a").is_empty());
    }

    #[test]
    fn marks_and_dots_on_letters_do_not_matter() {
        let one = "\u{d6}zet I\u{15f}\u{131}k.pdf";
        let other = "O\u{308}zet Is\u{327}\u{131}k.pdf";
        for name in [one, other] {
            for text in ["özet", "ozet", "ÖZET", "ışık", "isik", "IŞIK", "İŞİK"] {
                assert!(finds(text, (name, MB, 0)), "{text}");
            }
        }
    }

    #[test]
    fn compares_sizes() {
        let half = ("a", 500 * MB, 0);
        for text in [
            ">500mb",
            ">0.5GB",
            ">0,5gb",
            "<1gb",
            ">1b <2tb",
            ">499999kb",
        ] {
            assert!(finds(text, half), "{text}");
        }
        for text in ["<500mb", ">501mb", ">0.51gb", "<1gb >1gb"] {
            assert!(!finds(text, half), "{text}");
        }
    }

    #[test]
    fn compares_ages() {
        let old = ("a", MB, 400);
        for text in [">1y", ">13mo", ">57w", ">400d", "<2y", "<1.5y"] {
            assert!(finds(text, old), "{text}");
        }
        for text in ["<1y", ">401d", "<400d"] {
            assert!(!finds(text, old), "{text}");
        }
        let mut entry = Entry::example("a", MB, 0);
        entry.modified = None;
        for text in ["<1y", ">1y"] {
            assert_eq!(search(text).echo(&entry), None, "nobody knows its age");
        }
    }

    #[test]
    fn needs_copies_only_for_its_sign() {
        assert!(search("a =").needs_copies());
        assert!(!search("a=b").needs_copies());
        let mut entry = Entry::example("a", MB, 0);
        entry.large = vec![Large::example("/home/a", MB)];
        assert_eq!(search("=").echo(&entry), None, "nothing is compared yet");
    }

    #[test]
    fn asks_again_when_a_word_is_not_clear() {
        for text in [
            ">",
            "<",
            ">500",
            ">mb",
            ">5m",
            "a >5 b",
            ">1.2.3mb",
            ">-1mb",
            ">99999999999tb",
            ">0.00000000000000000000001b",
        ] {
            assert!(Search::parse(text, Entry::now()).is_none(), "{text}");
        }
    }

    #[test]
    fn hears_what_is_inside_of_a_folder() {
        let mut entry = Entry::example("films/", 900 * MB, 5);
        entry.large = vec![
            Large::example("/home/films/a.mp4", 300 * MB),
            Large::example("/home/films/films/b.mp4", 600 * MB),
            Large::example("/home/films/", 900 * MB),
            Large::example("/home/films/films/", 600 * MB),
        ];
        let echo = |text: &str| search(text).echo(&entry);
        let expected = |is_match, inside| Some(Echo { is_match, inside });

        assert_eq!(echo(".mp4"), expected(false, 2));
        assert_eq!(echo("films"), expected(true, 1));
        assert_eq!(echo(">800mb"), expected(true, 0));
        assert_eq!(echo("b.mp4 >500mb"), expected(false, 1));
        assert_eq!(echo(".mov"), None);
    }
}
