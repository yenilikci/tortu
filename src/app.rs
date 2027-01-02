//! The interactive aquarium: keys, moving between folders, and the screen.

use std::{
    cmp::Reverse,
    env,
    ffi::OsString,
    fs,
    io::{self, IsTerminal},
    mem,
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc::TryRecvError,
    time::{Duration, Instant, SystemTime},
};

use ratatui::{
    DefaultTerminal,
    crossterm::{
        event::{self, Event, KeyCode, KeyEvent, KeyModifiers},
        execute, queue,
        terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate},
    },
};

use crate::{
    basket::{Basket, Item, Refusal},
    copies::{Copies, Groups},
    forecast, format,
    growth::Baseline,
    past::{Past, Records},
    report,
    scan::{self, Entry, Scan, Skipped},
    search::Search,
    tank::{self, Swimmer, Tank},
    theme::Colors,
    ui,
};

/// Time between two steps of the animals.
const TICK: Duration = Duration::from_millis(60);
/// How many entries the net can take at once. The user has to look at all of
/// them before they move.
const NET: usize = 200;
/// The longest text to look for.
const TEXT: usize = 48;
/// Shown when the user wants to see the past of another folder.
const ONLY_HOME: &str = "The records are only about your home folder.";

/// Shows `folder` until the user quits.
///
/// # Errors
///
/// Returns an error if the folder cannot be read or there is no terminal.
pub(crate) fn run(folder: &Path) -> io::Result<()> {
    let app = App::open(folder, report::baseline().map(Rc::new))?;
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        let hint = "the aquarium needs a terminal; `tortu scan` works without one";
        return Err(io::Error::other(hint));
    }
    let mut terminal = ratatui::try_init()?;
    let result = app.run(&mut terminal);
    ratatui::restore();
    result
}

pub(crate) struct App {
    pub(crate) folder: PathBuf,
    /// There is nothing to scan in the past.
    scan: Option<Scan>,
    pub(crate) is_scanning: bool,
    pub(crate) tank: Tank,
    pub(crate) colors: Colors,
    /// What the scan left out.
    pub(crate) skipped: Vec<Skipped>,
    /// What to compare the sizes with, if there is a record.
    pub(crate) baseline: Option<Rc<Baseline>>,
    records: Rc<Records>,
    /// The earlier day on the screen, or nothing for today.
    pub(crate) past: Option<Past>,
    /// A name and not a position, because the scan keeps adding entries.
    pub(crate) selected: Option<OsString>,
    pub(crate) shows_list: bool,
    /// The search, while there is one. It goes with the user to other folders.
    pub(crate) sonar: Option<Sonar>,
    /// The files with the same content, while the user looks for them.
    pub(crate) copies: Option<Copies>,
    pub(crate) message: Option<String>,
    pub(crate) basket: Basket,
    /// The clean-up covers the aquarium while there is one.
    pub(crate) cleanup: Option<Cleanup>,
    is_done: bool,
}

/// What the user looks for.
#[derive(Debug, Default)]
pub(crate) struct Sonar {
    pub(crate) text: String,
    /// The keys go into the text.
    pub(crate) is_typing: bool,
    /// Every word is understood. Until then, the last search goes on.
    pub(crate) is_clear: bool,
    /// The user looks for files with the same content.
    pub(crate) needs_copies: bool,
}

/// The clean-up of what is in the basket.
#[derive(Debug)]
pub(crate) enum Cleanup {
    /// Asks before anything moves. Holds the selected item.
    Question(usize),
    /// The user said yes. The basket gets empty, one item after another.
    Answer(Report),
}

/// What happened to the items of the basket.
#[derive(Debug, Default)]
pub(crate) struct Report {
    pub(crate) moved: Vec<Item>,
    pub(crate) stayed: Vec<(Item, Refusal)>,
}

impl App {
    pub(crate) fn open(folder: &Path, baseline: Option<Rc<Baseline>>) -> io::Result<Self> {
        // The full path, so that every folder but the root has a parent.
        let folder = fs::canonicalize(folder)?;
        Ok(Self {
            scan: Some(scan::start(&folder)?),
            baseline,
            records: Rc::new(Records::find()),
            past: None,
            folder,
            is_scanning: true,
            tank: Tank::default(),
            colors: Colors::detect(env::var_os("NO_COLOR"), env::var_os("COLORTERM")),
            skipped: Vec::new(),
            selected: None,
            shows_list: false,
            sonar: None,
            copies: None,
            message: None,
            basket: Basket::find(),
            cleanup: None,
            is_done: false,
        })
    }

    fn run(mut self, terminal: &mut DefaultTerminal) -> io::Result<()> {
        let mut next = Instant::now();
        while !self.is_done {
            self.receive();
            self.compare()?;
            self.measure();
            let now = self.now();
            // The terminal shows the whole picture at once, and not half of it.
            queue!(terminal.backend_mut(), BeginSynchronizedUpdate)?;
            let screen = terminal.draw(|frame| ui::draw(frame, &self, now))?;
            let area = ui::water(screen.area);
            execute!(terminal.backend_mut(), EndSynchronizedUpdate)?;
            // After the screen, so that it shows what moves.
            self.clean();
            let wait = next.saturating_duration_since(Instant::now());
            if event::poll(wait)?
                && let Event::Key(key) = event::read()?
            {
                self.press(key);
            }
            if Instant::now() >= next {
                self.tank.swim(area, self.position(), now);
                next = Instant::now() + TICK;
            }
        }
        Ok(())
    }

    /// The time on the screen, which the ages count from.
    fn now(&self) -> SystemTime {
        let past = self.past.as_ref();
        past.map_or_else(SystemTime::now, Past::now)
    }

