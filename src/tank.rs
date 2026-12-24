//! The aquarium: where the animals are, how they swim, and the whole picture.
//!
//! The picture is a chart. Depth is age, so what nobody changed for long is at
//! the bottom. The kind of an animal tells the kind of the file, and its
//! length the size. Turtles are folders, which carry what is inside. A fat
//! animal grew since the last record. While the sonar is on, the water is dark
//! and only what it found is bright.

use std::{
    cell::RefCell, cmp::Reverse, collections::HashMap, f32::consts::TAU, ffi::OsString,
    time::SystemTime,
};

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    text::{Line, Span},
};

use crate::{
    animal::{self, Pose, Species},
    canvas::{Canvas, Rgb, darken, lighten, mix, whole},
    format,
    noise::{hash, share, wander},
    scan::Entry,
    scene::{self, SURFACE, Scenery},
    search::{Echo, Search},
    theme::Colors,
};

/// How many of the largest entries are animals in a large window. The rest is
/// plankton, which turns into an animal while it is selected.
pub(crate) const ANIMALS: usize = 40;
/// How many of the animals that grew most have a name, also if they are small.
const GROWN: usize = 5;
/// The longest name next to an animal.
const NAME_WIDTH: usize = 26;
/// The most plankton to draw, so it does not hide the animals.
const PLANKTON: usize = 150;
/// Seconds between two steps.
const STEP: f32 = 0.06;
/// From this percentage on, a fuller disk makes the water murkier.
const CLEAR: u8 = 75;
/// What makes the water murky, at the surface and at the floor. It is as bright
/// as the water, so that everything else stays as easy to read.
const MUD: [Rgb; 2] = [[158.0, 160.0, 98.0], [36.0, 38.0, 18.0]];
/// The color of a fishing line.
const LINE: Rgb = [236.0, 240.0, 244.0];
/// The color of the sound that the sonar sends.
const SOUND: Rgb = [96.0, 255.0, 190.0];
/// Seconds between two sounds of the sonar.
const SILENCE: f32 = 3.6;
/// How long the sound is, in columns.
const WAVE: f32 = 9.0;

/// The names of the depths, from the surface to the floor.
const DEPTHS: [&str; 4] = [" today ", " < 30 days ", " < 1 year ", " > 1 year "];

/// The rows of the lines where the [`DEPTHS`] start, and last the floor.
type Lines = [f32; 5];

/// An entry, and where it swims.
#[derive(Debug)]
pub(crate) struct Swimmer {
    pub(crate) entry: Entry,
    /// How many bytes the entry grew since the last record.
    pub(crate) grown: u64,
    /// In the basket, which shows as a hook on a line.
    pub(crate) is_hooked: bool,
    /// What the sonar heard from it, if it is on.
    pub(crate) echo: Option<Echo>,
    seed: u64,
    /// 0 at the left wall and 1 at the right one.
    x: f32,
    /// 0 at the top of its depth and 1 at the bottom.
    y: f32,
    /// Where it wants to go: 1 is right and -1 is left.
    direction: f32,
    /// Where it looks. It follows `direction`, because a turn takes time.
    facing: f32,
    phase: f32,
    /// The length it still has from another day, compared with the right one.
    stretch: f32,
}

impl Swimmer {
    fn new(entry: Entry, grown: u64) -> Self {
        // The name decides the start, so a file is always in a similar place.
        let seed = hash(&entry.name);
        let part = |name| share(hash(&(seed, name)));
        let direction = if part("direction") < 0.5 { -1.0 } else { 1.0 };
        Self {
            entry,
            grown,
            is_hooked: false,
            echo: None,
            seed,
            x: part("x"),
            y: part("y"),
            direction,
            facing: direction,
            phase: part("phase") * TAU,
            stretch: 1.0,
        }
    }

    /// Goes on where the same animal of another day was, with its length.
    fn follow(&mut self, other: &Self) {
        (self.x, self.y) = (other.x, other.y);
        (self.direction, self.facing) = (other.direction, other.facing);
        self.phase = other.phase;
        self.stretch = other.length() / animal::length(&self.entry);
    }

    fn length(&self) -> f32 {
        animal::length(&self.entry) * self.stretch
    }

    fn species(&self, now: SystemTime) -> Species {
        species(&self.entry, now)
    }

    /// How much water an animal of its kind, length and girth takes.
    fn bulk(&self, now: SystemTime) -> f32 {
        self.length().powi(2) * self.species(now).half_height() * self.girth()
    }

    /// How fat it is. The more of it is new, the fatter.
    fn girth(&self) -> f32 {
        if self.grown == 0 {
            return 1.0;
        }
        let percent = self.grown.saturating_mul(100) / self.entry.bytes.max(1);
        1.25 + f32::from(u8::try_from(percent).unwrap_or(100)) / 200.0
    }

    /// The row of its middle, which has to have this much room over and under
    /// it. All of that is in the layer of its age, unless the layer is too low.
    fn row(&self, (over, under): (f32, f32), lines: &Lines, now: SystemTime) -> f32 {
        let (top, bottom) = layer(depth(&self.entry, now), lines);
        let (top, bottom) = (top + over, bottom - under);
        f32::midpoint(top, bottom) + (self.y - 0.5) * (bottom - top).max(0.0)
    }

    /// Swims for one step. `danger` is the side where a shark is, and `murk`
    /// makes every animal slower.
    fn swim(&mut self, time: f32, now: SystemTime, danger: Option<f32>, murk: f32) {
        // Small fish of the same kind decide together, so they form a school.
        let mind = match self.species(now) {
            Species::Tetra => hash("school"),
            _ => self.seed,
        };
        let will = wander(mind, time * 0.21);
        if self.x <= 0.0 {
            self.direction = 1.0;
        } else if self.x >= 1.0 {
            self.direction = -1.0;
        } else if let Some(side) = danger {
            self.direction = -side;
        } else if will.abs() > 0.55 && (0.15..0.85).contains(&self.x) {
            self.direction = will.signum();
        }
        // New entries are lively, and old ones barely move.
        let lively = [1.0, 0.75, 0.5, 0.18][usize::from(depth(&self.entry, now))];
        let hurry = if danger.is_some() { 2.4 } else { 1.0 };
        let pace =
            (0.7 + 0.55 * wander(mind ^ 1, time * 0.4)) * lively * hurry * (1.0 - 0.5 * murk);
        self.facing += (self.direction - self.facing) * 0.13;
        self.x = (self.x + self.facing * pace * 0.045 * STEP).clamp(0.0, 1.0);

        let home = share(hash(&(self.seed, "y")));
        let goal = (home + 0.3 * wander(self.seed ^ 2, time * 0.12)).clamp(0.0, 1.0);
        self.y += (goal - self.y) * 0.02;
        self.phase = (self.phase + (1.6 + pace * 5.0) * STEP) % TAU;
    }

