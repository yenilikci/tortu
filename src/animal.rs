//! The animals of the aquarium, drawn from formulas instead of fixed pictures,
//! so that they can have any size, bend while they swim and turn around.
//!
//! An animal has its own coordinates: `u` goes from -0.5 at the tail to 0.5 at
//! the nose, and `v` goes down, in the same scale.

use std::f32::consts::PI;

use crate::{
    canvas::{Canvas, Rgb, darken, lighten, mix},
    noise::{hash, share},
    scan::Entry,
};

pub(crate) const GIGABYTE: u64 = 1_000_000_000;
const BONE: Rgb = [226.0, 222.0, 200.0];
const EYE: Rgb = [250.0, 250.0, 245.0];
const PUPIL: Rgb = [8.0, 10.0, 18.0];

/// The kind of animal for an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Species {
    /// Pictures.
    Angelfish,
    /// Films and music.
    Tang,
    /// Archives, which grow when they are opened.
    Pufferfish,
    /// Source code.
    Tetra,
    /// Documents.
    Clownfish,
    /// Every other file.
    Goldfish,
    /// Files of 1 GB or more.
    Shark,
    /// Files of 10 GB or more.
    Whale,
    /// Folders, which carry what is inside.
    Turtle,
    /// Files that nobody changed for a year.
    Skeleton,
    /// Folders that nobody changed for a year.
    OldTurtle,
}

impl Species {
    pub(crate) fn of(entry: &Entry, is_old: bool) -> Self {
        match (entry.is_dir, is_old) {
            (true, false) => return Self::Turtle,
            (true, true) => return Self::OldTurtle,
            (false, true) => return Self::Skeleton,
            (false, false) => {}
        }
        if entry.bytes >= 10 * GIGABYTE {
            return Self::Whale;
        }
        if entry.bytes >= GIGABYTE {
            return Self::Shark;
        }
        let name = entry.name.to_string_lossy().to_lowercase();
        match name.rsplit_once('.').map_or("", |(_, extension)| extension) {
            "gif" | "heic" | "jpeg" | "jpg" | "png" | "raw" | "svg" | "webp" => Self::Angelfish,
            "avi" | "flac" | "m4a" | "mkv" | "mov" | "mp3" | "mp4" | "wav" => Self::Tang,
            "7z" | "dmg" | "gz" | "iso" | "pkg" | "rar" | "tar" | "zip" => Self::Pufferfish,
            "c" | "go" | "html" | "js" | "json" | "py" | "rs" | "sh" | "ts" => Self::Tetra,
            "csv" | "doc" | "docx" | "md" | "pdf" | "pptx" | "txt" | "xlsx" => Self::Clownfish,
            _ => Self::Goldfish,
        }
    }