    /// Takes what the scan found since the last call. It stops early when there
    /// is a lot, so that the animals and the keys do not have to wait.
    fn receive(&mut self) {
        let Some(scan) = &self.scan else {
            return;
        };
        let end = Instant::now() + TICK / 2;
        let mut entries = Vec::new();
        while self.is_scanning && Instant::now() < end {
            match scan.events.try_recv() {
                Ok(scan::Event::Entry(entry)) => {
                    // What the scan left out inside the entry came before it.
                    let folder = &self.folder;
                    let baseline = self.baseline.as_ref().filter(|it| it.has_disk_of(folder));
                    let grown = baseline.map(|it| it.growth(folder, &entry, &self.skipped));
                    entries.push((entry, grown.unwrap_or_default()));
                }
                Ok(scan::Event::Skipped(item)) => self.skipped.push(item),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.is_scanning = false,
            }
        }
        if !entries.is_empty() {
            self.tank.add(entries);
            self.mark();
        }
    }

    /// Reads how full the disk is before every picture, so that the water gets
    /// clear while the user empties the Trash. No record tells it for the past.
    fn measure(&mut self) {
        let used = match self.past {
            Some(_) => None,
            None => forecast::percent_used(&self.folder),
        };
        self.tank.used = used.unwrap_or_default();
    }

    /// Compares the files of the folder if the user looks for copies, and takes
    /// what was found since the last call. It stops when the search ends.
    fn compare(&mut self) -> io::Result<()> {
        if !self.sonar.as_ref().is_some_and(|it| it.needs_copies) {
            self.copies = None;
            return Ok(());
        }
        let folder = &self.folder;
        let copies = self.copies.as_ref();
        let is_known = copies.is_some_and(|it| folder.starts_with(&it.folder));
        if !is_known && !self.is_scanning && self.past.is_none() {
            let large = self.tank.entries().flat_map(|entry| &entry.large);
            let files = large
                .filter(|it| !it.is_dir && !self.basket.is_in_trash(&it.path))
                .map(|it| it.path.clone());
            self.copies = Some(Copies::start(folder, files.collect())?);
        }
        if self.copies.as_mut().is_some_and(Copies::receive) {
            self.listen();
        }
        Ok(())
    }

    /// Shows which animals are in the basket.
    fn mark(&mut self) {
        let is_inside = self.basket.holds(&self.folder);
        let names = self.basket.names_in(&self.folder);
        self.tank
            .hook(|entry| is_inside || names.contains(entry.name.as_os_str()));
    }

    fn press(&mut self, key: KeyEvent) {
        self.message = None;
        let has_control = key.modifiers.contains(KeyModifiers::CONTROL);
        match (key.code, &self.cleanup) {
            (KeyCode::Char('c'), _) if has_control => self.is_done = true,
            (code, _) if self.sonar.as_ref().is_some_and(|it| it.is_typing) => {
                self.type_in(code, has_control);
            }
            (KeyCode::Char('q' | 'Q'), _) => self.is_done = true,
            (code, None) => self.press_in_tank(code),
            (code, Some(Cleanup::Question(index))) => self.answer(code, *index),
            // Until the basket is empty, there is nothing to go back to.
            (KeyCode::Enter | KeyCode::Esc, Some(Cleanup::Answer(_)))
                if self.basket.items().is_empty() =>
            {
                self.cleanup = None;
            }
            _ => {}
        }
    }

