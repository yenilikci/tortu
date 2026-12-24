//! The interactive aquarium: keys, moving between folders, and the screen.

use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, IsTerminal},
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc::TryRecvError,
    time::{Duration, Instant, SystemTime},
};

use ratatui::{
    DefaultTerminal,
    crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers},
};

use crate::{
    format,
    growth::Baseline,
    report,
    scan::{self, Entry, Scan, Skipped},
    tank::{self, Tank},
    theme::Colors,
    ui,
};

/// Time between two steps of the animals.
const TICK: Duration = Duration::from_millis(60);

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
    scan: Scan,
    pub(crate) is_scanning: bool,
    pub(crate) tank: Tank,
    pub(crate) colors: Colors,
    /// What the scan left out.
    pub(crate) skipped: Vec<Skipped>,
    /// What to compare the sizes with, if there is a record.
    pub(crate) baseline: Option<Rc<Baseline>>,
    /// A name and not a position, because the scan keeps adding entries.
    pub(crate) selected: Option<OsString>,
    pub(crate) shows_list: bool,
    pub(crate) message: Option<String>,
    is_done: bool,
}

impl App {
    pub(crate) fn open(folder: &Path, baseline: Option<Rc<Baseline>>) -> io::Result<Self> {
        // The full path, so that every folder but the root has a parent.
        let folder = fs::canonicalize(folder)?;
        Ok(Self {
            scan: scan::start(&folder)?,
            baseline,
            folder,
            is_scanning: true,
            tank: Tank::default(),
            colors: Colors::detect(env::var_os("NO_COLOR"), env::var_os("COLORTERM")),
            skipped: Vec::new(),
            selected: None,
            shows_list: false,
            message: None,
            is_done: false,
        })
    }

    fn run(mut self, terminal: &mut DefaultTerminal) -> io::Result<()> {
        let mut next = Instant::now();
        while !self.is_done {
            self.receive();
            let screen = terminal.draw(|frame| ui::draw(frame, &self, SystemTime::now()))?;
            let area = ui::water(screen.area);
            let wait = next.saturating_duration_since(Instant::now());
            if event::poll(wait)?
                && let Event::Key(key) = event::read()?
            {
                self.press(key);
            }
            if Instant::now() >= next {
                self.tank.swim(area, self.position(), SystemTime::now());
                next = Instant::now() + TICK;
            }
        }
        Ok(())
    }

    /// Takes what the scan found since the last call.
    fn receive(&mut self) {
        while self.is_scanning {
            match self.scan.events.try_recv() {
                Ok(scan::Event::Entry(entry)) => {
                    // What the scan left out inside the entry came before it.
                    let folder = &self.folder;
                    let baseline = self.baseline.as_ref().filter(|it| it.has_disk_of(folder));
                    let grown = baseline.map(|it| it.growth(folder, &entry, &self.skipped));
                    self.tank.add(entry, grown.unwrap_or_default());
                }
                Ok(scan::Event::Skipped(item)) => self.skipped.push(item),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.is_scanning = false,
            }
        }
    }

    fn press(&mut self, key: KeyEvent) {
        self.message = None;
        match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.is_done = true;
            }
            KeyCode::Char('q' | 'Q') => self.is_done = true,
            KeyCode::Char('l' | 'L') => self.shows_list = !self.shows_list,
            KeyCode::Esc => self.selected = None,
            KeyCode::Tab | KeyCode::Down => self.select(true),
            KeyCode::BackTab | KeyCode::Up => self.select(false),
            KeyCode::Enter => self.enter(),
            KeyCode::Backspace => self.leave(),
            _ => {}
        }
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
    /// The aquarium offers only what it shows as an animal.
    fn select(&mut self, smaller: bool) {
        let limit = if self.shows_list {
            usize::MAX
        } else {
            tank::ANIMALS
        };
        let count = self.tank.entries().len().min(limit);
        let next = match self.position() {
            Some(index) if smaller => index + 1,
            Some(index) => index.checked_sub(1).unwrap_or(count - 1),
            None if smaller => 0,
            None => count.saturating_sub(1),
        };
        let next = if next < count { next } else { 0 };
        self.selected = self
            .tank
            .entries()
            .nth(next)
            .map(|entry| entry.name.clone());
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

    /// Shows another folder, or a message if it cannot be read.
    fn go(&mut self, folder: &Path, selected: Option<OsString>) {
        match Self::open(folder, self.baseline.clone()) {
            Ok(app) => {
                *self = Self {
                    selected,
                    shows_list: self.shows_list,
                    ..app
                }
            }
            Err(error) => {
                let name = format::printable(folder.as_os_str());
                self.message = Some(format!("Cannot open {name}: {error}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{os::unix::fs::PermissionsExt, thread};

    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::history::Record;

    /// Opens a folder with `large/inside` and `small`, and waits for the scan.
    fn sample() -> (App, TempDir) {
        let root = tempdir().unwrap();
        fs::create_dir(root.path().join("large")).unwrap();
        fs::write(root.path().join("large/inside"), vec![7; 500_000]).unwrap();
        fs::write(root.path().join("small"), "7").unwrap();
        let mut app = App::open(root.path(), None).unwrap();
        wait(&mut app);
        (app, root)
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
        let large = root.path().join("large");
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
