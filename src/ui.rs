//! The text around the aquarium, and the same entries as a list.

use std::{env, path::Path, time::SystemTime};

use jiff::civil::Date;
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Block,
};

use crate::{
    app::{App, Cleanup, Sonar},
    format, review,
    scan::{Entry, LARGE_BYTES},
    tank::{self, Swimmer},
    theme::Colors,
};

/// The keys, the most important first, because a narrow window has no room for
/// the last ones.
const KEYS: [(&str, &str); 10] = [
    ("Tab", "next"),
    ("Enter", "open"),
    ("Backspace", "up"),
    ("Space", "pick"),
    TRASH,
    FIND,
    ("L", "list"),
    ("Q", "quit"),
    DAY,
    ("Esc", "clear"),
];
/// Shown only when something is in the basket.
const TRASH: (&str, &str) = ("T", "trash");
const FIND: (&str, &str) = ("/", "find");
/// To an earlier day and back. `[` and `]` do the same, but many keyboards need
/// two keys for them.
const DAY: (&str, &str) = ("← →", "day");
/// The keys on an earlier day, where nothing can move to the Trash.
const PAST_KEYS: [(&str, &str); 8] = [
    ("Tab", "next"),
    ("Enter", "open"),
    ("Backspace", "up"),
    FIND,
    DAY,
    ("L", "list"),
    ("Q", "quit"),
    ("Esc", "today"),
];
/// The keys while the sonar is on.
const SONAR_KEYS: [(&str, &str); 9] = [
    ("Tab", "next"),
    ("Enter", "open"),
    ("Backspace", "up"),
    NET,
    TRASH,
    ("/", "change"),
    ("Esc", "end"),
    ("L", "list"),
    ("Q", "quit"),
];
/// Not on an earlier day.
const NET: (&str, &str) = ("N", "pick all");
/// What the user can write, while the sonar waits for it.
const WORDS: [(&str, &str); 7] = [
    ("Enter", "done"),
    ("Esc", "end"),
    (">500mb", "larger"),
    (">1y", "older"),
    ("<7d", "newer"),
    (".mp4", "name"),
    ("=", "copies"),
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
/// The columns in a row of the list before the name.
pub(crate) const BEFORE_NAME: usize = 1 + 8 + 2 + BAR + 2 + 9 + 1 + 1;

/// The header, the water, the facts and the keys.
pub(crate) fn areas(area: Rect) -> [Rect; 4] {
    let line = Constraint::Length(1);
    Layout::vertical([line, Constraint::Fill(1), line, line]).areas(area)
}

/// The part of the window that shows the water.
pub(crate) fn water(area: Rect) -> Rect {
    areas(area)[1]
}

pub(crate) fn draw(frame: &mut Frame<'_>, app: &App, now: SystemTime) {
    let colors = app.colors;
    frame.render_widget(Block::new().style(colors.quiet()), frame.area());
    match &app.cleanup {
        None => draw_folder(frame, app, now),
        Some(Cleanup::Question(selected)) => review::ask(frame, app, *selected, now),
        Some(Cleanup::Answer(report)) => review::tell(frame, app, report),
    }
}

fn draw_folder(frame: &mut Frame<'_>, app: &App, now: SystemTime) {
    let [header, main, info, help] = areas(frame.area());
    let colors = app.colors;
    draw_header(frame, header, app);
    let is_list = app.shows_list || !tank::fits(main);
    if is_list {
        draw_list(frame, main, app, now);
    } else {
        let buffer = frame.buffer_mut();
        app.tank.draw(main, buffer, app.position(), colors, now);
    }
    let line = match (&app.message, app.position(), &app.sonar) {
        (Some(message), ..) => Line::styled(format!(" {message} "), colors.selected()),
        (None, Some(index), _) => details(&app.tank.swimmers()[index], app, now),
        (None, None, Some(sonar)) => sonar_line(sonar, app),
        (None, None, None) => legend(app, is_list, info.width),
    };
    frame.render_widget(line, info);
    let keys = match &app.sonar {
        Some(sonar) if sonar.is_typing => {
            let column = u16::try_from(format::columns(&sonar.text)).unwrap_or_default();
            frame.set_cursor_position((info.x + 3 + column, info.y));
            WORDS.to_vec()
        }
        Some(_) => SONAR_KEYS.to_vec(),
        None if app.past.is_some() => PAST_KEYS.to_vec(),
        None => KEYS.to_vec(),
    };
    let (is_today, has_basket) = (app.past.is_none(), !app.basket.items().is_empty());
    let keys = keys.into_iter().filter(|key| match *key {
        TRASH => is_today && has_basket,
        NET => is_today,
        _ => true,
    });
    frame.render_widget(key_line(keys.collect(), colors, help.width), help);
}

/// What the user looks for, and what the sonar found.
fn sonar_line(sonar: &Sonar, app: &App) -> Line<'static> {
    let colors = app.colors;
    let style = if sonar.is_typing {
        colors.selected()
    } else {
        colors.strong()
    };
    let mut spans = vec![Span::styled(format!(" / {} ", sonar.text), style)];
    match app.tank.found() {
        _ if !sonar.is_clear => {
            spans.push(Span::raw(
                "  a size is like 500mb, an age like 30d, 6mo or 1y",
            ));
        }
        None => spans.push(Span::raw("  a part of a name, a size or an age")),
        _ if sonar.needs_copies && app.past.is_some() => {
            spans.push(Span::raw("  only the files of today can be compared"));
        }
        Some(found) if found.count == 0 && found.inside == 0 => {
            let least = format::size(LARGE_BYTES);
            let is_done = app.copies.as_ref().is_some_and(|it| it.percent.is_none());
            spans.push(Span::raw(match sonar.needs_copies {
                true if is_done => format!("  no copies of {least} or more"),
                true => "  nothing yet".into(),
                false => format!("  nothing here, and nothing of {least} or more inside folders"),
            }));
        }
        Some(found) => {
            spans.push(Span::raw(format!("  {}", format::items(found.count))));
            let size = format!("  {}", format::size(found.bytes));
            spans.push(Span::styled(size, colors.number()));
            if found.inside > 0 {
                let text = format!("  and {} inside folders", found.inside);
                spans.push(Span::raw(text));
            }
        }
    }
    Line::from(spans)
}