    /// Stays in place and only moves its fins.
    fn rest(&mut self) {
        self.facing += (self.direction - self.facing) * 0.13;
        self.phase = (self.phase + 2.2 * STEP) % TAU;
    }

    /// Swims around a larger animal that is this far away, in shares of the
    /// room that both need.
    fn avoid(&mut self, (across, down): (f32, f32), strength: f32) {
        self.x = (self.x + across.signum() * strength * 0.0012).clamp(0.0, 1.0);
        self.y = (self.y + down.signum() * strength * 0.03).clamp(0.0, 1.0);
    }
}

/// What the sonar found.
#[derive(Debug, Default)]
pub(crate) struct Found {
    /// The largest of the entries that it heard something from, as indexes.
    /// There are at most [`ANIMALS`], and they become animals first.
    largest: Vec<usize>,
    /// How many entries fit, and the size of all of them.
    pub(crate) count: usize,
    pub(crate) bytes: u64,
    /// How much fits inside of the folders.
    pub(crate) inside: usize,
}

/// Everything that swims in a folder.
#[derive(Debug, Default)]
pub(crate) struct Tank {
    /// Sorted, largest first.
    swimmers: Vec<Swimmer>,
    /// The size of all entries.
    bytes: u64,
    has_growth: bool,
    /// The animals of another day, until the same entries are here.
    others: HashMap<OsString, Swimmer>,
    /// Shows an earlier day, which looks like an old photograph.
    pub(crate) is_past: bool,
    /// How much of the disk is in use, in percent. It is 0 if nobody knows.
    pub(crate) used: u8,
    search: Option<Search>,
    found: Found,
    time: f32,
    /// When the sonar was turned on.
    start: f32,
    scenery: RefCell<Scenery>,
}

impl Tank {
    /// An empty tank for the same folder on another day. What is in both of them
    /// stays in its place, and grows or shrinks to its new size.
    pub(crate) fn on_another_day(self, is_past: bool) -> Self {
        let swimmers = self.swimmers.into_iter();
        Self {
            others: swimmers.map(|it| (it.entry.name.clone(), it)).collect(),
            is_past,
            time: self.time,
            ..Self::default()
        }
    }

    /// Adds entries, and how many bytes each of them grew since the last record.
    pub(crate) fn add(&mut self, entries: impl IntoIterator<Item = (Entry, u64)>) {
        for (entry, grown) in entries {
            self.bytes += entry.bytes;
            self.has_growth |= grown > 0;
            let mut swimmer = Swimmer::new(entry, grown);
            swimmer.echo = self.search.as_ref().and_then(|it| it.echo(&swimmer.entry));
            if let Some(other) = self.others.remove(&swimmer.entry.name) {
                swimmer.follow(&other);
            }
            self.swimmers.push(swimmer);
        }
        // Once for all of them, because a folder can have a million entries.
        self.swimmers.sort_by_key(|it| Reverse(it.entry.bytes));
        self.count_found();
    }

    /// Turns the sonar on, or lets it look for something else, or turns it off.
    pub(crate) fn search(&mut self, search: Option<Search>) {
        if self.search.is_none() {
            self.start = self.time;
        }
        for it in &mut self.swimmers {
            it.echo = search.as_ref().and_then(|search| search.echo(&it.entry));
        }
        self.search = search;
        self.count_found();
    }

    fn count_found(&mut self) {
        let mut found = Found::default();
        for (index, it) in self.swimmers.iter().enumerate() {
            let Some(echo) = it.echo else { continue };
            if found.largest.len() < ANIMALS {
                found.largest.push(index);
            }
            found.inside += echo.inside;
            if echo.is_match {
                found.count += 1;
                found.bytes += it.entry.bytes;
            }
        }
        self.found = found;
    }

    /// What the sonar found, if it is on.
    pub(crate) fn found(&self) -> Option<&Found> {
        self.search.as_ref().map(|_| &self.found)
    }

    /// The indexes of the entries to look at, largest first: everything, or what
    /// the sonar heard something from.
    pub(crate) fn rows(&self) -> impl Iterator<Item = usize> {
        let swimmers = self.swimmers.iter().enumerate();
        let rows = swimmers.filter(|(_, it)| self.search.is_none() || it.echo.is_some());
        rows.map(|(index, _)| index)
    }

    /// The size of all entries.
    pub(crate) fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The entries and how they swim, largest first.
    pub(crate) fn swimmers(&self) -> &[Swimmer] {
        &self.swimmers
    }

    /// The entries, largest first.
    pub(crate) fn entries(&self) -> impl ExactSizeIterator<Item = &Entry> {
        self.swimmers.iter().map(|swimmer| &swimmer.entry)
    }

    /// Puts the entries that `is_hooked` accepts on a hook, and frees the rest.
    pub(crate) fn hook(&mut self, is_hooked: impl Fn(&Entry) -> bool) {
        for swimmer in &mut self.swimmers {
            swimmer.is_hooked = is_hooked(&swimmer.entry);
        }
    }

    /// Whether an entry grew since the last record.
    pub(crate) fn has_growth(&self) -> bool {
        self.has_growth
    }

    /// The animals that grew most, as indexes.
    fn most_grown(&self, count: usize) -> Vec<usize> {
        let grown = self.animals(count, None).filter(|(_, it)| it.grown > 0);
        let mut grown: Vec<_> = grown
            .map(|(index, it)| (Reverse(it.grown), index))
            .collect();
        grown.sort_unstable();
        grown
            .into_iter()
            .take(GROWN)
            .map(|(_, index)| index)
            .collect()
    }