    /// What the animal means.
    pub(crate) fn meaning(self) -> &'static str {
        match self {
            Self::Angelfish => "angelfish: a picture",
            Self::Tang => "tang: film or music",
            Self::Pufferfish => "pufferfish: an archive",
            Self::Tetra => "tetra: code",
            Self::Clownfish => "clownfish: a document",
            Self::Goldfish => "goldfish: another file",
            Self::Shark => "shark: 1 GB or more",
            Self::Whale => "whale: 10 GB or more",
            Self::Turtle => "turtle: a folder",
            Self::Skeleton => "bones: untouched for a year",
            Self::OldTurtle => "gray turtle: a folder, untouched for a year",
        }
    }

    /// Half of the height, as a share of the length.
    pub(crate) fn half_height(self) -> f32 {
        match self {
            Self::Turtle | Self::OldTurtle => 0.3,
            Self::Skeleton => 0.2,
            _ => {
                let look = self.look();
                look.height + look.dorsal.height.max(look.ventral.height)
            }
        }
    }

    fn look(self) -> Look {
        let fish = Look::default();
        match self {
            Self::Angelfish => Look {
                back: [250.0, 196.0, 60.0],
                side: [255.0, 232.0, 150.0],
                belly: [255.0, 250.0, 225.0],
                fin: [250.0, 180.0, 70.0],
                height: 0.25,
                front: 1.1,
                dorsal: Fin::new(-0.3, 0.22, 0.2),
                ventral: Fin::new(-0.3, 0.16, 0.2),
                tail: 0.15,
                fork: 0.3,
                pattern: Pattern::Bars,
                blunt: 0.7,
            },
            Self::Tang => Look {
                back: [24.0, 60.0, 190.0],
                side: [46.0, 110.0, 246.0],
                belly: [80.0, 160.0, 255.0],
                fin: [255.0, 214.0, 40.0],
                height: 0.2,
                dorsal: Fin::new(-0.24, 0.24, 0.06),
                ventral: Fin::new(-0.24, 0.1, 0.05),
                pattern: Pattern::Swoosh,
                ..fish
            },
            Self::Pufferfish => Look {
                back: [186.0, 134.0, 60.0],
                side: [240.0, 204.0, 110.0],
                belly: [255.0, 250.0, 230.0],
                fin: [230.0, 160.0, 70.0],
                height: 0.29,
                blunt: 0.45,
                dorsal: Fin::new(-0.2, -0.05, 0.07),
                ventral: Fin::new(-0.2, -0.08, 0.05),
                tail: 0.09,
                fork: 0.0,
                pattern: Pattern::Spots,
                ..fish
            },
            Self::Tetra => Look {
                back: [40.0, 80.0, 110.0],
                side: [90.0, 170.0, 190.0],
                belly: [214.0, 232.0, 236.0],
                fin: [170.0, 215.0, 220.0],
                height: 0.13,
                pattern: Pattern::Neon,
                ..fish
            },
            Self::Clownfish => Look {
                back: [226.0, 84.0, 16.0],
                side: [255.0, 122.0, 30.0],
                belly: [255.0, 160.0, 70.0],
                fin: [255.0, 130.0, 30.0],
                height: 0.18,
                dorsal: Fin::new(-0.22, 0.2, 0.07),
                tail: 0.13,
                fork: 0.0,
                pattern: Pattern::Bands,
                ..fish
            },
            Self::Shark => Look {
                back: [84.0, 104.0, 124.0],
                side: [134.0, 156.0, 174.0],
                belly: [236.0, 242.0, 246.0],
                fin: [92.0, 112.0, 132.0],
                height: 0.105,
                front: 1.0,
                dorsal: Fin::new(-0.06, 0.13, 0.13),
                ventral: Fin::new(0.02, 0.2, 0.09),
                tail: 0.17,
                fork: 1.0,
                pattern: Pattern::Gills,
                ..fish
            },
            Self::Whale => Look {
                back: [66.0, 108.0, 160.0],
                side: [104.0, 150.0, 200.0],
                belly: [228.0, 238.0, 246.0],
                fin: [58.0, 98.0, 150.0],
                height: 0.165,
                front: 1.35,
                blunt: 0.42,
                dorsal: Fin::new(-0.2, -0.1, 0.035),
                ventral: Fin::new(0.05, 0.2, 0.05),
                tail: 0.14,
                fork: 0.8,
                pattern: Pattern::Grooves,
            },
            _ => fish,
        }
    }
}

struct Fin {
    /// From tail to nose.
    start: f32,
    end: f32,
    height: f32,
}

impl Fin {
    const fn new(start: f32, end: f32, height: f32) -> Self {
        Self { start, end, height }
    }

    /// The height at `u`. The highest point is behind the middle.
    fn at(&self, u: f32) -> f32 {
        let place = (u - self.start) / (self.end - self.start);
        if (0.0..1.0).contains(&place) {
            self.height * (PI * place.powf(0.65)).sin()
        } else {
            0.0
        }
    }
}

#[derive(Clone, Copy)]
enum Pattern {
    Scales,
    Bars,
    Swoosh,
    Spots,
    Neon,
    Bands,
    Gills,
    Grooves,
}