/// The folder on the left, and what the scan found on the right.
fn draw_header(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let colors = app.colors;
    let count = app.tank.entries().len();
    let mut facts = match total(app) {
        Some(bytes) => vec![
            Span::styled(format::size(bytes), colors.number()),
            Span::raw(format!("  {} ", format::items(count))),
        ],
        None => vec![Span::raw("not in this record ")],
    };
    let basket = app.basket.items().len();
    if let Some(past) = &app.past {
        let title = format!(" {} ", past.title());
        facts.insert(0, Span::styled(title, colors.selected()));
        facts.insert(1, Span::raw("  "));
    } else if basket > 0 {
        let size = format::size(app.basket.bytes());
        let text = format!(" basket: {basket}, {size} ");
        facts.insert(0, Span::styled(text, colors.selected()));
        facts.insert(1, Span::raw("  "));
    }
    if !app.skipped.is_empty() {
        let count = app.skipped.len();
        facts.push(Span::raw(format!(" {count} not counted ")));
    }
    if let Some(percent) = app.copies.as_ref().and_then(|it| it.percent) {
        let text = format!(" comparing {percent}% ");
        facts.push(Span::styled(text, colors.selected()));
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

/// The size of the folder. A record knows it also when most of what is inside
/// is too small for the record, and does not know every folder.
fn total(app: &App) -> Option<u64> {
    match &app.past {
        Some(past) => past.size(&app.folder),
        None => Some(app.tank.bytes()),
    }
}

/// How to read the picture or the list. What grew comes first, because a narrow
/// window has no room for the last ones.
fn legend(app: &App, is_list: bool, width: u16) -> Line<'static> {
    let since = since(app).map(|day| format!("grew since {day}"));
    let sign = if is_list { "+" } else { "fat" };
    let growth = since.iter().map(|since| (sign, since.as_str()));
    let least = format!("under {}", format::size(LARGE_BYTES));
    let missing = app.past.iter().map(|_| ("missing", least.as_str()));
    let used = format!("{}% full", app.tank.used);
    let murky = (app.tank.murk() > 0.0).then_some(("murky", used.as_str()));
    let picture = murky.into_iter().chain(LEGEND).filter(|_| !is_list);
    let words = growth.chain(missing).chain(picture).collect();
    pairs(
        words,
        " = ",
        [app.colors.quiet(), app.colors.strong()],
        width,
    )
}

/// The keys and what they do.
pub(crate) fn key_line(keys: Vec<(&str, &str)>, colors: Colors, width: u16) -> Line<'static> {
    pairs(keys, " ", [colors.strong(), colors.quiet()], width)
}