    /// The entries that are animals, each with its index: the `count` largest
    /// ones, and last the selected one if it is plankton otherwise. What the
    /// sonar found comes before what is larger.
    fn animals(
        &self,
        count: usize,
        selected: Option<usize>,
    ) -> impl Iterator<Item = (usize, &Swimmer)> {
        let found = &self.found.largest;
        let others = (0..self.swimmers.len()).filter(|index| !found.contains(index));
        let animals = found.iter().copied().chain(others).take(count);
        let mut animals: Vec<_> = animals.collect();
        animals.sort_unstable();
        let selected = selected.filter(|index| !animals.contains(index));
        animals.extend(selected);
        let animals = animals.into_iter();
        animals.filter_map(|index| Some((index, self.swimmers.get(index)?)))
    }

    /// Divides the water into the depths. Most folders are of about one age, so
    /// a depth gets more room when more or larger animals are in it.
    fn lines(&self, count: usize, rows: f32, now: SystemTime) -> Lines {
        let water = scene::floor(rows) - SURFACE;
        // Not 0, so that an empty tank is divided too.
        let mut full = [1.0; 4];
        for (_, it) in self.animals(count, None) {
            full[usize::from(depth(&it.entry, now))] += it.bulk(now);
        }
        let total: f32 = full.iter().sum();
        // Every depth has a line and at least two rows for an animal.
        let least = (water * 0.1).max(3.0).min(water / 4.0);
        let mut row = SURFACE + 0.5;
        let mut lines = [row.floor(); 5];
        for (line, part) in lines.iter_mut().skip(1).zip(full) {
            row += least + (water - least * 4.0) * part / total;
            *line = row.floor();
        }
        lines
    }

    /// Finds the place and the size of every animal in a window.
    fn poses(&self, area: Rect, selected: Option<usize>, now: SystemTime) -> Vec<Pose> {
        let (columns, rows) = (f32::from(area.width), f32::from(area.height));
        let count = count(area);
        let (floor, lines) = (scene::floor(rows), self.lines(count, rows, now));
        // The more animals there are, the smaller all of them become.
        let animals = self.animals(count, None);
        let full: f32 = animals.map(|(_, it)| it.bulk(now)).sum();
        let size = (0.3 * columns * (floor - SURFACE) / full.max(1.0))
            .sqrt()
            .clamp(0.4, 1.5);
        let mut poses = Vec::new();
        for (index, it) in self.animals(count, selected) {
            // A pufferfish shows that there is more inside.
            let is_puffed = Some(index) == selected && it.species(now) == Species::Pufferfish;
            let size = if is_puffed { size * 1.25 } else { size };
            let length = it.length() * size;
            let length = length.max(3.0).min(columns * 0.4);
            let mut pose = Pose {
                x: 1.0 + length / 2.0 + it.x * (columns - 2.0 - length),
                y: 0.0,
                length,
                facing: it.facing,
                phase: it.phase,
                girth: it.girth(),
            };
            let high = pose.high(it.species(now));
            // With a row for the name, which is easy to match when it is under
            // the animal.
            let y = it.row((high, high + 1.0), &lines, now);
            pose.y = y.min(floor + 0.5 - high).max(SURFACE + 0.4 + high);
            poses.push(pose);
        }
        poses
    }

    /// Moves every animal but the selected one, which waits to be read, and the
    /// ones on a hook.
    pub(crate) fn swim(&mut self, area: Rect, selected: Option<usize>, now: SystemTime) {
        self.time += STEP;
        // Nobody makes room for plankton, also while it is selected.
        let count = count(area);
        let animals = self.animals(count, None);
        let (animals, species): (Vec<_>, Vec<_>) =
            animals.map(|(index, it)| (index, it.species(now))).unzip();
        let poses = self.poses(area, selected.filter(|it| animals.contains(it)), now);
        let murk = self.murk();
        for (index, swimmer) in self.swimmers.iter_mut().enumerate() {
            let place = animals.binary_search(&index).ok();
            // What nobody sees does not need to move.
            if place.is_none() && index >= count + PLANKTON && Some(index) != selected {
                continue;
            }
            swimmer.stretch += (1.0 - swimmer.stretch) * 0.12;
            if Some(index) == selected || swimmer.is_hooked {
                swimmer.rest();
                continue;
            }
            let mut danger = None;
            // The larger animals come first, and the smaller ones make room.
            // Plankton has no pose, so it goes where it wants.
            let place = place.unwrap_or_default();
            for (other, kind) in poses.iter().zip(&species).take(place) {
                let (pose, own) = (&poses[place], &species[place]);
                let (across, down) = (pose.x - other.x, pose.y - other.y);
                let wide = f32::midpoint(pose.length, other.length);
                let high = pose.high(*own) + other.high(*kind);
                let near = 1.0 - across.abs() / wide;
                if near > 0.0 && down.abs() < high + 0.5 {
                    swimmer.avoid((across, down), near + 0.3);
                }
                let is_food = swimmer.entry.bytes < animal::GIGABYTE && !swimmer.entry.is_dir;
                if *kind == Species::Shark
                    && is_food
                    && across.abs() < wide + 4.0
                    && down.abs() < high + 2.0
                {
                    danger = Some(-across.signum());
                }
            }
            swimmer.swim(self.time, now, danger, murk);
        }
    }

