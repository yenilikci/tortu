//! The screens of the clean-up: the question before it, and what happened.

use std::time::SystemTime;

use ratatui::{
    Frame,
    text::{Line, Span},
};

use crate::{
    app::{App, Report},
    basket, format, ui,
};

/// Shows everything in the basket, and asks whether to move it to the Trash.
pub(crate) fn ask(frame: &mut Frame<'_>, app: &App, selected: usize, now: SystemTime) {
    let [header, main, info, help] = ui::areas(frame.area());
    let (colors, items) = (app.colors, app.basket.items());
    let title = format!(" Move {} to the Trash? ", format::items(items.len()));
    let size = format!("  {}", format::size(app.basket.bytes()));
    let title = Line::from(vec![
        Span::styled(title, colors.selected()),
        Span::styled(size, colors.number()),
    ]);
    frame.render_widget(title, header);

    // The end of a path has the name, so a long one loses its middle.
    let room = usize::from(main.width).saturating_sub(ui::BEFORE_NAME + 1);
    let rows = items.iter().map(|item| {
        let hint = app.basket.hint(&item.path, &item.entry);
        let notes = hint.map(|hint| Span::raw(format!("  {hint}")));
        let name = format::shorten(&app.basket.name(item), room);
        (&item.entry, name, Vec::from_iter(notes))
    });
    ui::draw_rows(frame, main, rows, Some(selected), colors, now);

    let safety = " Nothing is deleted: you can take everything back out of the Trash.";
    frame.render_widget(Line::raw(safety), info);
    let keys = vec![
        ("Y", "move to the Trash"),
        ("Esc", "back"),
        ("Space", "take out"),
        ("Tab", "next"),
        ("Q", "quit"),
    ];
    frame.render_widget(ui::key_line(keys, colors, help.width), help);
}

/// Shows what moved to the Trash and what stayed, also while it still works.
pub(crate) fn tell(frame: &mut Frame<'_>, app: &App, report: &Report) {
    let [header, main, _, help] = ui::areas(frame.area());
    let colors = app.colors;
    let next = app.basket.items().first();
    let title = match next {
        Some(item) => format!(" Moving {} ", app.basket.name(item)),
        None => " Done ".into(),
    };
    frame.render_widget(Span::styled(title, colors.selected()), header);

    let mut lines = Vec::new();
    if !report.moved.is_empty() {
        let count = format::items(report.moved.len());
        lines.push(Line::from(vec![
            Span::styled(format!(" In the Trash: {count}, "), colors.strong()),
            Span::styled(format::size(basket::bytes(&report.moved)), colors.number()),
        ]));
        lines.push(Line::raw(
            " The disk has this space again when you empty the Trash.",
        ));
        lines.push(Line::default());
    }
    if !report.stayed.is_empty() {
        let count = format::items(report.stayed.len());
        let title = format!(" Still in its place: {count}");
        lines.push(Line::styled(title, colors.strong()));
    }
    for (item, refusal) in &report.stayed {
        let name = format::shorten(&app.basket.name(item), usize::from(main.width) / 2);
        let name = Span::styled(format!("   {name}"), colors.number());
        // The text of a system error can have the name of a file in it.
        let why = format::printable(refusal.to_string().as_ref());
        lines.push(Line::from(vec![name, Span::raw(format!("  {why}"))]));
    }
    let height = usize::from(main.height);
    if lines.len() > height {
        let hidden = lines.len() + 1 - height.max(1);
        lines.truncate(height.saturating_sub(1));
        lines.push(Line::raw(format!("   and {hidden} more")));
    }
    for (line, row) in lines.into_iter().zip(main.rows()) {
        frame.render_widget(line, row);
    }

    let back = next.is_none().then_some(("Enter", "back"));
    let keys = back.into_iter().chain([("Q", "quit")]).collect();
    frame.render_widget(ui::key_line(keys, colors, help.width), help);
}

#[cfg(test)]
mod tests {
    use crate::{
        app::Cleanup,
        basket::{Item, Refusal},
        scan::Entry,
        ui::tests::{app, picture},
    };