    fn press_in_tank(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char('l' | 'L') => self.shows_list = !self.shows_list,
            KeyCode::Char('/') => {
                self.selected = None;
                self.sonar.get_or_insert_default().is_typing = true;
                self.listen();
            }
            KeyCode::Esc if self.selected.is_some() => self.selected = None,
            KeyCode::Esc if self.sonar.is_some() => {
                self.sonar = None;
                self.listen();
            }
            KeyCode::Esc if self.past.is_some() => self.refresh(None),
            KeyCode::Char('[') | KeyCode::Left => self.travel(true),
            KeyCode::Char(']') | KeyCode::Right => self.travel(false),
            KeyCode::Tab | KeyCode::Down => self.select(true),
            KeyCode::BackTab | KeyCode::Up => self.select(false),
            KeyCode::Enter => self.enter(),
            KeyCode::Backspace => self.leave(),
            KeyCode::Char(' ' | 'n' | 'N' | 't' | 'T') if self.past.is_some() => {
                self.message = Some("The basket is only for today. Esc goes there.".into());
            }
            KeyCode::Char(' ') => self.pick(),
            KeyCode::Char('n' | 'N') => self.cast_net(),
            KeyCode::Char('t' | 'T') => {
                if self.basket.items().is_empty() {
                    let hint = "The basket is empty. Tab selects, and Space puts it in.";
                    self.message = Some(hint.into());
                } else {
                    self.cleanup = Some(Cleanup::Question(0));
                }
            }
            _ => {}
        }
    }

    /// Handles a key while the user writes what to look for.
    fn type_in(&mut self, code: KeyCode, has_control: bool) {
        let sonar = self.sonar.get_or_insert_default();
        match code {
            KeyCode::Char(letter) if !has_control && sonar.text.len() < TEXT => {
                sonar.text.push(letter);
            }
            KeyCode::Backspace if !sonar.text.is_empty() => {
                sonar.text.pop();
            }
            KeyCode::Esc | KeyCode::Backspace => self.sonar = None,
            KeyCode::Enter | KeyCode::Tab | KeyCode::Down if sonar.is_clear => {
                sonar.is_typing = false;
                if sonar.text.trim().is_empty() {
                    self.sonar = None;
                }
                if code != KeyCode::Enter {
                    self.select(true);
                }
            }
            _ => {}
        }
        self.listen();
    }

    /// Gives the text of the user to the sonar.
    fn listen(&mut self) {
        let now = self.now();
        let text = self.sonar.as_ref().map_or("", |it| &it.text);
        let search = Search::parse(text, now);
        if let Some(sonar) = &mut self.sonar {
            sonar.is_clear = search.is_some();
            if let Some(search) = &search {
                sonar.needs_copies = search.needs_copies();
            }
        }
        if let Some(mut search) = search {
            // Nobody can read the files of an earlier day.
            if let (Some(copies), None) = (&self.copies, &self.past) {
                search.copies = Rc::clone(&copies.groups);
            }
            self.tank.search(Some(search).filter(|it| !it.is_empty()));
        }
    }

    /// Puts what the sonar found in this folder into the basket. What fits only
    /// inside of a folder stays, because the user does not see it here.
    fn cast_net(&mut self) {
        let (mut count, mut bytes, mut stayed) = (0, 0, Vec::new());
        let fits = |it: &&Swimmer| !it.is_hooked && it.echo.is_some_and(|echo| echo.is_match);
        let mut found: Vec<_> = self.tank.swimmers().iter().filter(fits).collect();
        let copies = self.copies.as_ref().map(|it| &it.groups);
        if copies.is_some() {
            // The last copy stays, and a copy often has a longer name, such as
            // `film (1).mp4`.
            found.sort_by_key(|it| Reverse(it.entry.name.len()));
        }
        for Swimmer { entry, .. } in found.into_iter().take(NET) {
            let path = self.folder.join(&entry.name);
            let is_last = |it: &Rc<Groups>| it.others(&path).iter().all(|it| self.basket.holds(it));
            if copies.is_some_and(is_last) {
                continue;
            }
            let result = match copies {
                Some(copies) => {
                    let group = copies.group(&path).map(|(it, stamp)| (it.into(), stamp));
                    let group = group.collect();
                    self.basket.put_copy(path, entry, group)
                }
                None => self.basket.toggle(&self.folder, entry),
            };
            match result {
                Ok(()) => (count, bytes) = (count + 1, bytes + entry.bytes),
                Err(refusal) => stayed.push(refusal),
            }
        }
        self.mark();
        self.message = Some(match stayed.first() {
            Some(refusal) => format!(
                "The net caught {}. {} stayed, the largest because {refusal}",
                format::items(count),
                format::items(stayed.len())
            ),
            None if count == 0 && self.copies.is_some() => {
                let is_comparing = self.copies.as_ref().is_some_and(|it| it.percent.is_some());
                let reason = if is_comparing {
                    "The files are still being compared."
                } else {
                    "The last copy of a file stays."
                };
                format!("The net is empty. {reason}")
            }
            None if count == 0 => {
                "The net is empty. It takes what the sonar finds in this folder: press /".into()
            }
            None => format!(
                "The net caught {}, {}. T shows the basket.",
                format::items(count),
                format::size(bytes)
            ),
        });
    }

    /// Handles a key while the question is on the screen. Only `Y` moves the
    /// items, because Enter is easy to press by accident.
    fn answer(&mut self, code: KeyCode, index: usize) {
        let count = self.basket.items().len();
        let next = match code {
            KeyCode::Tab | KeyCode::Down => step(Some(index), count, true),
            KeyCode::BackTab | KeyCode::Up => step(Some(index), count, false),
            KeyCode::Char(' ') => {
                self.basket.take_out(index);
                self.mark();
                index.min(count.saturating_sub(2))
            }
            KeyCode::Char('y' | 'Y') => {
                self.cleanup = Some(Cleanup::Answer(Report::default()));
                return;
            }
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('n' | 'N') => {
                self.cleanup = None;
                return;
            }
            _ => index,
        };
        let is_empty = self.basket.items().is_empty();
        self.cleanup = (!is_empty).then_some(Cleanup::Question(next));
    }

    /// Moves one item of the basket, if the user said yes.
    fn clean(&mut self) {
        let Some(Cleanup::Answer(report)) = &mut self.cleanup else {
            return;
        };
        let Some((item, result)) = self.basket.move_next() else {
            return;
        };
        match result {
            Ok(()) => {
                if let Some(copies) = &mut self.copies {
                    copies.forget(&item.path);
                }
                report.moved.push(item);
            }
            Err(refusal) => report.stayed.push((item, refusal)),
        }
        if self.basket.items().is_empty() {
            // The sizes are not right any more.
            self.refresh(None);
        }
    }

    /// Scans the folder again, as it is today.
    fn refresh(&mut self, selected: Option<OsString>) {
        // The folder may be in the Trash, or only in the past.
        let mut folders = self.folder.ancestors();
        let folder = folders.find(|it| it.is_dir()).unwrap_or(Path::new("/"));
        let folder = folder.to_path_buf();
        self.go_today(&folder, selected);
    }

    /// Goes to the record before the day on the screen, or to the one after it.
    /// After the newest record comes today, and then a look into the future.
    fn travel(&mut self, is_back: bool) {
        let day = self.past.as_ref().map(|it| it.day);
        let found = match day {
            _ if is_back => self.records.before(day.unwrap_or_else(report::today)),
            Some(day) => self.records.after(day),
            None => Ok(None),
        };
        let message = match found {
            Ok(Some(past)) if past.covers(&self.folder) => {
                self.past = Some(past);
                let folder = self.folder.clone();
                return self.go(&folder, self.selected.clone());
            }
            Ok(None) if day.is_some() && !is_back => return self.refresh(self.selected.clone()),
            Ok(Some(_)) => ONLY_HOME.into(),
            Ok(None) if is_back => {
                "There is no older record. `tortu record` saves one a day.".into()
            }
            Ok(None) => self.records.forecast().unwrap_or_else(|| {
                "This is today. A forecast needs a week of records with steady growth.".into()
            }),
            Err(error) => format!("Cannot read the records: {error}"),
        };
        self.message = Some(message);
    }

    /// Puts the selected entry into the basket, or takes it out.
    fn pick(&mut self) {
        let Some(entry) = self.entry().cloned() else {
            self.message = Some("Tab selects what goes into the basket.".into());
            return;
        };
        if let Err(refusal) = self.basket.toggle(&self.folder, &entry) {
            self.message = Some(format!("It stays: {refusal}"));
        }
        self.mark();
    }

    /// Position of the selected entry. There is none until the scan finds it.
    pub(crate) fn position(&self) -> Option<usize> {
        let name = self.selected.as_ref()?;
        self.tank.entries().position(|entry| entry.name == *name)
    }

    pub(crate) fn entry(&self) -> Option<&Entry> {
        self.tank.entries().nth(self.position()?)
    }

    /// Selects the next smaller entry, or the next larger one, in a circle.
    /// The aquarium offers only what it shows as an animal, and the sonar only
    /// what it found.
    fn select(&mut self, smaller: bool) {
        let limit = if self.shows_list {
            usize::MAX
        } else {
            tank::ANIMALS
        };
        let rows: Vec<_> = self.tank.rows().take(limit).collect();
        let position = self.position();
        let row = rows.iter().position(|row| Some(*row) == position);
        let next = rows.get(step(row, rows.len(), smaller));
        self.selected = next.map(|row| self.tank.swimmers()[*row].entry.name.clone());
    }

    fn enter(&mut self) {
        if let Some(entry) = self.entry()
            && entry.is_dir
        {
            self.go(&self.folder.join(&entry.name), None);
        }
    }

    fn leave(&mut self) {
        // The folder the user comes from stays selected.
        let name = self.folder.file_name().map(OsString::from);
        if let Some(parent) = self.folder.parent().map(Path::to_path_buf) {
            self.go(&parent, name);
        }
    }

    /// Shows another folder on the day that is on the screen.
    fn go(&mut self, folder: &Path, selected: Option<OsString>) {
        let Some(past) = &self.past else {
            return self.go_today(folder, selected);
        };
        if !past.covers(folder) {
            self.message = Some(ONLY_HOME.into());
            return;
        }
        let entries = past.entries(folder);
        self.tank = self.tank_for(folder, true);
        self.tank.add(entries);
        // Without its receiver, the scan stops.
        self.scan = None;
        self.is_scanning = false;
        self.skipped = Vec::new();
        self.folder = folder.into();
        self.selected = selected;
        self.listen();
    }

    /// Scans another folder, or shows a message if it cannot be read.
    fn go_today(&mut self, folder: &Path, selected: Option<OsString>) {
        match Self::open(folder, self.baseline.clone()) {
            Ok(app) => {
                let tank = self.tank_for(&app.folder, false);
                let before = mem::replace(self, app);
                self.tank = tank;
                self.records = before.records;
                self.selected = selected;
                self.shows_list = before.shows_list;
                self.sonar = before.sonar;
                self.copies = before.copies;
                self.basket = before.basket;
                self.cleanup = before.cleanup;
                self.listen();
            }
            Err(error) => {
                let name = format::printable(folder.as_os_str());
                self.message = Some(format!("Cannot open {name}: {error}"));
            }
        }
    }

    /// An empty tank for `folder`. The animals stay in their places when it is
    /// the folder on the screen.
    fn tank_for(&mut self, folder: &Path, is_past: bool) -> Tank {
        let tank = mem::take(&mut self.tank);
        let tank = if folder == self.folder {
            tank
        } else {
            Tank::default()
        };
        tank.on_another_day(is_past)
    }
}