    /// Draws the water with everything in it.
    pub(crate) fn draw(
        &self,
        area: Rect,
        buffer: &mut Buffer,
        selected: Option<usize>,
        colors: Colors,
        now: SystemTime,
    ) {
        let poses = self.poses(area, selected, now);
        let mut scenery = self.scenery.borrow_mut();
        let mut canvas = scenery.paint(area.width, area.height, self.time, colors);
        let count = count(area);
        let lines = self.lines(count, canvas.rows(), now);
        let rows = canvas.rows();
        if self.murk() > 0.0 {
            canvas.recolor(|_, y, color| self.cloud(color, share_of_water(y, rows)));
        }
        for column in (0..area.width).step_by(3) {
            for line in &lines[1..4] {
                let water = self.water(share_of_water(*line, rows));
                let color = mix(water, [220.0, 240.0, 250.0], 0.45);
                canvas.symbol(column.into(), *line, '·', color);
            }
        }
        self.draw_plankton(&mut canvas, (count, selected), &lines, now);

        // The largest are drawn last, then what the sonar found, and then the
        // selected one, so they are never hidden.
        let mut animals: Vec<_> = self.animals(count, selected).zip(&poses).collect();
        animals.sort_by_key(|((index, it), _)| {
            (Some(*index) == selected, it.echo.is_some(), Reverse(*index))
        });
        let named = self.named(area);
        let size = (canvas.columns(), rows);
        let mut is_dark = false;
        let mut labels = Vec::new();
        for ((index, swimmer), pose) in animals {
            let is_selected = Some(index) == selected;
            if !is_dark && (is_selected || swimmer.echo.is_some()) {
                self.draw_sound(&mut canvas);
                is_dark = true;
            }
            let deep = share_of_water(pose.y, rows);
            let water = self.water(deep);
            // Water between the animal and the viewer.
            let blur = match (swimmer.echo, selected) {
                _ if is_selected => 0.0,
                // Only something inside of it fits.
                (Some(echo), _) if !echo.is_match => 0.5,
                (Some(_), Some(_)) => 0.3,
                (None, Some(_)) => 0.6,
                (_, None) => 0.02 + 0.08 * deep + 0.22 * self.murk(),
            };
            let echo = 0.35
                * swimmer
                    .echo
                    .map_or(0.0, |_| self.sound(pose.x, pose.y, size));
            let species = swimmer.species(now);
            if swimmer.is_hooked {
                draw_line(&mut canvas, pose);
            }
            animal::draw(&mut canvas, species, pose, |color| {
                lighten(mix(color, water, blur), echo)
            });
            if named.contains(&index) || swimmer.is_hooked || is_selected {
                let high = pose.high(species);
                labels.push(Label {
                    swimmer,
                    is_selected,
                    x: pose.x,
                    half: pose.length / 2.0,
                    sides: [pose.y + high + 0.8, pose.y - high - 1.2],
                });
            }
        }
        if !is_dark {
            self.draw_sound(&mut canvas);
        }
        if self.is_past {
            canvas.fade();
        }
        canvas.show(area, buffer, colors);

        for (name, line) in DEPTHS.iter().zip(lines) {
            buffer.set_string(area.x, area.y + whole(line), name, colors.quiet());
        }
        labels.reverse();
        draw_labels(labels, area, buffer, colors, |it| {
            layer(depth(&it.entry, now), &lines)
        });
    }

    /// The animals with a name, as indexes. A larger window has room for more.
    fn named(&self, area: Rect) -> Vec<usize> {
        let names = usize::from(area.width) * usize::from(area.height) / 700;
        let names = names.clamp(3, 10);
        if self.search.is_some() {
            return self.found.largest.iter().copied().take(names).collect();
        }
        (0..names).chain(self.most_grown(count(area))).collect()
    }

    /// How murky the water is, from 0 to 1.
    pub(crate) fn murk(&self) -> f32 {
        f32::from(self.used.saturating_sub(CLEAR)) / f32::from(100 - CLEAR)
    }

    /// The color of the water between the animals.
    fn water(&self, depth: f32) -> Rgb {
        self.cloud(scene::water(depth), depth)
    }

    /// A color behind the mud in the water.
    fn cloud(&self, color: Rgb, depth: f32) -> Rgb {
        let [top, bottom] = MUD;
        let mud = mix(top, bottom, depth.clamp(0.0, 1.0).sqrt());
        mix(color, mud, 0.7 * self.murk())
    }

    /// Makes the water dark while the sonar is on, with its sound in it.
    fn draw_sound(&self, canvas: &mut Canvas) {
        if self.search.is_none() {
            return;
        }
        let size = (canvas.columns(), canvas.rows());
        canvas.recolor(|x, y, color| mix(darken(color, 0.55), SOUND, 0.4 * self.sound(x, y, size)));
    }

    /// How loud the sound of the sonar is at a position, from 0 to 1. It starts
    /// at the surface and spreads in a circle. A row is as high as two columns.
    fn sound(&self, x: f32, y: f32, (columns, rows): (f32, f32)) -> f32 {
        let far = (columns / 2.0).hypot(rows * 2.0) + WAVE;
        let reach = (self.time - self.start) % SILENCE / SILENCE * far * 1.3;
        let behind = reach - (x - columns / 2.0).hypot((y - SURFACE) * 2.0);
        if (0.0..WAVE).contains(&behind) {
            1.0 - behind / WAVE
        } else {
            0.0
        }
    }

    fn draw_plankton(
        &self,
        canvas: &mut Canvas,
        (count, selected): (usize, Option<usize>),
        lines: &Lines,
        now: SystemTime,
    ) {
        let animals: Vec<_> = self.animals(count, selected).map(|it| it.0).collect();
        let plankton = self.swimmers.iter().enumerate();
        let plankton = plankton.filter(|(index, _)| !animals.contains(index));
        for (_, swimmer) in plankton.take(PLANKTON) {
            let glow = 0.5 + 0.5 * swimmer.phase.sin();
            let y = swimmer.row((0.5, 0.5), lines, now);
            let color = mix(
                self.water(share_of_water(y, canvas.rows())),
                [190.0, 255.0, 214.0],
                0.35 + 0.5 * glow,
            );
            let symbol = if glow > 0.6 { '*' } else { '·' };
            canvas.symbol(swimmer.x * canvas.columns(), y, symbol, color);
        }
    }
}

/// The name of an animal, and where the animal is.
struct Label<'a> {
    swimmer: &'a Swimmer,
    is_selected: bool,
    /// The middle of the animal, and half of its length.
    x: f32,
    half: f32,
    /// The rows under and above it.
    sides: [f32; 2],
}