    use super::*;

    /// An aquarium with these entries in the basket, sizes in MB.
    fn full(entries: &[(&str, u64)]) -> (App, tempfile::TempDir) {
        let (mut app, root) = app(&[]);
        for (name, megabytes) in entries {
            let entry = Entry::example(name, megabytes * 1_000_000, 90);
            app.basket.toggle(&app.folder, &entry).unwrap();
        }
        (app, root)
    }

    fn item(name: &str) -> Item {
        Item {
            path: format!("/{}", name.trim_end_matches('/')).into(),
            entry: Entry::example(name, 1_000_000, 0),
            copies: Vec::new(),
        }
    }

    #[test]
    fn the_question_shows_every_path_and_what_happens() {
        let (mut app, _root) = full(&[("film.mov", 400), ("target/", 200)]);
        std::fs::write(app.folder.join("Cargo.toml"), "").unwrap();
        app.cleanup = Some(Cleanup::Question(1));

        let rows = picture(&app, 160, 10);

        let folder = app.folder.display();
        assert_eq!(rows[0].trim_end(), " Move 2 items to the Trash?   600.0 MB");
        assert!(rows[1].starts_with(" 400.0 MB  "), "{}", rows[1]);
        assert!(rows[1].contains(&format!(" {folder}/film.mov ")));
        assert!(rows[2].starts_with(">200.0 MB  "), "{}", rows[2]);
        let expected = format!(" {folder}/target/   can be built again");
        assert!(rows[2].contains(&expected), "{}", rows[2]);
        assert!(rows[8].contains("Nothing is deleted"), "{}", rows[8]);
        assert!(rows[9].starts_with(" Y move to the Trash  Esc back"));
    }

    #[test]
    fn a_long_path_keeps_its_name() {
        let folder = "long-".repeat(30);
        let (mut app, _root) = full(&[(&format!("{folder}/film.mov"), 400)]);
        app.cleanup = Some(Cleanup::Question(0));

        let rows = picture(&app, 80, 10);

        assert!(rows[1].contains('…'), "{}", rows[1]);
        assert!(rows[1].ends_with("/film.mov "), "{}", rows[1]);
    }

    #[test]
    fn tells_what_it_moves_and_what_it_did() {
        let (mut app, _root) = full(&[("film.mov", 400)]);
        app.cleanup = Some(Cleanup::Answer(Report::default()));
        let rows = picture(&app, 160, 10);
        assert!(rows[0].starts_with(" Moving /"), "{}", rows[0]);
        assert!(rows[0].contains("/film.mov "), "{}", rows[0]);
        assert_eq!(rows[9].trim_end(), " Q quit");

        app.basket.take_out(0);
        app.cleanup = Some(Cleanup::Answer(Report {
            moved: vec![item("a"), item("b/")],
            stayed: vec![(item("c/"), Refusal::Changed)],
        }));
        let rows = picture(&app, 80, 10);
        let text = rows.iter().map(|row| row.trim_end());
        let expected = [
            " Done",
            " In the Trash: 2 items, 2.0 MB",
            " The disk has this space again when you empty the Trash.",
            "",
            " Still in its place: 1 item",
            "   /c/  it changed after the scan, or it is gone",
            "",
            "",
            "",
            " Enter back  Q quit",
        ];
        assert_eq!(text.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn says_how_much_does_not_fit() {
        let (mut app, _root) = app(&[]);
        let stayed = ["a", "b", "c", "d", "e"].map(|name| (item(name), Refusal::Changed));
        app.cleanup = Some(Cleanup::Answer(Report {
            moved: Vec::new(),
            stayed: stayed.into(),
        }));

        let rows = picture(&app, 60, 7);
        assert_eq!(
            rows[3].trim_end(),
            "   /b  it changed after the scan, or it is gone"
        );
        assert_eq!(rows[4].trim_end(), "   and 3 more");
        for height in 1..4 {
            assert_eq!(picture(&app, 5, height).len(), usize::from(height));
        }
    }
}