/// Since when something here grew, or nothing if nothing did.
fn since(app: &App) -> Option<Date> {
    if !app.tank.has_growth() {
        return None;
    }
    match &app.past {
        Some(past) => past.since(),
        None => app.baseline.as_ref().map(|it| it.day),
    }
}

/// Pairs of words in two styles, as many as fit on one line.
fn pairs(
    mut words: Vec<(&str, &str)>,
    between: &'static str,
    [first, second]: [Style; 2],
    width: u16,
) -> Line<'static> {
    loop {
        let spans = words.iter().flat_map(|(one, other)| {
            [
                Span::styled(format!(" {one}"), first),
                Span::raw(between),
                Span::styled(format!("{other} "), second),
            ]
        });
        let line: Line<'_> = spans.collect();
        // The space at the end needs no room.
        if line.width() <= usize::from(width) + 1 {
            return line;
        }
        words.pop();
    }
}

/// What is known about the selected entry.
fn details(swimmer: &Swimmer, app: &App, now: SystemTime) -> Line<'static> {
    let (entry, colors) = (&swimmer.entry, app.colors);
    let percent = entry.bytes.saturating_mul(100) / total(app).unwrap_or_default().max(1);
    let name = format::shorten(&format::name(entry), 40);
    let growth = match since(app) {
        Some(day) if swimmer.grown > 0 => {
            format!("  {} since {day}", format::change(0, swimmer.grown))
        }
        _ => String::new(),
    };
    let inside = tank::inside(swimmer).map(|it| format!("  {it}"));
    let path = app.folder.join(&entry.name);
    let hint = match app.past {
        Some(_) => None,
        None => same(app, &path).or_else(|| app.basket.hint(&path, entry)),
    };
    let meaning = hint.unwrap_or_else(|| tank::species(entry, now).meaning().into());
    Line::from(vec![
        Span::styled(format!(" {name} "), colors.selected()),
        Span::styled(format!("  {}", format::size(entry.bytes)), colors.number()),
        Span::styled(growth, colors.growth()),
        Span::raw(inside.unwrap_or_default()),
        Span::raw(format!("  {percent}% of this folder")),
        Span::styled(format!("  {}", age(entry, now)), colors.strong()),
        Span::raw(format!("  {meaning}")),
    ])
}

/// Where the copies of a file are, if it has any.
fn same(app: &App, path: &Path) -> Option<String> {
    let others = app.copies.as_ref()?.groups.others(path);
    let first = format::folder(others.first()?, env::home_dir().as_deref());
    let more = match others.len() - 1 {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    Some(format!("same as {}{more}", format::shorten(&first, 40)))
}

fn age(entry: &Entry, now: SystemTime) -> String {
    format::age(entry.modified, now)
}

/// The same entries as text.
fn draw_list(frame: &mut Frame<'_>, area: Rect, app: &App, now: SystemTime) {
    let position = app.position();
    let selected = app.tank.rows().position(|row| Some(row) == position);
    let rows = app.tank.rows().map(|row| {
        let swimmer = &app.tank.swimmers()[row];
        let mut notes = Vec::new();
        if swimmer.grown > 0 {
            let change = format!(" {}", format::change(0, swimmer.grown));
            notes.push(Span::styled(change, app.colors.growth()));
        }
        if let Some(inside) = tank::inside(swimmer) {
            notes.push(Span::raw(format!("  {inside}")));
        }
        if swimmer.is_hooked {
            notes.push(Span::raw("  in the basket"));
        }
        (&swimmer.entry, format::name(&swimmer.entry), notes)
    });
    draw_rows(frame, area, rows, selected, app.colors, now);
}

/// Entries with their names and notes, largest first. Shows the page of the
/// selected one.
pub(crate) fn draw_rows<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    rows: impl Iterator<Item = (&'a Entry, String, Vec<Span<'static>>)>,
    selected: Option<usize>,
    colors: Colors,
    now: SystemTime,
) {
    let height = usize::from(area.height).max(1);
    let start = selected.unwrap_or_default() / height * height;
    let mut rows = rows.enumerate().peekable();
    let largest = rows.peek().map_or(1, |(_, (entry, ..))| entry.bytes.max(1));
    for ((index, (entry, name, notes)), row) in rows.skip(start).zip(area.rows()) {
        let is_selected = Some(index) == selected;
        let mut line = list_row(entry, &name, is_selected, largest, colors, now);
        line.extend(notes);
        frame.render_widget(line, row);
    }
}