/// Writes the names next to the animals, as many as there is room for. `layer`
/// gives the water of an animal.
fn draw_labels(
    mut labels: Vec<Label<'_>>,
    area: Rect,
    buffer: &mut Buffer,
    colors: Colors,
    layer: impl Fn(&Swimmer) -> (f32, f32),
) {
    // The selected animal gets the best place, then what the sonar found,
    // what is in the basket and what grew, and then the largest.
    labels.sort_by_key(|label| {
        let it = label.swimmer;
        let is_found = it.echo.is_some();
        (!label.is_selected, !is_found, !it.is_hooked, it.grown == 0)
    });
    let has_selected = labels.first().is_some_and(|it| it.is_selected);
    let mut taken: Vec<Rect> = Vec::new();
    for Label {
        swimmer,
        is_selected,
        x,
        half,
        sides,
    } in labels
    {
        let name = match swimmer.echo {
            _ if is_selected => colors.selected(),
            _ if has_selected => colors.quiet(),
            Some(echo) if !echo.is_match => colors.quiet(),
            _ => colors.strong(),
        };
        let label = label(swimmer, name, colors);
        let width = u16::try_from(label.width())
            .unwrap_or(area.width)
            .min(area.width);
        let column = whole(x - f32::from(width) / 2.0).min(area.width - width);
        // Under the animal, or above it if another name is there. The name
        // tells the age too, so it goes over the animal before it goes into
        // another layer.
        let (top, bottom) = layer(swimmer);
        let [under, above] = sides;
        let inside = |row: f32| row.clamp(top, bottom - 1.0);
        let place = [under, above, inside(under), inside(above)]
            .into_iter()
            .filter(|row| (top..bottom).contains(row))
            .map(|row| Rect::new(area.x + column, area.y + whole(row), width, 1))
            .find(|place| !taken.iter().any(|other| other.intersects(*place)));
        if let Some(place) = place {
            buffer.set_line(place.x, place.y, &label, width);
            taken.push(place);
        }
        if is_selected {
            // No other name may cover the selected animal.
            let (left, top) = (whole(x - half), whole(above + 1.2));
            let size = (whole(half * 2.0), whole(under).saturating_sub(top));
            taken.push(Rect::new(area.x + left, area.y + top, size.0, size.1));
        }
    }
}

/// Draws a fishing line from above the water to the mouth of an animal.
fn draw_line(canvas: &mut Canvas, pose: &Pose) {
    let mouth = pose.x + pose.facing * pose.length * 0.5;
    for row in 0..whole(pose.y) {
        canvas.symbol(mouth, row.into(), '│', LINE);
    }
    canvas.symbol(mouth, pose.y, '╯', LINE);
}

/// The name and the size of an animal, to show next to it, and its growth.
fn label(swimmer: &Swimmer, name: Style, colors: Colors) -> Line<'static> {
    let entry = &swimmer.entry;
    let text = format::shorten(&format::name(entry), NAME_WIDTH);
    let mut spans = vec![
        Span::styled(format!(" {text} "), name),
        Span::styled(format!(" {} ", format::size(entry.bytes)), colors.number()),
    ];
    if swimmer.grown > 0 {
        let change = format::change(0, swimmer.grown);
        spans.push(Span::styled(format!(" {change} "), colors.growth()));
    }
    if let Some(inside) = inside(swimmer) {
        spans.push(Span::styled(format!(" {inside} "), colors.quiet()));
    }
    if swimmer.is_hooked {
        spans.push(Span::styled(" in the basket ", colors.selected()));
    }
    Line::from(spans)
}

/// What the sonar heard from the inside of a folder.
pub(crate) fn inside(swimmer: &Swimmer) -> Option<String> {
    let inside = swimmer.echo?.inside;
    (inside > 0).then(|| format!("{inside} found inside"))
}

/// How many entries are animals. A small window has fewer of them, so they are
/// large enough to look like animals.
fn count(area: Rect) -> usize {
    let cells = usize::from(area.width) * usize::from(area.height);
    (cells / 120).clamp(8, ANIMALS)
}

/// Whether the aquarium fits.
pub(crate) fn fits(area: Rect) -> bool {
    area.width >= 50 && area.height >= 14
}

pub(crate) fn species(entry: &Entry, now: SystemTime) -> Species {
    Species::of(entry, depth(entry, now) == 3)
}

/// The depth of an entry, as an index into [`DEPTHS`]. Without a date it stays
/// at the surface, because the bottom means that it is old.
fn depth(entry: &Entry, now: SystemTime) -> u8 {
    match format::days_since(entry.modified, now) {
        None | Some(0) => 0,
        Some(1..30) => 1,
        Some(30..365) => 2,
        Some(_) => 3,
    }
}

/// The water of a depth, from below its line to the next one.
fn layer(depth: u8, lines: &Lines) -> (f32, f32) {
    let depth = usize::from(depth);
    (lines[depth] + 1.0, lines[depth + 1])
}

/// How deep a row is: 0 at the surface and 1 at the floor.
fn share_of_water(row: f32, rows: f32) -> f32 {
    (row - SURFACE) / (scene::floor(rows) - SURFACE)
}

#[cfg(test)]
mod tests {
    use ratatui::style::Color;

    use super::*;
    use crate::scan::Large;

    const AREA: Rect = Rect::new(0, 1, 120, 40);
    const GB: u64 = 1_000_000_000;

    fn tank(entries: &[(&str, u64, u64)]) -> Tank {
        let mut tank = Tank::default();
        let example =
            |(name, bytes, days): &(&str, u64, u64)| (Entry::example(name, *bytes, *days), 0);
        tank.add(entries.iter().map(example));
        tank
    }

    /// The rows of a picture as text.
    fn picture(tank: &Tank, area: Rect, selected: Option<usize>, colors: Colors) -> Vec<String> {
        let mut buffer = Buffer::empty(area);
        tank.draw(area, &mut buffer, selected, colors, Entry::now());
        let rows = buffer.content.chunks(area.width.into());
        rows.map(|row| row.iter().map(ratatui::buffer::Cell::symbol).collect())
            .collect()
    }

    fn row_of(picture: &[String], text: &str) -> Option<usize> {
        picture.iter().position(|row| row.contains(text))
    }

    #[test]
    fn sorts_the_largest_first() {
        let mut tank = tank(&[("b", 2, 0), ("d", 4, 0), ("a", 1, 0)]);
        tank.add([(Entry::example("c", 3, 0), 0)]);

        let names: Vec<_> = tank.entries().map(|entry| entry.name.clone()).collect();
        assert_eq!(names, ["d", "c", "b", "a"]);
        assert_eq!(tank.bytes(), 10);
    }

    #[test]
    fn older_entries_are_deeper() {
        let mut tank = tank(&[
            ("a", 4000, 0),
            ("b", 3000, 5),
            ("c", 2000, 90),
            ("d", 1000, 900),
        ]);
        tank.swimmers[0].entry.modified = None;

        let poses = tank.poses(AREA, None, Entry::now());
        assert!(poses.windows(2).all(|pair| pair[0].y < pair[1].y));
    }

