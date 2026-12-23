//! The text around the aquarium, and the same entries as a list.

use std::{env, time::SystemTime};

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Block,
};

use crate::{app::App, format, scan::Entry, tank, theme::Colors};

const KEYS: [(&str, &str); 6] = [
    ("Tab", "next"),
    ("Enter", "open"),
    ("Backspace", "up"),
    ("Esc", "clear"),
    ("L", "list"),
    ("Q", "quit"),
];

/// How to read the picture, while no entry is selected.
const LEGEND: [(&str, &str); 4] = [
    ("deeper", "older"),
    ("longer", "larger"),
    ("turtle", "folder"),
    ("bones", "over 1 year"),
];

/// The width of a bar in the list.
const BAR: usize = 12;

/// The header, the water, the facts and the keys.
fn areas(area: Rect) -> [Rect; 4] {
    let line = Constraint::Length(1);
    Layout::vertical([line, Constraint::Fill(1), line, line]).areas(area)
}

/// The part of the window that shows the water.
pub(crate) fn water(area: Rect) -> Rect {
    areas(area)[1]
}

pub(crate) fn draw(frame: &mut Frame<'_>, app: &App, now: SystemTime) {
    let [header, main, info, help] = areas(frame.area());
    let colors = app.colors;
    frame.render_widget(Block::new().style(colors.quiet()), frame.area());
    draw_header(frame, header, app);
    if app.shows_list || !tank::fits(main) {
        draw_list(frame, main, app, now);
    } else {
        let buffer = frame.buffer_mut();
        app.tank.draw(main, buffer, app.position(), colors, now);
    }
    let line = match (&app.message, app.entry()) {
        (Some(message), _) => Line::styled(format!(" {message} "), colors.selected()),
        (None, Some(entry)) => details(entry, app, now),
        (None, None) => pairs(&LEGEND, " = ", colors.quiet(), colors.strong()),
    };
    frame.render_widget(line, info);
    let keys = pairs(&KEYS, " ", colors.strong(), colors.quiet());
    frame.render_widget(keys, help);
}

/// The folder on the left, and what the scan found on the right.
fn draw_header(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let colors = app.colors;
    let count = app.tank.entries().len();
    let mut facts = vec![
        Span::styled(format::size(total(app)), colors.number()),
        Span::raw(format!(
            "  {count} item{} ",
            if count == 1 { "" } else { "s" }
        )),
    ];
    if app.skipped > 0 {
        facts.push(Span::raw(format!(" {} not counted ", app.skipped)));
    }
    if app.is_scanning {
        facts.push(Span::styled(" scanning... ", colors.selected()));
    }
    let facts = Line::from(facts).alignment(Alignment::Right);
    let room = usize::from(area.width).saturating_sub(facts.width() + 3);
    let folder = format::folder(&app.folder, env::home_dir().as_deref());
    let folder = format!(" {}", format::shorten(&folder, room));
    frame.render_widget(facts, area);
    frame.render_widget(Span::styled(folder, colors.strong()), area);
}

fn total(app: &App) -> u64 {
    app.tank.entries().map(|entry| entry.bytes).sum()
}

/// Pairs of words in two styles, on one line.
fn pairs(
    words: &[(&'static str, &'static str)],
    between: &'static str,
    first: Style,
    second: Style,
) -> Line<'static> {
    let spans = words.iter().flat_map(|(one, other)| {
        [
            Span::styled(format!(" {one}"), first),
            Span::raw(between),
            Span::styled(format!("{other}  "), second),
        ]
    });
    spans.collect()
}

/// What is known about the selected entry.
fn details(entry: &Entry, app: &App, now: SystemTime) -> Line<'static> {
    let colors = app.colors;
    let percent = entry.bytes.saturating_mul(100) / total(app).max(1);
    let name = format::shorten(&format::name(entry), 40);
    Line::from(vec![
        Span::styled(format!(" {name} "), colors.selected()),
        Span::styled(format!("  {}", format::size(entry.bytes)), colors.number()),
        Span::raw(format!("  {percent}% of this folder")),
        Span::styled(format!("  {}", age(entry, now)), colors.strong()),
        Span::raw(format!("  {}", tank::species(entry, now).meaning())),
    ])
}

fn age(entry: &Entry, now: SystemTime) -> String {
    format::age(entry.modified, now)
}

/// The same entries as text, one page at a time.
fn draw_list(frame: &mut Frame<'_>, area: Rect, app: &App, now: SystemTime) {
    let height = usize::from(area.height).max(1);
    let selected = app.position();
    let start = selected.unwrap_or_default() / height * height;
    let largest = app
        .tank
        .entries()
        .next()
        .map_or(1, |entry| entry.bytes.max(1));
    let page = app.tank.entries().enumerate().skip(start);
    for ((index, entry), row) in page.zip(area.rows()) {
        let is_selected = Some(index) == selected;
        frame.render_widget(list_row(entry, is_selected, largest, app.colors, now), row);
    }
}