fn list_row(
    entry: &Entry,
    name: &str,
    is_selected: bool,
    largest: u64,
    colors: Colors,
    now: SystemTime,
) -> Line<'static> {
    let (mark, strong, number, text) = if is_selected {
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
        Span::styled(format!(" {name} "), strong),
    ])
}

#[cfg(test)]
pub(crate) mod tests {
    use ratatui::{Terminal, backend::TestBackend};
    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::{
        copies::Copies,
        growth::Baseline,
        history::Record,
        past, report,
        scan::{Large, SkipReason, Skipped},
        search::Search,
    };

    /// An aquarium of an empty folder, with entries that are not on the disk.
    pub(crate) fn app(entries: &[(&str, u64, u64)]) -> (App, TempDir) {
        let root = tempdir().unwrap();
        let mut app = App::open(root.path(), None).unwrap();
        app.is_scanning = false;
        for (name, bytes, days) in entries {
            app.tank.add([(Entry::example(name, *bytes, *days), 0)]);
        }
        (app, root)
    }

    pub(crate) fn picture(app: &App, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| draw(frame, app, Entry::now()))
            .unwrap();
        let cells = terminal.backend().buffer().content.chunks(width.into());
        cells
            .map(|row| row.iter().map(ratatui::buffer::Cell::symbol).collect())
            .collect()
    }

    /// An app that knows what grew since a day.
    fn since_a_day(entries: &[(&str, u64, u64)]) -> (App, TempDir) {
        let (mut app, root) = app(entries);
        let day = jiff::civil::date(2026, 12, 24);
        let baseline = Baseline::new(root.path(), day, Record::default()).unwrap();
        app.baseline = Some(baseline.into());
        (app, root)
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
        app.skipped = ["a", "b", "c"]
            .map(|path| Skipped {
                path: path.into(),
                reason: SkipReason::OtherDisk,
            })
            .into();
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
    fn shows_what_is_in_the_basket() {
        let (mut app, _root) = app(&[("a.txt", 3_000_000, 90), ("target/", 2_000_000, 3)]);
        let rows = picture(&app, 80, 30);
        let keys =
            " Tab next  Enter open  Backspace up  Space pick  / find  L list  Q quit  ← → day";
        assert_eq!(rows[29], keys);

        let entry = Entry::example("target/", 2_000_000, 3);
        app.basket.toggle(&app.folder, &entry).unwrap();
        app.tank.hook(|entry| entry.is_dir);
        std::fs::write(app.folder.join("Cargo.toml"), "").unwrap();
        app.selected = Some("target".into());

        let rows = picture(&app, 80, 30);
        let facts = " basket: 1, 2.0 MB   5.0 MB  2 items ";
        assert!(rows[0].ends_with(facts), "{}", rows[0]);
        assert!(rows[28].contains("  can be built again"), "{}", rows[28]);
        let keys =
            " Tab next  Enter open  Backspace up  Space pick  T trash  / find  L list  Q quit";
        assert_eq!(rows[29].trim_end(), keys);
        app.shows_list = true;
        let rows = picture(&app, 80, 30);
        assert!(rows[2].contains(" target/   in the basket"), "{}", rows[2]);
    }

    #[test]
    fn tells_why_the_water_is_murky() {
        let (mut app, _root) = since_a_day(&[]);
        app.tank
            .add([(Entry::example("b.zip", 90_000_000, 0), 60_000_000)]);

        app.tank.used = 75;
        assert!(!picture(&app, 80, 24)[22].contains("murky"));
        app.tank.used = 93;
        let expected =
            " fat = grew since 2026-12-24  murky = 93% full  deeper = older  longer = larger";
        assert_eq!(picture(&app, 80, 24)[22].trim_end(), expected);
        app.shows_list = true;
        assert!(!picture(&app, 80, 24)[22].contains("murky"), "no water");
    }

    #[test]
    fn tells_what_grew_and_since_when() {
        let (mut app, _root) = since_a_day(&[("a.txt", 3_000_000, 90)]);
        let rows = picture(&app, 100, 30);
        assert!(rows[28].starts_with(" deeper = older"), "{}", rows[28]);

        app.tank
            .add([(Entry::example("b.zip", 90_000_000, 0), 60_000_000)]);

        let rows = picture(&app, 100, 30);
        let expected = " fat = grew since 2026-12-24  deeper = older";
        assert!(rows[28].starts_with(expected), "{}", rows[28]);
        app.selected = Some("b.zip".into());
        let rows = picture(&app, 100, 30);
        let expected = " b.zip   90.0 MB  +60.0 MB since 2026-12-24  96% of";
        assert!(rows[28].starts_with(expected), "{}", rows[28]);
        app.selected = None;
        let rows = picture(&app, 65, 30);
        assert!(
            rows[28].trim_end().ends_with("longer = larger"),
            "{}",
            rows[28]
        );

        app.shows_list = true;
        let rows = picture(&app, 100, 30);
        assert_eq!(rows[28].trim_end(), " + = grew since 2026-12-24");
        assert!(
            rows[1].trim_end().ends_with(" b.zip  +60.0 MB"),
            "{}",
            rows[1]
        );
        assert!(rows[2].trim_end().ends_with(" a.txt"), "{}", rows[2]);
    }

    #[test]
    fn shows_an_earlier_day() {
        let new = "900000000\t\n600000000\twork/\t0\n";
        let (records, home, _root) = past::tests::records(&[(2, new), (5, "90000000\t\n")]);
        let past = records.before(report::today()).unwrap().unwrap();
        let (day, since) = (past.day, past.since().unwrap());
        let (mut app, _other) = app(&[]);
        app.tank.add(past.entries(&home));
        (app.folder, app.past) = (home, Some(past));

        let rows = picture(&app, 100, 30);
        let facts = format!(" {day}, 2 days ago   900.0 MB  1 item ");
        assert!(rows[0].ends_with(&facts), "{}", rows[0]);
        let words = format!(" fat = grew since {since}  missing = under 10.0 MB  deeper");
        assert!(rows[28].starts_with(&words), "{}", rows[28]);
        let keys =
            " Tab next  Enter open  Backspace up  / find  ← → day  L list  Q quit  Esc today";
        assert_eq!(picture(&app, 80, 30)[29].trim_end(), keys);

        app.selected = Some("work".into());
        let facts = &picture(&app, 100, 30)[28];
        assert!(facts.contains("  66% of this folder"), "{facts}");
        app.folder.push("gone");
        let rows = picture(&app, 100, 30);
        assert!(rows[0].ends_with("  not in this record "), "{}", rows[0]);
    }

    #[test]
    fn shows_what_the_sonar_found() {
        let (mut app, _root) = app(&[("a.mp4", 3_000_000, 90), ("b.txt", 2_000_000, 3)]);
        let mut films = Entry::example("films/", 90_000_000, 3);
        films.large = ["/films/", "/films/c.mp4"]
            .map(|path| Large::example(path, 90_000_000))
            .into();
        app.tank.add([(films, 0)]);
        let mut look = |text: &str, is_typing| {
            let search = Search::parse(text, Entry::now());
            app.sonar = Some(Sonar {
                text: text.into(),
                is_typing,
                is_clear: search.is_some(),
                needs_copies: text == "=",
            });
            app.tank.search(search.filter(|it| !it.is_empty()));
            let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
            terminal
                .draw(|frame| draw(frame, &app, Entry::now()))
                .unwrap();
            let (line, keys) = (
                picture(&app, 100, 30)[28].clone(),
                picture(&app, 100, 30)[29].clone(),
            );
            let cursor = terminal.get_cursor_position().unwrap();
            (line.trim_end().to_owned(), keys, (cursor.x, cursor.y))
        };

        let (line, keys, cursor) = look("", true);
        assert_eq!(line, " /    a part of a name, a size or an age");
        assert!(keys.starts_with(" Enter done  Esc end  >500mb larger"));
        assert_eq!(cursor, (3, 28));
        let (line, _, cursor) = look(".mp4", true);
        assert_eq!(line, " / .mp4   1 item  3.0 MB  and 1 inside folders");
        assert_eq!(cursor, (7, 28));
        assert_eq!(look("b", false).0, " / b   1 item  2.0 MB");
        let (line, keys, _) = look("zz", false);
        assert_eq!(
            line,
            " / zz   nothing here, and nothing of 10.0 MB or more inside folders"
        );
        assert!(keys.contains("  N pick all  / change  Esc end"), "{keys}");
        assert_eq!(
            look(">5", true).0,
            " / >5   a size is like 500mb, an age like 30d, 6mo or 1y"
        );

        assert_eq!(look("=", true).0, " / =   nothing yet");

        look(".mp4", false);
        app.shows_list = true;
        app.selected = Some("a.mp4".into());
        let rows = picture(&app, 100, 30);
        assert!(
            rows[1].trim_end().ends_with(" films/   1 found inside"),
            "{}",
            rows[1]
        );
        assert!(rows[2].starts_with(">  3.0 MB"), "{}", rows[2]);
        assert_eq!(rows[3].trim(), "", "b.txt does not fit");
        app.selected = Some("films".into());
        let facts = &picture(&app, 100, 30)[28];
        assert!(
            facts.starts_with(" films/   90.0 MB  1 found inside  94%"),
            "{facts}"
        );
    }

    #[test]
    fn tells_where_the_copies_are() {
        let (mut app, root) = app(&[("a", 3_000_000, 0)]);
        let folder = app.folder.clone();
        let files = ["a", "b", "c"].map(|name| folder.join(name));
        for file in &files {
            std::fs::write(file, vec![7; 9000]).unwrap();
        }
        app.sonar = Some(Sonar {
            text: "=".into(),
            is_clear: true,
            needs_copies: true,
            ..Sonar::default()
        });
        app.tank.search(Search::parse("=", Entry::now()));
        app.copies = Copies::start(&folder, files.into()).ok();
        let rows = picture(&app, 100, 30);
        assert!(rows[0].contains(" comparing 0% "), "{}", rows[0]);
        while app.copies.as_ref().unwrap().percent.is_some() {
            app.copies.as_mut().unwrap().receive();
        }

        let rows = picture(&app, 100, 30);
        assert_eq!(rows[28].trim_end(), " / =   no copies of 10.0 MB or more");
        app.selected = Some("a".into());
        let width = 300;
        let facts = &picture(&app, width, 30)[28];
        assert!(facts.contains("  same as "), "{facts}");
        assert!(facts.trim_end().ends_with("/b and 1 more"), "{facts}");
        app.copies.as_mut().unwrap().forget(&folder.join("c"));
        let facts = &picture(&app, width, 30)[28];
        assert!(facts.trim_end().ends_with("/b"), "{facts}");

        let (records, home, _other) = past::tests::records(&[(2, "90000000\t\n")]);
        app.past = records.before(report::today()).unwrap();
        (app.folder, app.selected) = (home, None);
        let line = &picture(&app, 100, 30)[28];
        let expected = " / =   only the files of today can be compared";
        assert_eq!(line.trim_end(), expected);
        drop(root);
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