    #[test]
    fn animals_stay_in_the_water() {
        let mut tank = tank(&[
            ("whale", 40 * GB, 0),
            ("shark", 2 * GB, 0),
            ("folder/", 3 * GB, 0),
            ("fish", 90_000, 0),
            ("code.rs", 9_000, 0),
            ("bones", GB, 900),
        ]);
        for area in [AREA, Rect::new(0, 0, 50, 14), Rect::new(0, 0, 3, 1)] {
            let mut turns = 0;
            for _ in 0..4000 {
                let before = tank.swimmers[3].direction;
                tank.swim(area, None, Entry::now());
                turns += u16::from(before * tank.swimmers[3].direction < 0.0);
                for swimmer in &tank.swimmers {
                    assert!((0.0..=1.0).contains(&swimmer.x));
                    assert!((0.0..=1.0).contains(&swimmer.y));
                }
            }
            assert!(turns > 1, "it never turned around");
        }
    }

    #[test]
    fn an_animal_turns_at_the_wall() {
        let mut tank = tank(&[("fish", 90_000, 0)]);
        for (wall, direction) in [(0.0, 1.0), (1.0, -1.0)] {
            tank.swimmers[0].x = wall;
            tank.swim(AREA, None, Entry::now());
            assert!((tank.swimmers[0].direction - direction).abs() < 0.1);
        }
    }

    #[test]
    fn a_full_disk_makes_the_water_murky_and_the_animals_slow() {
        let look = |used| {
            let mut tank = tank(&[("archive.zip", 90_000_000, 0)]);
            tank.used = used;
            let mut buffer = Buffer::empty(AREA);
            tank.draw(AREA, &mut buffer, None, Colors::All, Entry::now());
            let [red, _, blue] = tank.water(0.5);
            let mut way = 0.0;
            for _ in 0..200 {
                let before = tank.swimmers[0].x;
                tank.swim(AREA, None, Entry::now());
                way += (tank.swimmers[0].x - before).abs();
            }
            (blue - red, way, buffer)
        };

        let (clear, half, full) = (look(75), look(88), look(100));

        assert_eq!(look(0), clear, "there is enough room");
        assert!(clear.0 > half.0 && half.0 > full.0, "it is less blue");
        let at = (60, 20);
        assert_ne!(clear.2[at].bg, full.2[at].bg);
        assert!(clear.1 > half.1 && half.1 > full.1, "it swims less far");
        assert!(full.1 > 0.0, "it still swims");
    }

    #[test]
    fn the_selected_animal_waits() {
        let mut tank = tank(&[("archive.zip", 90_000_000, 0), ("fish", 90_000, 0)]);
        let place = |tank: &Tank, index: usize| (tank.swimmers[index].x, tank.swimmers[index].y);
        let (first, second) = (place(&tank, 0), place(&tank, 1));

        for _ in 0..20 {
            tank.swim(AREA, Some(0), Entry::now());
        }

        assert_eq!(place(&tank, 0), first);
        assert_ne!(place(&tank, 1), second);
        let length = |selected| tank.poses(AREA, selected, Entry::now())[0].length;
        assert!(length(Some(0)) > length(None), "a pufferfish puffs up");
    }

    #[test]
    fn a_small_fish_flees_from_a_shark() {
        let mut tank = tank(&[("shark", 2 * GB, 0), ("fish", 90_000, 0)]);
        for swimmer in &mut tank.swimmers {
            (swimmer.x, swimmer.y) = (0.5, 0.5);
        }
        tank.swimmers[1].x = 0.55;
        tank.swimmers[1].direction = -1.0;

        tank.swim(AREA, None, Entry::now());

        assert!(tank.swimmers[1].direction > 0.0);
    }

    #[test]
    fn a_smaller_animal_makes_room() {
        let mut tank = tank(&[("one/", 800_000_000, 0), ("two/", 700_000_000, 0)]);
        for swimmer in &mut tank.swimmers {
            (swimmer.x, swimmer.y) = (0.5, 0.5);
        }
        let distance = |tank: &Tank| {
            let poses = tank.poses(AREA, None, Entry::now());
            (poses[0].x - poses[1].x).hypot(poses[0].y - poses[1].y)
        };
        let before = distance(&tank);
        for _ in 0..100 {
            tank.swim(AREA, None, Entry::now());
        }

        assert!(distance(&tank) > before + 2.0);
    }

    #[test]
    fn names_the_largest_animals() {
        let tank = tank(&[("film.mov", 9 * GB, 0), ("old.zip", 700_000_000, 800)]);

        for colors in [Colors::All, Colors::Few, Colors::None] {
            let picture = picture(&tank, AREA, None, colors);
            let new = row_of(&picture, " film.mov  9.0 GB ").unwrap();
            let old = row_of(&picture, " old.zip  700.0 MB ").unwrap();
            assert!(row_of(&picture, " > 1 year ").unwrap() <= old);
            assert!(new < old);
        }
    }