/// What makes one fish different from another.
struct Look {
    back: Rgb,
    side: Rgb,
    belly: Rgb,
    fin: Rgb,
    height: f32,
    /// Larger numbers move the thickest part to the nose.
    front: f32,
    /// Smaller numbers make a rounder head.
    blunt: f32,
    dorsal: Fin,
    ventral: Fin,
    /// How wide the tail opens, and how deep it is cut.
    tail: f32,
    fork: f32,
    pattern: Pattern,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            back: [214.0, 70.0, 24.0],
            side: [255.0, 140.0, 40.0],
            belly: [255.0, 214.0, 130.0],
            fin: [255.0, 110.0, 50.0],
            height: 0.17,
            front: 1.15,
            blunt: 0.7,
            dorsal: Fin::new(-0.18, 0.16, 0.08),
            ventral: Fin::new(-0.16, 0.02, 0.06),
            tail: 0.17,
            fork: 0.7,
            pattern: Pattern::Scales,
        }
    }
}

impl Look {
    /// Half of the thickness of the body at `u`.
    fn body(&self, u: f32) -> f32 {
        let place = (u + 0.28) / 0.78;
        if !(0.0..1.0).contains(&place) {
            return 0.0;
        }
        let curve = (PI * place.powf(self.front)).sin().max(0.0);
        self.height * curve.powf(self.blunt).max(0.2 * (1.0 - place))
    }

    fn color(&self, u: f32, v: f32, phase: f32) -> Option<Rgb> {
        let body = self.body(u);
        if v.abs() < body {
            return Some(self.skin(u, v, v / body, phase));
        }
        let fin = if v < 0.0 { &self.dorsal } else { &self.ventral };
        let height = fin.at(u);
        if body > 0.0 && height > 0.0 && v.abs() < body + height {
            let ray = 0.12 + 0.12 * (u * 90.0 + v * 30.0).sin();
            return Some(darken(self.fin, ray));
        }
        // The tail beats towards the viewer, so it looks shorter and longer.
        let place = (-0.24 - u) / (0.22 + 0.04 * phase.sin());
        let wide = 0.03 + self.tail * place;
        let cut = self.fork * self.tail * (place - 0.4).max(0.0) * 1.5;
        if (0.0..1.0).contains(&place) && v.abs() < wide && v.abs() >= cut {
            let ray = 0.15 + 0.15 * (v * 110.0).sin();
            return Some(darken(mix(self.side, self.fin, place * 3.0), ray));
        }
        None
    }