/// The row after `index`, or the one before it, in a circle of `count` rows.
fn step(index: Option<usize>, count: usize, forward: bool) -> usize {
    let next = match index {
        Some(index) if forward => index + 1,
        Some(index) => index.checked_sub(1).unwrap_or(count - 1),
        None if forward => 0,
        None => count.saturating_sub(1),
    };
    if next < count { next } else { 0 }
}

#[cfg(test)]
mod tests {
    use std::{os::unix::fs::PermissionsExt, thread};

    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::{history::Record, past, trash::Trash};

    /// Opens a folder with `large/inside` and `small`, and waits for the scan.
    /// Its Trash is in another temporary folder.
    fn sample() -> (App, TempDir) {
        let root = tempdir().unwrap();
        let folder = root.path().join("folder");
        fs::create_dir_all(folder.join("large")).unwrap();
        fs::write(folder.join("large/inside"), vec![7; 500_000]).unwrap();
        fs::write(folder.join("small"), "7").unwrap();
        let mut app = App::open(&folder, None).unwrap();
        let home = fs::canonicalize(root.path()).unwrap().join("home");
        let trash = Trash::new(&home, None, false);
        app.basket = Basket::new(home, trash);
        wait(&mut app);
        (app, root)
    }

    /// The same with `large` in the basket, and the path of the folder.
    fn full() -> (App, PathBuf, TempDir) {
        let (mut app, root) = sample();
        press(&mut app, &[KeyCode::Tab, KeyCode::Char(' ')]);
        let folder = app.folder.clone();
        (app, folder, root)
    }

    /// Says yes to the question, and lets the clean-up run to its end. Returns
    /// how many items moved and how many stayed.
    fn clean_up(app: &mut App) -> Option<(usize, usize)> {
        press(app, &[KeyCode::Char('t'), KeyCode::Char('y')]);
        while !app.basket.items().is_empty() {
            app.clean();
        }
        wait(app);
        result(app)
    }

    fn result(app: &App) -> Option<(usize, usize)> {
        match &app.cleanup {
            Some(Cleanup::Answer(report)) => Some((report.moved.len(), report.stayed.len())),
            _ => None,
        }
    }