    #[test]
    fn a_name_is_in_the_depth_of_its_age() {
        for height in [14, 24, 40, 60] {
            let area = Rect::new(0, 0, 100, height);
            for (depth, days) in [0, 5, 90, 900].into_iter().enumerate() {
                for place in [0.0, 0.5, 1.0] {
                    // The others leave little room in the other depths.
                    let mut tank = tank(&[
                        ("large/", 3 * GB, days),
                        ("b/", 2 * GB, 90),
                        ("c/", 2 * GB, 90),
                    ]);
                    tank.swimmers[0].y = place;

                    let picture = picture(&tank, area, None, Colors::All);
                    let name = row_of(&picture, " large/  3.0 GB ").unwrap();
                    let line = |depth: usize| row_of(&picture, DEPTHS.get(depth)?);
                    assert!(line(depth).unwrap() < name, "{height} {days} {place}");
                    assert!(
                        line(depth + 1).is_none_or(|next| name < next),
                        "{height} {days} {place}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_depth_with_more_animals_has_more_room() {
        let heights = |entries: &[(&str, u64, u64)]| {
            let lines = tank(entries).lines(ANIMALS, 60.0, Entry::now());
            [0, 1, 2, 3].map(|depth| lines[depth + 1] - lines[depth])
        };

        let [today, month, year, old] = heights(&[]);
        assert!((today - old).abs() < 1.1 && (month - year).abs() < 1.1);
        let [today, month, year, old] =
            heights(&[("a/", GB, 90), ("b/", GB, 90), ("c", 90_000, 5)]);
        assert!(year > month && month > today && month > old);
        assert!(today >= 3.0 && old >= 3.0, "an empty depth is still there");
    }

    #[test]
    fn an_animal_is_in_the_depth_of_its_age() {
        for rows in [14.0, 24.0, 40.0, 60.0] {
            for (depth, days) in (0..).zip([0, 5, 90, 900]) {
                for (place, high) in [(0.0, 0.5), (1.0, 0.5), (0.0, 1.0), (1.0, 1.0)] {
                    let mut tank = tank(&[("fish", 9, days)]);
                    tank.swimmers[0].y = place;

                    let lines = tank.lines(ANIMALS, rows, Entry::now());
                    let (top, bottom) = layer(depth, &lines);
                    let row = tank.swimmers[0].row((high, high), &lines, Entry::now());
                    assert!(row - high >= top - 0.01 && row + high <= bottom + 0.01);
                }
            }
        }
    }

    #[test]
    fn a_name_is_under_its_animal() {
        for place in [0.0, 0.5, 1.0] {
            let mut tank = tank(&[("large/", 3 * GB, 90), ("b/", 2 * GB, 5)]);
            tank.swimmers[0].y = place;

            let name = row_of(&picture(&tank, AREA, None, Colors::All), " large/ ").unwrap();
            let pose = &tank.poses(AREA, None, Entry::now())[0];
            assert!(name > whole(pose.y).into(), "{place}");
        }
    }

    #[test]
    fn names_a_small_animal_only_while_it_is_selected() {
        let mut tank = tank(&[]);
        for index in 0..60 {
            let name = format!("file-{index}");
            tank.add([(Entry::example(&name, 5000 - index, index * 9), 0)]);
        }

        assert_eq!(
            row_of(&picture(&tank, AREA, None, Colors::All), "file-30"),
            None
        );
        let picture = picture(&tank, AREA, Some(30), Colors::All);
        assert!(row_of(&picture, "file-30").is_some());
    }

    #[test]
    fn plankton_is_an_animal_with_a_name_while_it_is_selected() {
        let mut tank = tank(&[]);
        for index in 0..300_u16 {
            let bytes = 90_000_000 - u64::from(index) * 1000;
            tank.add([(Entry::example(&format!("file-{index}"), bytes, 5), 0)]);
        }
        let place = |selected| {
            let poses = tank.poses(AREA, selected, Entry::now());
            poses.iter().map(|it| (it.x, it.y)).collect::<Vec<_>>()
        };

        for selected in [ANIMALS, ANIMALS + 9, ANIMALS + PLANKTON + 9] {
            let picture = picture(&tank, AREA, Some(selected), Colors::All);
            assert!(row_of(&picture, &format!(" file-{selected} ")).is_some());
            let (others, animal) = (place(None), place(Some(selected)));
            assert_eq!(animal.len(), ANIMALS + 1);
            assert_eq!(animal[..ANIMALS], others, "the others stay in place");
        }
    }

    #[test]
    fn a_small_window_has_fewer_and_larger_animals() {
        let names: Vec<_> = (0..60).map(|index| format!("{index}.zip")).collect();
        let entries: Vec<_> = names.iter().map(|it| (it.as_str(), GB, 5)).collect();
        let tank = tank(&entries);
        let small = Rect::new(0, 0, 80, 21);

        let poses = tank.poses(small, None, Entry::now());

        assert_eq!(poses.len(), 14);
        assert!(poses.iter().all(|it| it.length > 8.0));
        assert_eq!(tank.poses(AREA, None, Entry::now()).len(), ANIMALS);
        assert_eq!(tank.poses(small, Some(20), Entry::now()).len(), 15);
    }

    #[test]
    fn only_what_is_visible_moves() {
        let mut tank = tank(&[]);
        let entry = |index: u64| Entry::example(&format!("file-{index}"), 9000 - index, 5);
        tank.add((0..400).map(|index| (entry(index), 0)));
        let phases = |tank: &Tank| tank.swimmers.iter().map(|it| it.phase).collect::<Vec<_>>();
        let before = phases(&tank);

        tank.swim(AREA, Some(300), Entry::now());

        let after = phases(&tank);
        let moves = |index: usize| (before[index] - after[index]).abs() > 0.001;
        assert!(moves(0) && moves(ANIMALS + PLANKTON - 1) && moves(300));
        assert!(!moves(ANIMALS + PLANKTON) && !moves(399));
    }

    #[test]
    fn what_grew_is_fat_and_has_a_name() {
        let mut tank = tank(&[]);
        for index in 0..60_u8 {
            // The largest did not grow, and some of the others did.
            let grown = if index % 6 == 5 {
                u64::from(index) * 1000
            } else {
                0
            };
            let name = format!("file-{index}");
            let entry = Entry::example(&name, 90_000_000 - u64::from(index), 5);
            tank.add([(entry, grown)]);
        }
        assert_eq!(
            tank.most_grown(ANIMALS),
            [35, 29, 23, 17, 11],
            "59 is plankton"
        );

        let poses = tank.poses(AREA, None, Entry::now());
        assert!(poses[35].girth > 1.2 && (poses[34].girth - 1.0).abs() < 0.01);
        let picture = picture(&tank, AREA, None, Colors::None);
        assert!(row_of(&picture, " file-35  89.9 MB  +35.0 kB ").is_some());
    }

    #[test]
    fn what_is_in_the_basket_hangs_on_a_line() {
        let mut tank = tank(&[("a.zip", 9 * GB, 5), ("b", 90_000, 5)]);
        let text = " b  90.0 kB  in the basket ";
        assert!(row_of(&picture(&tank, AREA, None, Colors::All), text).is_none());

        tank.hook(|entry| entry.name == "b");

        let place = (tank.swimmers[1].x, tank.swimmers[1].y);
        for _ in 0..20 {
            tank.swim(AREA, None, Entry::now());
        }
        assert_eq!(place, (tank.swimmers[1].x, tank.swimmers[1].y));
        for colors in [Colors::All, Colors::None] {
            let picture = picture(&tank, AREA, None, colors);
            assert!(row_of(&picture, text).is_some());
            assert!(picture[0].contains('│'), "{}", picture[0]);
        }
    }

    #[test]
    fn the_more_is_new_the_fatter_it_is() {
        let girth = |bytes, grown| Swimmer::new(Entry::example("a", bytes, 0), grown).girth();
        assert!((girth(GB, 0) - 1.0).abs() < 0.01);
        assert!(girth(GB, 1) > 1.2);
        assert!(girth(GB, GB / 2) > girth(GB, GB / 4));
        assert!(girth(GB, GB) < 1.8);
        assert!(girth(0, GB) < 1.8, "it cannot burst");
    }

    #[test]
    fn an_animal_stays_in_its_place_on_another_day() {
        let mut today = tank(&[("a.zip", 40 * GB, 5), ("b", 90_000_000, 5)]);
        for _ in 0..50 {
            today.swim(AREA, None, Entry::now());
        }
        let place = |it: &Swimmer| (it.x, it.y, it.facing, it.phase);
        let (before, long) = (place(&today.swimmers[0]), today.swimmers[0].length());

        let mut past = today.on_another_day(true);
        past.add([
            (Entry::example("a.zip", 20_000_000, 5), 0),
            (Entry::example("new", 30_000_000, 5), 0),
        ]);

        let animal = &past.swimmers[1];
        assert_eq!(place(animal), before);
        assert!(
            (animal.length() - long).abs() < 0.01,
            "it shrinks from here"
        );
        for _ in 0..80 {
            past.swim(AREA, Some(1), Entry::now());
        }
        let animal = &past.swimmers[1];
        let right = animal::length(&animal.entry);
        assert!(right < long && (animal.length() - right).abs() < 0.01);
    }

    #[test]
    fn the_past_looks_like_an_old_photograph() {
        let mut tank = tank(&[("a.zip", GB, 5)]);
        let colors = |tank: &Tank| {
            let mut buffer = Buffer::empty(AREA);
            tank.draw(AREA, &mut buffer, None, Colors::All, Entry::now());
            // The water in the middle, without any text.
            buffer[(60, 12)].bg
        };
        let is_blue = |color| matches!(color, Color::Rgb(red, _, blue) if blue > red);
        assert!(is_blue(colors(&tank)));

        tank.is_past = true;

        assert!(!is_blue(colors(&tank)));
    }

    /// 60 files, and the smallest of them is a film. Then a folder with a film.
    fn with_films() -> Tank {
        let mut tank = tank(&[("x.mp4", 9000, 5)]);
        let file = |index: u64| Entry::example(&format!("file-{index}"), 90_000 - index, 5);
        tank.add((0..60).map(|index| (file(index), 0)));
        tank.search(Search::parse(".mp4", Entry::now()));
        let mut films = Entry::example("films/", GB, 5);
        films.large = ["/films/", "/films/y.mp4", "/films/z.mp4"]
            .map(|path| Large::example(path, GB / 2))
            .into();
        tank.add([(films, 0)]);
        tank
    }

    #[test]
    fn the_sonar_shows_what_it_found_and_nothing_else() {
        let mut tank = with_films();

        let found = tank.found().unwrap();
        assert_eq!((found.count, found.bytes, found.inside), (1, 9000, 2));
        assert_eq!(tank.rows().collect::<Vec<_>>(), [0, 61]);
        let rows = picture(&tank, AREA, None, Colors::All);
        assert!(
            row_of(&rows, " x.mp4  9.0 kB ").is_some(),
            "it is not plankton now"
        );
        assert!(row_of(&rows, " films/  1.0 GB  2 found inside ").is_some());
        assert!(row_of(&rows, " file-0 ").is_none());
        assert_eq!(tank.poses(AREA, None, Entry::now()).len(), ANIMALS);
        let before = tank.swimmers[61].phase;
        tank.swim(AREA, None, Entry::now());
        assert!((tank.swimmers[61].phase - before).abs() > 0.001);

        tank.search(None);
        assert!(tank.found().is_none());
        assert_eq!(tank.rows().count(), 62);
        let rows = picture(&tank, AREA, None, Colors::All);
        assert!(row_of(&rows, " x.mp4 ").is_none() && row_of(&rows, " file-0 ").is_some());
    }

    #[test]
    fn the_sound_of_the_sonar_spreads_in_dark_water() {
        let mut tank = with_films();
        let size = (120.0, 40.0);
        let (near, far) = ((60.0, 3.0), (100.0, 20.0));
        let loud = |tank: &Tank, (x, y)| tank.sound(x, y, size) > 0.0;
        let step = |tank: &mut Tank, seconds: u8| {
            for _ in 0..seconds {
                tank.time += 0.1;
            }
        };
        step(&mut tank, 2);
        assert!(loud(&tank, near) && !loud(&tank, far));
        step(&mut tank, 14);
        assert!(!loud(&tank, near) && loud(&tank, far));
        step(&mut tank, 22);
        assert!(loud(&tank, near), "it starts again");

        let is_dark = |tank: &Tank, selected| {
            let mut buffer = Buffer::empty(AREA);
            tank.draw(AREA, &mut buffer, selected, Colors::All, Entry::now());
            matches!(buffer[(20, 25)].bg, Color::Rgb(_, green, _) if green < 45)
        };
        assert!(is_dark(&tank, None) && is_dark(&tank, Some(0)));
        tank.search(Search::parse("nothing", Entry::now()));
        assert!(is_dark(&tank, None), "also without an animal in front");
        tank.search(None);
        assert!(!is_dark(&tank, None));
    }

    #[test]
    fn the_sonar_finds_more_than_there_are_animals() {
        let mut tank = with_films();
        tank.search(Search::parse("file", Entry::now()));

        assert_eq!(tank.found().unwrap().count, 60);
        let animals: Vec<_> = tank.animals(ANIMALS, None).map(|it| it.0).collect();
        assert_eq!(animals, (1..=ANIMALS).collect::<Vec<_>>());
        let animals: Vec<_> = tank.animals(9, Some(0)).map(|it| it.0).collect();
        assert_eq!(animals, [1, 2, 3, 4, 5, 6, 7, 8, 9, 0]);
    }

    #[test]
    fn draws_in_small_and_large_windows() {
        let tank = tank(&[
            ("whale", 900 * GB, 0),
            ("bones", 900 * GB, 900),
            ("x/", 9, 9),
        ]);
        for (width, height) in [(50, 14), (400, 14), (50, 100), (300, 90)] {
            let area = Rect::new(0, 0, width, height);
            assert!(fits(area));
            for selected in [None, Some(0), Some(1)] {
                let rows = picture(&tank, area, selected, Colors::All);
                assert_eq!(rows.len(), usize::from(height));
            }
        }
        assert!(!fits(Rect::new(0, 0, 49, 14)) && !fits(Rect::new(0, 0, 50, 13)));
    }
}