    /// The color of the body. `height` is -1 at the back and 1 at the belly.
    fn skin(&self, u: f32, v: f32, height: f32, phase: f32) -> Rgb {
        let base = if height < 0.0 {
            mix(self.side, self.back, -height * 1.3)
        } else {
            mix(self.side, self.belly, height * 1.4)
        };
        let dark = [26.0, 24.0, 34.0];
        let color = match self.pattern {
            Pattern::Scales => lighten(base, 0.1 * (u * 70.0).sin() * (v * 80.0).sin()),
            Pattern::Bars => {
                let bar = [0.3, 0.1, -0.13].iter().any(|at| (u - at).abs() < 0.03);
                if bar { dark } else { base }
            }
            Pattern::Swoosh => {
                let line = -0.03 + 0.09 * (u * 9.0).cos();
                let is_dark = u < 0.2 && (v - line).abs() < 0.035;
                if is_dark { [12.0, 18.0, 70.0] } else { base }
            }
            Pattern::Spots => {
                let spot = (u * 34.0).sin() * (v * 40.0 + u * 11.0).sin();
                if spot > 0.45 && height < 0.35 {
                    darken(base, 0.55)
                } else {
                    base
                }
            }
            Pattern::Neon => {
                if (-0.5..0.0).contains(&height) {
                    [60.0, 240.0, 255.0]
                } else if height >= 0.0 && u < 0.08 {
                    [240.0, 50.0, 60.0]
                } else {
                    base
                }
            }
            Pattern::Bands => {
                let near = |at: f32| (u - at - 0.02 * (height * 2.0).cos()).abs();
                let distance = near(0.24).min(near(-0.01)).min(near(-0.23));
                match distance {
                    ..0.032 => [250.0, 250.0, 250.0],
                    ..0.046 => dark,
                    _ => base,
                }
            }
            Pattern::Gills => {
                let is_gill = (0.19..0.27).contains(&u) && (u * 110.0).sin() > 0.55;
                let is_smile = u > 0.33 && (0.45..0.62).contains(&height);
                match height {
                    _ if (is_gill && height.abs() < 0.6) || is_smile => darken(base, 0.55),
                    0.25.. => self.belly,
                    _ => base,
                }
            }
            Pattern::Grooves => {
                let is_groove = height > 0.3 && u > -0.05 && (v * 260.0).sin() > 0.3;
                if is_groove { darken(base, 0.25) } else { base }
            }
        };
        // The edge of the gills, and the mouth.
        let is_gill = (u - 0.22 + height * height * 0.05).abs() < 0.013;
        let is_mouth = u > 0.44 && (0.1..0.45).contains(&height);
        let color = if is_gill || is_mouth {
            darken(color, 0.3)
        } else {
            color
        };
        // A fin on the side, which rows slowly.
        let (across, down) = (u - 0.08, v - self.height * 0.35);
        let along = across + down * (0.8 + 0.5 * phase.sin());
        let fin = (along / 0.075).powi(2) + (down / (self.height * 0.32)).powi(2);
        let color = if fin < 1.0 {
            darken(self.fin, 0.12)
        } else {
            color
        };
        // Light from above, and a dark edge below.
        match height {
            ..-0.55 => lighten(color, 0.16),
            0.8.. => darken(color, 0.22),
            _ => color,
        }
    }

    fn symbol(&self, u: f32, height: f32) -> Option<char> {
        if height.abs() > 0.8 || u > 0.27 {
            return None;
        }
        match self.pattern {
            Pattern::Scales | Pattern::Bands | Pattern::Swoosh => Some(')'),
            Pattern::Spots => Some('\''),
            Pattern::Grooves if height > 0.3 => Some('='),
            Pattern::Neon | Pattern::Bars => Some(':'),
            Pattern::Gills | Pattern::Grooves => None,
        }
    }
}

/// How and where an animal is drawn.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pose {
    /// The middle, in columns and rows.
    pub(crate) x: f32,
    pub(crate) y: f32,
    /// In columns.
    pub(crate) length: f32,
    /// 1 looks right, -1 looks left, and between them the animal turns.
    pub(crate) facing: f32,
    /// How far the beat of the tail is.
    pub(crate) phase: f32,
    /// How fat it is. 1 is normal.
    pub(crate) girth: f32,
}

impl Pose {
    /// Half of the height in rows, for an animal of this kind.
    pub(crate) fn high(&self, species: Species) -> f32 {
        self.length * self.girth * species.half_height() / 2.0
    }

    /// Changes a position on the canvas to the coordinates of the animal.
    fn locate(&self, x: f32, y: f32) -> (f32, f32) {
        // Seen from the front, a fish is still a little wide.
        let wide = self.facing.abs().max(0.3).copysign(self.facing);
        let u = (x - self.x) / (self.length * wide);
        // A row is as high as two columns are wide.
        let v = (y - self.y) * 2.0 / (self.length * self.girth);
        // The body bends, and the tail more than the head.
        let bend = 0.03 * (self.phase + u * 6.0).sin() * (0.5 - u);
        (u, v + bend)
    }
}