fn list_row(
    entry: &Entry,
    is_selected: bool,
    largest: u64,
    colors: Colors,
    now: SystemTime,
) -> Line<'static> {
    let (mark, name, number, text) = if is_selected {
        let style = colors.selected();
        (">", style, style, style)
    } else {
        (" ", colors.strong(), colors.number(), colors.quiet())
    };
    let share = u128::from(entry.bytes) * 12 / u128::from(largest);
    let bar = "▆".repeat(usize::try_from(share).unwrap_or(BAR));
    Line::from(vec![
        Span::styled(format!("{mark}{:>8}  ", format::size(entry.bytes)), number),
        Span::styled(format!("{bar:<BAR$}  {:<9} ", age(entry, now)), text),
        Span::styled(format!(" {} ", format::name(entry)), name),
    ])
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend};
    use tempfile::{TempDir, tempdir};

    use super::*;

    /// An aquarium of an empty folder, with entries that are not on the disk.
    fn app(entries: &[(&str, u64, u64)]) -> (App, TempDir) {
        let root = tempdir().unwrap();
        let mut app = App::open(root.path()).unwrap();
        app.is_scanning = false;
        for (name, bytes, days) in entries {
            app.tank.add(Entry::example(name, *bytes, *days));
        }
        (app, root)
    }

    fn picture(app: &App, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| draw(frame, app, Entry::now()))
            .unwrap();
        let cells = terminal.backend().buffer().content.chunks(width.into());
        cells
            .map(|row| row.iter().map(ratatui::buffer::Cell::symbol).collect())
            .collect()
    }

    #[test]
    fn explains_the_picture_and_the_keys() {
        let (app, _root) = app(&[("a.txt", 3_000_000, 0), ("b/", 1_000_000, 3)]);

        let rows = picture(&app, 100, 30);

        assert!(rows[0].ends_with("4.0 MB  2 items "), "{}", rows[0]);
        assert!(rows[28].contains("deeper = older"), "{}", rows[28]);
        assert!(rows[29].contains("Enter open"), "{}", rows[29]);
        assert_eq!(water(Rect::new(0, 0, 100, 30)), Rect::new(0, 1, 100, 27));
    }

    #[test]
    fn tells_what_the_scan_left_out_and_that_it_still_runs() {
        let (mut app, _root) = app(&[]);
        app.skipped = 3;
        app.is_scanning = true;

        let rows = picture(&app, 100, 30);

        assert!(rows[0].contains("3 not counted"), "{}", rows[0]);
        assert!(rows[0].contains("scanning..."), "{}", rows[0]);
    }

    #[test]
    fn shows_the_facts_about_the_selected_entry() {
        let (mut app, _root) = app(&[("a.txt", 3_000_000, 90), ("b/", 1_000_000, 3)]);
        app.selected = Some("a.txt".into());

        let facts = &picture(&app, 100, 30)[28];

        let expected = " a.txt   3.0 MB  75% of this folder  3 months  clownfish: a document";
        assert_eq!(facts.trim_end(), expected);
    }

    #[test]
    fn a_message_comes_before_everything_else() {
        let (mut app, _root) = app(&[("a.txt", 3_000_000, 90)]);
        app.selected = Some("a.txt".into());
        app.message = Some("Cannot open b".into());

        assert_eq!(picture(&app, 100, 30)[28].trim_end(), " Cannot open b");
    }

    #[test]
    fn the_list_shows_the_page_of_the_selected_entry() {
        let (mut app, _root) = app(&[("a", 8000, 0), ("b/", 4000, 1), ("c", 0, 800)]);
        app.shows_list = true;

        let rows = picture(&app, 60, 6);
        assert_eq!(rows[1].trim_end(), "   8.0 kB  ▆▆▆▆▆▆▆▆▆▆▆▆  today      a");
        assert_eq!(rows[2].trim_end(), "   4.0 kB  ▆▆▆▆▆▆        1 day      b/");

        app.selected = Some("c".into());
        let rows = picture(&app, 60, 5);
        assert_eq!(rows[1].trim_end(), ">     0 B                2 years    c");
        assert_eq!(rows[2].trim_end(), "");
    }

    #[test]
    fn a_small_window_shows_the_list() {
        let (app, _root) = app(&[("a", 8000, 0)]);

        let rows = picture(&app, 40, 10);
        assert!(rows[0].ends_with(" 1 item "), "{}", rows[0]);
        assert!(rows[1].contains("8.0 kB"), "{}", rows[1]);
        for (width, height) in [(1, 1), (3, 2), (10, 4)] {
            assert_eq!(picture(&app, width, height).len(), usize::from(height));
        }
    }
}