    fn wait(app: &mut App) {
        while app.is_scanning {
            app.receive();
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn press(app: &mut App, keys: &[KeyCode]) {
        for key in keys {
            app.press(KeyEvent::from(*key));
        }
    }

    fn selected(app: &App) -> Option<&str> {
        app.entry().and_then(|entry| entry.name.to_str())
    }

    /// The aquarium of a home folder with `now/`, and with these records.
    fn with_records(days: &[(i64, &str)]) -> (App, PathBuf, TempDir) {
        let (records, home, root) = past::tests::records(days);
        fs::create_dir(home.join("now")).unwrap();
        let mut app = App::open(&home, None).unwrap();
        app.records = Rc::new(records);
        wait(&mut app);
        (app, home, root)
    }

    fn names(app: &App) -> Vec<&str> {
        let names = app.tank.entries().map(|it| it.name.to_str().unwrap());
        names.collect()
    }

    fn message(app: &App) -> &str {
        app.message.as_deref().unwrap_or_default()
    }

    #[test]
    fn goes_to_earlier_days_and_back() {
        let (mut app, _, _root) = with_records(&[
            (2, "90000000\t\n50000000\tb\n40000000\ta\n"),
            (5, "70000000\t\n70000000\tb\n"),
        ]);
        let older = KeyCode::Char('[');
        let newer = KeyCode::Char(']');
        assert!(names(&app).contains(&"now"));

        press(&mut app, &[older, KeyCode::Tab]);
        assert_eq!(names(&app), ["b", "a"]);
        assert_eq!(selected(&app), Some("b"));
        assert!(app.tank.is_past && app.now() < SystemTime::now() - Duration::from_secs(99_999));
        app.receive();

        press(&mut app, &[older]);
        assert_eq!(names(&app), ["b"]);
        assert_eq!(selected(&app), Some("b"), "it is the same file");
        press(&mut app, &[older]);
        assert!(message(&app).starts_with("There is no older record."));

        press(&mut app, &[KeyCode::Right]);
        assert_eq!(names(&app), ["b", "a"]);
        press(&mut app, &[newer]);
        wait(&mut app);
        assert!(names(&app).contains(&"now") && app.past.is_none() && !app.tank.is_past);
        press(&mut app, &[newer]);
        assert!(message(&app).starts_with("This is today."));
    }

    #[test]
    fn opens_folders_that_are_only_in_the_past() {
        let (mut app, home, _root) =
            with_records(&[(2, "90000000\t\n50000000\tgone/\n40000000\tgone/film.mov\n")]);

        press(&mut app, &[KeyCode::Left, KeyCode::Tab, KeyCode::Enter]);
        assert_eq!(app.folder, home.join("gone"));
        assert_eq!(names(&app), ["film.mov"]);
        for key in [' ', 't'] {
            press(&mut app, &[KeyCode::Tab, KeyCode::Char(key)]);
            assert!(message(&app).starts_with("The basket is only for today."));
            assert!(app.basket.items().is_empty() && app.cleanup.is_none());
        }
        press(&mut app, &[KeyCode::Backspace]);
        assert_eq!(selected(&app), Some("gone"));
        press(&mut app, &[KeyCode::Backspace]);
        assert_eq!((message(&app), &app.folder), (ONLY_HOME, &home));

        // Esc clears first, and then goes to what is left of the folder today.
        press(&mut app, &[KeyCode::Enter, KeyCode::Tab, KeyCode::Esc]);
        assert!(app.past.is_some() && app.selected.is_none());
        press(&mut app, &[KeyCode::Esc]);
        assert!(app.past.is_none());
        assert_eq!(app.folder, home);
    }

    #[test]
    fn has_no_past_outside_the_home_folder() {
        let (mut app, _root) = sample();
        let (other, home, _other_root) = with_records(&[(2, "9\t\n")]);
        app.records = other.records;

        press(&mut app, &[KeyCode::Char('[')]);
        assert_eq!(message(&app), ONLY_HOME);
        assert!(app.past.is_none());

        fs::remove_dir_all(home.join("records")).unwrap();
        fs::write(home.join("records"), "in the way").unwrap();
        press(&mut app, &[KeyCode::Char('[')]);
        assert!(message(&app).starts_with("Cannot read the records: "));
    }

    #[test]
    fn knows_only_today_how_full_the_disk_is() {
        let (mut app, home, _root) = with_records(&[(2, "90000000\t\n50000000\tb\n")]);
        app.tank.used = 101;
        app.measure();
        assert_eq!(Some(app.tank.used), forecast::percent_used(&home));

        press(&mut app, &[KeyCode::Left]);
        app.tank.used = 101;
        app.measure();
        assert_eq!(app.tank.used, 0);
    }

    #[test]
    fn after_today_comes_the_forecast() {
        let days = [(1, "50000\t\n"), (3, "40000\t\n"), (6, "30000\t\n")];
        let (mut app, _, _root) = with_records(&[&days[..], &[(9, "20000\t\n")]].concat());

        press(&mut app, &[KeyCode::Char(']')]);

        let expected = "At the pace of the last 30 days, the disk has room for more than 2 years.";
        assert_eq!(message(&app), expected);
    }

    #[test]
    fn tab_goes_through_the_entries_in_a_circle() {
        let (mut app, _root) = sample();
        assert_eq!(selected(&app), None);

        for expected in ["large", "small", "large"] {
            press(&mut app, &[KeyCode::Tab]);
            assert_eq!(selected(&app), Some(expected));
        }
        for expected in ["small", "large"] {
            press(&mut app, &[KeyCode::BackTab]);
            assert_eq!(selected(&app), Some(expected));
        }
        press(&mut app, &[KeyCode::Esc, KeyCode::Up]);
        assert_eq!(selected(&app), Some("small"));
    }

    #[test]
    fn finds_copies_and_leaves_one_of_each() {
        let (mut app, _root) = sample();
        let folder = app.folder.clone();
        let one = vec![7; 11_000_000];
        for name in ["film.mp4", "film (1).mp4", "large/film.mp4", "small"] {
            fs::write(folder.join(name), &one).unwrap();
        }
        fs::write(
            folder.join("other"),
            [vec![7; 10_999_999], vec![8]].concat(),
        )
        .unwrap();
        app.go(&folder, None);
        write(&mut app, "/=");
        app.compare().unwrap();
        assert!(app.copies.is_none(), "it waits for the scan");
        wait(&mut app);
        app.compare().unwrap();
        app.copies.as_mut().unwrap().percent = Some(0);
        app.tank.search(Search::parse("=", Entry::now()));
        app.cast_net();
        assert!(message(&app).ends_with("The files are still being compared."));
        compare(&mut app);
        app.listen();
        press(&mut app, &[KeyCode::Enter]);
        let found = app.tank.found().unwrap();
        assert_eq!((found.count, found.inside), (3, 1));

        // Every file but the one with the shortest name.
        fs::remove_file(folder.join("large/film.mp4")).unwrap();
        app.copies = None;
        app.go(&folder, None);
        wait(&mut app);
        compare(&mut app);
        write(&mut app, "n");
        assert!(message(&app).starts_with("The net caught 2 items, "));
        assert!(!app.basket.holds(&folder.join("small")));
        write(&mut app, "n");
        assert!(message(&app).ends_with("The last copy of a file stays."));

        assert_eq!(clean_up(&mut app), Some((2, 0)));
        assert_eq!(app.tank.found().unwrap().count, 0, "there is only one left");
        press(&mut app, &[KeyCode::Enter, KeyCode::Esc]);
        app.compare().unwrap();
        assert!(app.copies.is_none(), "it ends with the search");
    }

    #[test]
    fn never_moves_the_last_copy() {
        let content = vec![7; 11_000_000];
        for change in ["edited", "gone", "in the basket", "edited before the net"] {
            let (mut app, _root) = sample();
            let folder = app.folder.clone();
            let [stays, copy] = ["film.mp4", "film (1).mp4"].map(|name| folder.join(name));
            for path in [&stays, &copy] {
                fs::write(path, &content).unwrap();
            }
            app.go(&folder, None);
            write(&mut app, "/=");
            wait(&mut app);
            compare(&mut app);
            press(&mut app, &[KeyCode::Enter]);
            if change == "edited before the net" {
                fs::write(&copy, vec![8; 11_000_000]).unwrap();
                app.go(&folder, None);
                wait(&mut app);
                app.listen();
                write(&mut app, "n");
                assert!(!app.basket.holds(&copy), "it is not a copy any more");
                assert!(message(&app).contains("it or its last copy changed"));
                continue;
            }
            write(&mut app, "n");
            assert!(app.basket.holds(&copy) && !app.basket.holds(&stays));
            let moved = match change {
                "edited" => {
                    fs::write(&stays, vec![8; 11_000_000]).unwrap();
                    0
                }
                "gone" => {
                    fs::remove_file(&stays).unwrap();
                    0
                }
                _ => {
                    let entry = app.tank.entries().find(|it| it.name == "film.mp4");
                    let entry = entry.unwrap().clone();
                    app.basket.toggle(&folder, &entry).unwrap();
                    1
                }
            };
            assert_eq!(clean_up(&mut app), Some((moved, 1)), "{change}");
            assert!(copy.exists() || stays.exists(), "{change}");
        }
    }

    #[test]
    fn a_copy_in_the_trash_is_not_the_one_that_stays() {
        let (mut app, _root) = sample();
        let folder = app.folder.clone();
        app.basket = Basket::new(folder.clone(), Trash::new(&folder, None, false));
        for name in ["film.mp4", "film (1).mp4"] {
            fs::write(folder.join(name), vec![7; 11_000_000]).unwrap();
        }
        for moved in [Some((1, 0)), None] {
            app.copies = None;
            app.go(&folder, None);
            write(&mut app, "/=");
            wait(&mut app);
            compare(&mut app);
            press(&mut app, &[KeyCode::Enter]);
            write(&mut app, "n");
            assert_eq!(app.basket.items().is_empty(), moved.is_none());
            if moved.is_some() {
                assert_eq!(clean_up(&mut app), moved);
                press(&mut app, &[KeyCode::Enter, KeyCode::Esc]);
            }
        }
        assert!(folder.join("film.mp4").exists());
    }

    #[test]
    fn does_not_compare_files_of_an_earlier_day() {
        let (mut app, home, _root) = with_records(&[(2, "90000000\t\n50000000\tb\n")]);
        press(&mut app, &[KeyCode::Left]);
        write(&mut app, "/=");
        app.compare().unwrap();
        assert!(app.copies.is_none());

        let mut copies = Copies::start(&home, Vec::new()).unwrap();
        copies.receive();
        app.copies = Some(copies);
        app.listen();
        assert_eq!(app.tank.found().unwrap().count, 0);
    }

    /// Lets the comparison run to its end.
    fn compare(app: &mut App) {
        app.compare().unwrap();
        while app.copies.as_ref().is_some_and(|it| it.percent.is_some()) {
            app.compare().unwrap();
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// Presses a key for every letter.
    fn write(app: &mut App, text: &str) {
        let keys: Vec<_> = text.chars().map(KeyCode::Char).collect();
        press(app, &keys);
    }

    /// The text of the sonar, and whether the keys go into it.
    fn sonar(app: &App) -> Option<(&str, bool)> {
        let sonar = app.sonar.as_ref()?;
        Some((&sonar.text, sonar.is_typing))
    }

    #[test]
    fn the_keys_are_letters_while_the_user_writes() {
        let (mut app, _root) = sample();
        press(&mut app, &[KeyCode::Tab]);

        write(&mut app, "/qlt n");
        assert_eq!(sonar(&app), Some(("qlt n", true)));
        assert!(!app.is_done && !app.shows_list && app.selected.is_none());
        app.press(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        press(
            &mut app,
            &[KeyCode::Backspace, KeyCode::Backspace, KeyCode::Left],
        );
        assert_eq!(sonar(&app), Some(("qlt", true)));
        write(&mut app, &"x".repeat(99));
        assert_eq!(app.sonar.as_ref().unwrap().text.len(), TEXT);
        app.press(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(app.is_done);

        for last in [KeyCode::Esc, KeyCode::Backspace, KeyCode::Enter] {
            app.sonar = None;
            press(&mut app, &[KeyCode::Char('/'), last]);
            assert_eq!(sonar(&app), None, "{last:?}");
        }
    }

    #[test]
    fn finds_entries_and_selects_only_them() {
        let (mut app, _root) = sample();
        let rows = |app: &App| app.tank.rows().collect::<Vec<_>>();

        write(&mut app, "/small");
        assert_eq!(rows(&app), [1]);
        press(&mut app, &[KeyCode::Tab]);
        assert_eq!(sonar(&app), Some(("small", false)));
        for _ in 0..2 {
            assert_eq!(selected(&app), Some("small"));
            press(&mut app, &[KeyCode::Tab]);
        }

        write(&mut app, "/ >5");
        press(&mut app, &[KeyCode::Enter]);
        assert_eq!(sonar(&app), Some(("small >5", true)), "it is not clear");
        assert_eq!(rows(&app), [1], "the last search goes on");
        write(&mut app, "kb");
        assert_eq!(rows(&app), [0; 0]);
        press(&mut app, &[KeyCode::Enter, KeyCode::Tab]);
        assert_eq!(selected(&app), None);

        press(&mut app, &[KeyCode::Esc]);
        assert_eq!((sonar(&app), rows(&app)), (None, vec![0, 1]));
    }

    #[test]
    fn the_sonar_goes_with_the_user() {
        let lines = "90000000\t\n50000000\tgone/\n40000000\tgone/film.mov\n";
        let (mut app, _, _root) = with_records(&[(2, lines)]);
        write(&mut app, "/film");
        press(&mut app, &[KeyCode::Enter]);
        let heard = |app: &App| {
            let found = app.tank.found()?;
            Some((found.count, found.inside))
        };
        assert_eq!(heard(&app), Some((0, 0)));

        press(&mut app, &[KeyCode::Left]);
        assert_eq!(heard(&app), Some((0, 1)));
        press(&mut app, &[KeyCode::Tab, KeyCode::Enter]);
        assert_eq!(heard(&app), Some((1, 0)));
        write(&mut app, "n");
        assert!(message(&app).starts_with("The basket is only for today."));

        press(&mut app, &[KeyCode::Right]);
        wait(&mut app);
        assert!(app.past.is_none());
        assert_eq!(heard(&app), Some((0, 0)));
        press(&mut app, &[KeyCode::Left, KeyCode::Esc]);
        assert!(app.past.is_some() && heard(&app).is_none(), "it ends first");
    }

    #[test]
    fn the_net_takes_what_the_sonar_found() {
        let (mut app, _root) = sample();
        write(&mut app, "n");
        assert!(message(&app).starts_with("The net is empty."));

        write(&mut app, "/a");
        press(&mut app, &[KeyCode::Enter]);
        write(&mut app, "n");
        assert!(
            message(&app).starts_with("The net caught 2 items, 5"),
            "{}",
            message(&app)
        );
        assert_eq!(app.basket.items().len(), 2);
        assert!(app.tank.swimmers().iter().all(|it| it.is_hooked));
        write(&mut app, "n");
        assert!(message(&app).starts_with("The net is empty."));
        assert_eq!(app.basket.items().len(), 2, "it takes nothing out");

        app.folder = "/".into();
        app.mark();
        write(&mut app, "n");
        let expected =
            "The net caught 0 items. 2 items stayed, the largest because it is at the top";
        assert!(message(&app).starts_with(expected), "{}", message(&app));
    }

    #[test]
    fn tab_does_nothing_in_an_empty_folder() {
        let root = tempdir().unwrap();
        let mut app = App::open(root.path(), None).unwrap();
        wait(&mut app);

        press(&mut app, &[KeyCode::Tab, KeyCode::BackTab, KeyCode::Enter]);

        assert_eq!(selected(&app), None);
    }

    #[test]
    fn enter_opens_a_folder_and_backspace_comes_back() {
        let (mut app, _root) = sample();
        let folder = app.folder.clone();

        press(
            &mut app,
            &[KeyCode::Char('l'), KeyCode::Down, KeyCode::Enter],
        );
        wait(&mut app);
        assert_eq!(app.folder, folder.join("large"));
        assert!(app.shows_list, "the list stays open");

        press(&mut app, &[KeyCode::Down, KeyCode::Enter]);
        assert_eq!(app.folder, folder.join("large"), "a file does not open");

        press(&mut app, &[KeyCode::Backspace]);
        wait(&mut app);
        assert_eq!(app.folder, folder);
        assert_eq!(selected(&app), Some("large"));
    }

    #[test]
    fn stays_where_it_is_when_a_folder_cannot_be_read() {
        let (mut app, root) = sample();
        let folder = app.folder.clone();
        let large = root.path().join("folder/large");
        fs::set_permissions(&large, fs::Permissions::from_mode(0o000)).unwrap();

        press(&mut app, &[KeyCode::Tab, KeyCode::Enter]);
        fs::set_permissions(&large, fs::Permissions::from_mode(0o700)).unwrap();

        assert_eq!(app.folder, folder);
        let message = app.message.clone().unwrap();
        assert!(message.contains("large: Permission denied"), "{message}");
        press(&mut app, &[KeyCode::Char('x')]);
        assert_eq!(app.message, None);
    }

    #[test]
    fn counts_what_the_scan_left_out() {
        let root = tempdir().unwrap();
        let locked = root.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

        let mut app = App::open(root.path(), None).unwrap();
        wait(&mut app);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();

        assert_eq!(app.skipped.len(), 1);
    }

    #[test]
    fn compares_with_the_record_in_every_folder() {
        let root = tempdir().unwrap();
        fs::create_dir(root.path().join("large")).unwrap();
        fs::write(root.path().join("large/inside"), vec![7; 21_000_000]).unwrap();
        let day = jiff::civil::date(2026, 12, 24);
        let baseline = Baseline::new(root.path(), day, Record::default()).unwrap();
        let mut app = App::open(root.path(), Some(Rc::new(baseline))).unwrap();
        wait(&mut app);
        assert!(app.tank.has_growth());

        press(&mut app, &[KeyCode::Tab, KeyCode::Enter]);
        wait(&mut app);

        let grown: Vec<_> = app.tank.swimmers().iter().map(|it| it.grown).collect();
        assert_eq!(grown.len(), 1);
        assert!(grown[0] >= 21_000_000, "{grown:?}");
    }

    #[test]
    fn moves_nothing_without_a_yes() {
        let (mut app, _root) = sample();
        let folder = app.folder.clone();
        press(&mut app, &[KeyCode::Char('t')]);
        assert!(app.message.clone().unwrap().contains("basket is empty"));
        press(&mut app, &[KeyCode::Char(' ')]);
        assert!(app.message.clone().unwrap().starts_with("Tab selects"));

        let into_basket = [KeyCode::Tab, KeyCode::Char(' ')];
        press(&mut app, &into_basket);
        assert!(app.tank.swimmers()[0].is_hooked && !app.tank.swimmers()[1].is_hooked);
        for key in ['n', 'x', '\n'].map(KeyCode::Char).into_iter().chain([
            KeyCode::Enter,
            KeyCode::Backspace,
            KeyCode::Esc,
        ]) {
            press(&mut app, &[KeyCode::Char('t'), key]);
            app.clean();
            assert_eq!(app.basket.items().len(), 1, "{key:?}");
            press(&mut app, &[KeyCode::Esc]);
            assert!(app.cleanup.is_none());
        }
        assert!(folder.join("large/inside").exists());
    }

    #[test]
    fn moves_the_basket_after_a_yes() {
        let (mut app, folder, root) = full();
        press(
            &mut app,
            &[KeyCode::Tab, KeyCode::Char('T'), KeyCode::Char('Y')],
        );
        assert_eq!(result(&app), Some((0, 0)));
        press(&mut app, &[KeyCode::Enter]);
        assert!(app.cleanup.is_some(), "it is not done yet");
        app.clean();
        wait(&mut app);
        assert_eq!(result(&app), Some((1, 0)));

        assert!(!folder.join("large").exists());
        let trash = root.path().join("home/.local/share/Trash/files");
        assert!(trash.join("large/inside").exists());
        assert_eq!(app.tank.entries().len(), 1);
        app.clean();
        press(&mut app, &[KeyCode::Enter]);
        assert_eq!(result(&app), None);
        assert_eq!(selected(&app), None);
    }

    #[test]
    fn moves_everything_in_the_basket() {
        let (mut app, _root) = sample();
        let space = KeyCode::Char(' ');
        press(&mut app, &[KeyCode::Tab, space, KeyCode::Tab, space]);

        assert_eq!(clean_up(&mut app), Some((2, 0)));

        assert_eq!(app.tank.entries().len(), 0);
        assert_eq!(fs::read_dir(&app.folder).unwrap().count(), 0);
    }

    #[test]
    fn the_basket_goes_with_the_user_to_other_folders() {
        let (mut app, folder, _root) = full();

        press(&mut app, &[KeyCode::Enter]);
        wait(&mut app);
        assert!(app.tank.swimmers()[0].is_hooked, "it moves with its folder");
        press(&mut app, &[KeyCode::Tab, KeyCode::Char(' ')]);
        let message = app.message.clone().unwrap();
        assert!(message.starts_with("It stays: it is in the basket already"));

        assert_eq!(clean_up(&mut app), Some((1, 0)));
        assert_eq!(app.folder, folder, "the folder it was in is gone");
    }

    #[test]
    fn the_question_can_take_items_out() {
        let (mut app, _root) = sample();
        let space = KeyCode::Char(' ');
        press(&mut app, &[KeyCode::Tab, space, KeyCode::Tab, space]);
        let row = |app: &App| match app.cleanup {
            Some(Cleanup::Question(index)) => Some(index),
            _ => None,
        };

        press(&mut app, &[KeyCode::Char('t'), KeyCode::Down]);
        assert_eq!(row(&app), Some(1));
        press(&mut app, &[KeyCode::Tab, KeyCode::Up]);
        assert_eq!(row(&app), Some(1));
        press(&mut app, &[space]);
        assert_eq!(row(&app), Some(0));
        assert_eq!(app.basket.items()[0].entry.name, "large");
        assert!(!app.tank.swimmers()[1].is_hooked);
        press(&mut app, &[space]);
        assert_eq!(row(&app), None, "there is nothing to ask");
    }

    #[test]
    fn tells_what_stayed() {
        let (mut app, folder, _root) = full();
        fs::write(folder.join("large/new"), "written after the scan").unwrap();

        assert_eq!(clean_up(&mut app), Some((0, 1)));
        assert!(folder.join("large/new").exists());
        press(&mut app, &[KeyCode::Esc, KeyCode::Tab, KeyCode::Char(' ')]);
        assert_eq!(app.basket.items().len(), 1, "it was scanned again");
    }

    #[test]
    fn the_root_folder_has_nothing_above_it() {
        let (mut app, _root) = sample();
        app.folder = "/".into();

        press(&mut app, &[KeyCode::Backspace]);

        assert_eq!(app.folder, Path::new("/"));
    }

    #[test]
    fn q_and_control_c_quit() {
        for key in [
            KeyEvent::from(KeyCode::Char('q')),
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
        ] {
            let (mut app, _root) = sample();
            press(&mut app, &[KeyCode::Char('c')]);
            assert!(!app.is_done);
            app.press(key);
            assert!(app.is_done);
        }
    }
}