/// Draws an animal. `tint` changes each color, for example for the depth.
pub(crate) fn draw(canvas: &mut Canvas, species: Species, pose: &Pose, tint: impl Fn(Rgb) -> Rgb) {
    let wide = pose.length * 0.52 + 1.0;
    let high = pose.high(species) + pose.length * 0.02 + 0.5;
    let (x, y) = (pose.x - wide..pose.x + wide, pose.y - high..pose.y + high);
    let look = species.look();
    let color = |u: f32, v: f32| match species {
        Species::Turtle | Species::OldTurtle => turtle(u, v, pose, species == Species::OldTurtle),
        Species::Skeleton => skeleton(u, v, pose.length),
        _ => {
            let at = (0.36, -look.height * 0.3);
            eye(u, v, at, pose.length).or_else(|| look.color(u, v, pose.phase))
        }
    };
    canvas.draw(x.clone(), y.clone(), |x, y| {
        let (u, v) = pose.locate(x, y);
        color(u, v).map(&tint)
    });
    canvas.texture(x, y, |x, y| {
        let (u, v) = pose.locate(x, y);
        let body = look.body(u);
        let symbol = match species {
            Species::Turtle | Species::OldTurtle | Species::Skeleton => None,
            _ if v.abs() < body => look.symbol(u, v / body),
            _ => None,
        }?;
        Some(if symbol == ')' && pose.facing < 0.0 {
            '('
        } else {
            symbol
        })
    });
}

/// An eye with a pupil. A small animal has room for the pupil only.
fn eye(u: f32, v: f32, at: (f32, f32), length: f32) -> Option<Rgb> {
    // A pixel is half a column wide, but as high as a whole column.
    let distance = (u - at.0).hypot((v - at.1) * 0.8) * length;
    let size = (length * 0.03).max(0.45);
    match distance {
        _ if distance < size * 0.62 => Some(PUPIL),
        _ if distance < size && length > 9.0 => Some(EYE),
        _ => None,
    }
}

fn is_in_oval(u: f32, v: f32, middle: (f32, f32), size: (f32, f32)) -> bool {
    ((u - middle.0) / size.0).powi(2) + ((v - middle.1) / size.1).powi(2) < 1.0
}

/// A flipper that starts at `at` and points down and back by `angle`.
fn is_in_flipper(u: f32, v: f32, at: (f32, f32), size: (f32, f32), angle: f32) -> bool {
    let (sin, cos) = angle.sin_cos();
    let (x, y) = (u - at.0, v - at.1);
    let (along, across) = (y * sin - x * cos, x * sin + y * cos);
    is_in_oval(along, across, (size.0, 0.0), size)
}

fn turtle(u: f32, v: f32, pose: &Pose, is_old: bool) -> Option<Rgb> {
    let (skin, shell, line, rim) = if is_old {
        (
            [132.0, 140.0, 128.0],
            [150.0, 158.0, 146.0],
            [96.0, 110.0, 92.0],
            [190.0, 192.0, 178.0],
        )
    } else {
        (
            [110.0, 178.0, 96.0],
            [142.0, 104.0, 48.0],
            [82.0, 56.0, 26.0],
            [224.0, 190.0, 110.0],
        )
    };
    let beat = pose.phase.sin();
    if let Some(color) = eye(u, v, (0.4, -0.055), pose.length) {
        return Some(color);
    }
    // The flippers on this side are in front of the shell.
    let front = is_in_flipper(u, v, (0.17, 0.05), (0.13, 0.035), 0.95 + 0.55 * beat);
    let back = is_in_flipper(u, v, (-0.26, 0.05), (0.08, 0.03), 0.5 - 0.35 * beat);
    if front || back {
        let is_patch = (u * 80.0).sin() * (v * 95.0).sin() > 0.35;
        return Some(darken(skin, if is_patch { 0.3 } else { 0.05 }));
    }
    let half = if v < 0.05 { 0.27 } else { 0.05 };
    if is_in_oval(u, v, (-0.05, 0.05), (0.32, half)) {
        if v > 0.035 {
            return Some(rim);
        }
        // Rows of plates, each next to the gap between two others.
        let row = ((v + 0.3) * 11.0).floor();
        let across = (u * 8.0 + row * 0.5).rem_euclid(1.0);
        let down = ((v + 0.3) * 11.0).rem_euclid(1.0);
        let light = lighten(shell, (-v * 1.5).max(0.0));
        return Some(if across < 0.16 || down < 0.2 {
            line
        } else {
            light
        });
    }
    let neck = is_in_oval(u, v, (0.27, 0.0), (0.12, 0.045));
    if neck || is_in_oval(u, v, (0.39, -0.03), (0.095, 0.075)) {
        return Some(if v > 0.0 { lighten(skin, 0.25) } else { skin });
    }
    is_in_oval(u, v, (-0.4, 0.06), (0.06, 0.02)).then_some(skin)
}

fn skeleton(u: f32, v: f32, length: f32) -> Option<Rgb> {
    if is_in_oval(u, v, (0.36, -0.02), (0.045, 0.05)) {
        return Some(PUPIL);
    }
    let is_mouth = u > 0.4 && (0.025..0.055).contains(&v);
    if is_in_oval(u, v, (0.34, 0.0), (0.16, 0.13)) && !is_mouth {
        return Some(lighten(BONE, (-v * 2.0).max(0.0)));
    }
    // A bone is at least one pixel thick.
    let thin = (0.55 / length).max(0.016);
    let is_spine = (-0.3..0.2).contains(&u) && v.abs() < thin;
    let step = (u + v.abs() * 0.35 + 0.3).rem_euclid(0.078);
    let long = 0.19 * (PI * (u + 0.3) / 0.52).sin();
    let is_rib = (-0.24..0.19).contains(&u) && step < thin.max(0.028) && v.abs() < long;
    let open = (-0.28 - u) * 0.75;
    let is_tail = (-0.48..-0.28).contains(&u)
        && ((v.abs() - open).abs() < thin * 1.2 || (v.abs() < thin && u > -0.4));
    (is_spine || is_rib || is_tail).then(|| darken(BONE, (v * 1.5).max(0.0)))
}

/// The length of an animal in columns. Ten times the size adds about the same
/// each time, so that a disk full of small files still shows its large ones.
pub(crate) fn length(entry: &Entry) -> f32 {
    let digits = f32::from(u16::try_from((entry.bytes / 1000).max(1).ilog2()).unwrap_or_default());
    // 1 kB is 0, 1 MB about 10, 1 GB about 20 and 1 TB about 30.
    let small = if entry.is_dir { 7.0 } else { 4.5 };
    small + digits * 0.3 + (digits / 10.0).powi(3) * 2.3 + share(hash(&entry.name))
}

#[cfg(test)]
mod tests {
    use ratatui::{buffer::Buffer, layout::Rect};

    use super::*;
    use crate::theme::Colors;

    const AREA: Rect = Rect::new(0, 0, 60, 30);

    /// Draws one animal in the middle of an empty canvas, without colors.
    fn picture(species: Species, length: f32, facing: f32) -> Vec<String> {
        let mut canvas = Canvas::new(AREA.width, AREA.height, |_, _| [0.0; 3]);
        draw(&mut canvas, species, &pose(length, facing), |color| color);
        rows(&canvas, Colors::None)
    }

    /// In the middle of the canvas.
    fn pose(length: f32, facing: f32) -> Pose {
        Pose {
            x: 30.0,
            y: 15.0,
            length,
            facing,
            phase: 0.0,
            girth: 1.0,
        }
    }

    fn rows(canvas: &Canvas, colors: Colors) -> Vec<String> {
        let mut buffer = Buffer::empty(AREA);
        canvas.show(AREA, &mut buffer, colors);
        let rows = buffer.content.chunks(AREA.width.into());
        rows.map(|row| row.iter().map(ratatui::buffer::Cell::symbol).collect())
            .collect()
    }

    /// The first and the last column that an animal covers.
    fn extent(picture: &[String]) -> (usize, usize) {
        let rows = || picture.iter().filter(|row| !row.trim().is_empty());
        let first = rows().map(|row| row.len() - row.trim_start().len()).min();
        let last = rows().map(|row| row.trim_end().len()).max();
        (first.unwrap(), last.unwrap())
    }

    fn species(name: &str, bytes: u64, is_old: bool) -> Species {
        Species::of(&Entry::example(name, bytes, 0), is_old)
    }

    #[test]
    fn every_kind_of_entry_has_its_own_animal() {
        let entries = [
            ("a.JPG", 1, false, Species::Angelfish),
            ("a.mp4", 1, false, Species::Tang),
            ("a.tar", 1, false, Species::Pufferfish),
            ("a.rs", 1, false, Species::Tetra),
            ("a.pdf", 1, false, Species::Clownfish),
            ("Makefile", 1, false, Species::Goldfish),
            ("a.rs", GIGABYTE, false, Species::Shark),
            ("a.rs", 10 * GIGABYTE, false, Species::Whale),
            ("a.rs/", 10 * GIGABYTE, false, Species::Turtle),
            ("a.rs", 10 * GIGABYTE, true, Species::Skeleton),
            ("a.rs/", 1, true, Species::OldTurtle),
        ];
        let mut meanings = Vec::new();
        for (name, bytes, is_old, expected) in entries {
            assert_eq!(species(name, bytes, is_old), expected, "{name}");
            for length in [4.0, 12.0, 40.0] {
                let (first, last) = extent(&picture(expected, length, 1.0));
                assert!(first < last, "{expected:?} of {length} is not there");
            }
            meanings.push(expected.meaning());
        }
        meanings.sort_unstable();
        meanings.dedup();
        assert_eq!(meanings.len(), entries.len());
    }

    #[test]
    fn an_animal_can_turn_around() {
        let (left, right) = (
            picture(Species::Shark, 40.0, -1.0),
            picture(Species::Shark, 40.0, 1.0),
        );
        let mirrored: Vec<String> = right
            .iter()
            .map(|row| row.chars().rev().collect())
            .collect();
        assert_eq!(left, mirrored);

        let (first, last) = extent(&picture(Species::Shark, 40.0, 0.0));
        assert!(last - first < 20, "from the front, it is narrow");
    }

    #[test]
    fn scales_open_to_the_tail() {
        let has = |facing, symbol| {
            let mut canvas = Canvas::new(60, 30, |_, _| [0.0; 3]);
            draw(
                &mut canvas,
                Species::Goldfish,
                &pose(40.0, facing),
                |color| color,
            );
            let picture = rows(&canvas, Colors::All);
            picture.iter().any(|row| row.contains(symbol))
        };
        assert!(has(1.0, ")") && !has(1.0, "("));
        assert!(has(-1.0, "(") && !has(-1.0, ")"));
    }

    #[test]
    fn a_fat_animal_is_higher_and_not_longer() {
        let covers = |girth| {
            let mut canvas = Canvas::new(60, 30, |_, _| [0.0; 3]);
            let pose = Pose {
                girth,
                ..pose(30.0, 1.0)
            };
            draw(&mut canvas, Species::Turtle, &pose, |color| color);
            let picture = rows(&canvas, Colors::None);
            let high = picture.iter().filter(|row| !row.trim().is_empty());
            (extent(&picture), high.count())
        };
        let (normal, fat) = (covers(1.0), covers(1.7));
        assert_eq!(normal.0, fat.0);
        assert!(fat.1 > normal.1 + 2, "{normal:?} {fat:?}");
    }

    #[test]
    fn a_larger_file_is_a_longer_animal() {
        let of = |bytes| length(&Entry::example("a", bytes, 0));
        for power in 4..12 {
            assert!(of(10_u64.pow(power + 1)) > of(10_u64.pow(power)));
        }
        assert!(of(0) > 0.0);
    }
}
