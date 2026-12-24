//! The place where the animals live: water with rays of light, hills far away,
//! and a floor with rocks, corals and plants. It has no meaning of its own.

use std::f32::consts::{PI, TAU};

use crate::{
    canvas::{Canvas, Rgb, darken, lighten, mix},
    noise::{hash, share},
    theme::Colors,
};

/// The row of the waves.
pub(crate) const SURFACE: f32 = 1.0;

/// The colors of the water, from the surface to the floor.
const WATER: [Rgb; 4] = [
    [74.0, 190.0, 214.0],
    [22.0, 118.0, 178.0],
    [10.0, 62.0, 124.0],
    [5.0, 28.0, 70.0],
];

/// The first row of the sand.
pub(crate) fn floor(rows: f32) -> f32 {
    rows - (rows * 0.09).clamp(1.5, 5.0)
}

/// How large things are, so that they fit a small and fill a large window.
pub(crate) fn scale(rows: f32) -> f32 {
    (rows / 40.0).clamp(0.6, 1.5)
}

/// The color of still water. `depth` is 0 at the surface and 1 at the floor.
pub(crate) fn water(depth: f32) -> Rgb {
    let [top, upper, lower, bottom] = WATER;
    match depth {
        ..0.3 => mix(top, upper, depth / 0.3),
        0.3..0.65 => mix(upper, lower, (depth - 0.3) / 0.35),
        _ => mix(lower, bottom, (depth - 0.65) / 0.35),
    }
}

/// The last picture of what only the light changes. The light moves in few
/// steps, so most of the time there is no need to paint it again.
#[derive(Debug, Default)]
pub(crate) struct Scenery {
    still: Option<Canvas>,
    /// The window, the light and the colors of the picture.
    of: (u16, u16, f32, Option<Colors>),
}

impl Scenery {
    /// Makes a canvas with the water and everything that does not live in it.
    pub(crate) fn paint(&mut self, columns: u16, rows: u16, time: f32, colors: Colors) -> Canvas {
        let light = (time * 3.0).floor() / 3.0;
        let of = (columns, rows, light, Some(colors));
        let still = self.still.take().filter(|_| self.of == of);
        let still = still.unwrap_or_else(|| paint_still(columns, rows, light, colors));
        let mut canvas = still.clone();
        (self.still, self.of) = (Some(still), of);
        paint_moving(&mut canvas, time, colors);
        canvas
    }
}

fn paint_still(columns: u16, rows: u16, light: f32, colors: Colors) -> Canvas {
    let (width, height) = (f32::from(columns), f32::from(rows));
    let mut canvas = Canvas::new(columns, rows, |x, y| background(x, y, height, light));
    let (size, ground) = (scale(height), floor(height));
    if colors == Colors::None {
        // Without colors, plants and rocks look too much like the animals.
        return canvas;
    }
    for (at, wide, high) in [(0.17, 9.0, 3.2), (0.7, 12.0, 4.2), (0.78, 7.0, 2.4)] {
        rock(
            &mut canvas,
            at * width,
            (wide * size, high * size),
            ground + 0.6,
        );
    }
    let pink = [255.0, 104.0, 132.0];
    let orange = [255.0, 150.0, 64.0];
    for (at, long, color) in [(0.235, 2.6, pink), (0.655, 3.4, orange), (0.83, 2.4, pink)] {
        let root = (at * width, ground + 0.6);
        branch(&mut canvas, root, -PI / 2.0, long * size, 4, color);
    }
    sponge(&mut canvas, 0.4 * width, ground + 0.6, size);
    sand(&mut canvas, ground, light);
    brain_coral(&mut canvas, 0.52 * width, ground + 0.7, size);
    starfish(&mut canvas, 0.46 * width, ground + 1.0, size);
    canvas
}

fn paint_moving(canvas: &mut Canvas, time: f32, colors: Colors) {
    let (width, height) = (canvas.columns(), canvas.rows());
    let (size, ground) = (scale(height), floor(height));
    if colors == Colors::None {
        bubbles(canvas, ground, time);
        return;
    }
    for (index, (at, high)) in [
        (0.03, 0.62),
        (0.075, 0.44),
        (0.11, 0.7),
        (0.9, 0.5),
        (0.94, 0.74),
        (0.975, 0.4),
    ]
    .into_iter()
    .enumerate()
    {
        kelp(canvas, at * width, high * height, hash(&index), time);
    }
    for at in [0.3, 0.6, 0.87] {
        anemone(canvas, at * width, ground + 0.9, size, time);
    }
    bubbles(canvas, ground, time);
}

fn background(x: f32, y: f32, rows: f32, time: f32) -> Rgb {
    let wave = 0.55 + 0.25 * (x * 0.21 + time * 1.3).sin() + 0.15 * (x * 0.47 - time * 0.9).sin();
    if y < wave {
        return [206.0, 236.0, 244.0];
    }
    let depth = (y - SURFACE).max(0.0) / (floor(rows) - SURFACE);
    let mut color = water(depth);

    // Hills far away, the first one almost as blue as the water.
    let far = 0.7 - 0.09 * (x * 0.045 + 0.6).sin() - 0.05 * (x * 0.11).sin();
    let near = 0.86 - 0.08 * (x * 0.06 + 3.4).sin() - 0.035 * (x * 0.19 + 1.0).sin();
    if depth > near {
        color = mix(color, [4.0, 24.0, 52.0], 0.75);
    } else if depth > far {
        color = mix(color, [6.0, 40.0, 84.0], 0.5);
    }

    // Rays of light, which move with the waves and get weaker.
    let across = x + y * 0.9;
    let ray = (across * 0.13 + time * 0.11).sin()
        + (across * 0.057 - time * 0.07).sin()
        + 0.5 * (across * 0.31 + time * 0.17).sin();
    let weak = (1.0 - depth).max(0.0).powf(1.4);
    color = mix(
        color,
        [190.0, 244.0, 236.0],
        (ray - 0.4).max(0.0) * 0.17 * weak,
    );

    // The light under the waves.
    let shine = 1.0 - (y - wave) / 1.3;
    mix(color, [226.0, 252.0, 250.0], shine * 0.75)
}

fn sand(canvas: &mut Canvas, ground: f32, time: f32) {
    let (columns, rows) = (canvas.columns(), canvas.rows());
    let top = |x: f32| ground + 0.45 * (x * 0.08).sin() + 0.25 * (x * 0.21 + 1.0).sin();
    canvas.draw(0.0..columns, ground - 1.0..rows, |x, y| {
        let down = y - top(x);
        if down < 0.0 {
            return None;
        }
        let ripple = (x * 0.5 + y * 2.6 + (x * 0.13).sin() * 3.0).sin();
        let light = (x * 0.33 + time * 0.5).sin() * (x * 0.19 - y * 1.7 - time * 0.4).sin();
        let color = mix([204.0, 182.0, 132.0], [122.0, 106.0, 92.0], down / 4.5);
        let color = lighten(color, 0.05 * ripple + 0.16 * light.max(0.0));
        Some(if down < 0.5 {
            lighten(color, 0.16)
        } else {
            color
        })
    });
    canvas.texture(0.0..columns, ground..rows, |x, y| {
        match share(hash(&(x.to_bits(), y.to_bits()))) {
            ..0.1 => Some('.'),
            0.1..0.16 => Some(','),
            0.16..0.19 => Some('°'),
            _ => None,
        }
    });
}

fn rock(canvas: &mut Canvas, x: f32, (wide, high): (f32, f32), ground: f32) {
    canvas.draw(x - wide..x + wide, ground - high..ground, |column, row| {
        let (across, up) = ((column - x) / wide, (ground - row) / high);
        let bumps = 0.09 * (across * 9.0 + x).sin() + 0.05 * (across * 23.0).sin();
        let distance = across.hypot(up) + bumps;
        if distance > 0.92 {
            return None;
        }
        let grain = share(hash(&(column.to_bits(), row.to_bits())));
        let light = up * 0.5 - across * 0.35 + grain * 0.16;
        let stone = mix([34.0, 44.0, 62.0], [126.0, 136.0, 142.0], light);
        let moss = distance > 0.72 && up > 0.35 && grain > 0.3;
        Some(if moss {
            mix(stone, [70.0, 142.0, 86.0], 0.6)
        } else {
            stone
        })
    });
}

/// Draws a line with round ends, brighter on the left.
fn line(canvas: &mut Canvas, from: (f32, f32), to: (f32, f32), radius: f32, color: Rgb) {
    let (x, y) = (from.0.min(to.0) - radius, from.1.min(to.1) - radius);
    let (right, bottom) = (from.0.max(to.0) + radius, from.1.max(to.1) + radius);
    // A row is as high as two columns are wide.
    let (along, down) = (to.0 - from.0, (to.1 - from.1) * 2.0);
    let square = (along * along + down * down).max(0.01);
    canvas.draw(x..right, y..bottom, |x, y| {
        let (a, b) = (x - from.0, (y - from.1) * 2.0);
        let place = ((a * along + b * down) / square).clamp(0.0, 1.0);
        let (a, b) = (a - along * place, b - down * place);
        (a.hypot(b) < radius).then(|| darken(color, 0.12 + 0.3 * a / radius))
    });
}

/// A coral that divides into two branches again and again.
fn branch(canvas: &mut Canvas, from: (f32, f32), angle: f32, long: f32, count: u8, color: Rgb) {
    let to = (
        from.0 + angle.cos() * long,
        from.1 + angle.sin() * long / 2.0,
    );
    let radius = 0.3 + 0.13 * f32::from(count);
    line(
        canvas,
        from,
        to,
        radius,
        darken(color, 0.09 * f32::from(count)),
    );
    if count > 0 {
        let turn = 0.42 + 0.05 * f32::from(count);
        branch(canvas, to, angle - turn, long * 0.84, count - 1, color);
        branch(
            canvas,
            to,
            angle + turn * 0.8,
            long * 0.76,
            count - 1,
            color,
        );
    }
}

fn sponge(canvas: &mut Canvas, x: f32, ground: f32, size: f32) {
    let violet = [158.0, 98.0, 214.0];
    for (across, high) in [(-3.2, 2.2), (3.0, 2.8), (-1.2, 3.9), (1.2, 3.1)] {
        let (x, top) = (x + across * size, ground - high * size);
        let radius = 1.05 * size;
        line(
            canvas,
            (x, ground),
            (x + across * 0.15, top),
            radius,
            violet,
        );
        let mouth = (x + across * 0.15, top - 0.1);
        line(canvas, mouth, mouth, radius * 0.6, [52.0, 22.0, 84.0]);
    }
}

fn brain_coral(canvas: &mut Canvas, x: f32, ground: f32, size: f32) {
    let (wide, high) = (5.0 * size, 2.4 * size);
    canvas.draw(x - wide..x + wide, ground - high..ground, |column, row| {
        let (across, up) = ((column - x) / wide, (ground - row) / high);
        if across.hypot(up) > 1.0 {
            return None;
        }
        let groove = (across * 13.0 + (up * 9.0).sin() * 1.8).sin();
        let color = mix(
            [128.0, 82.0, 40.0],
            [232.0, 184.0, 92.0],
            up * 0.8 - across * 0.3 + 0.2,
        );
        Some(if groove > 0.25 {
            darken(color, 0.35)
        } else {
            color
        })
    });
}

fn anemone(canvas: &mut Canvas, x: f32, ground: f32, size: f32, time: f32) {
    let arms: [f32; 9] = [-4.0, 4.0, -3.0, 3.0, -2.0, 2.0, -1.0, 1.0, 0.0];
    for arm in arms {
        let sway = 0.5 * (time * 1.1 + arm * 0.7 + x).sin();
        let middle = (x + arm * 0.5 * size, ground - size);
        let tip = (
            x + (arm * 0.85 + sway) * size,
            ground - (2.5 - arm.abs() * 0.22) * size,
        );
        let color = [226.0, 92.0, 168.0];
        line(
            canvas,
            (x + arm * 0.3 * size, ground),
            middle,
            0.42,
            darken(color, 0.3),
        );
        line(canvas, middle, tip, 0.4, color);
        line(canvas, tip, tip, 0.45, [255.0, 226.0, 160.0]);
    }
}

fn starfish(canvas: &mut Canvas, x: f32, y: f32, size: f32) {
    let radius = 2.4 * size;
    canvas.draw(
        x - radius..x + radius,
        y - radius / 2.0..y + radius / 2.0,
        |column, row| {
            let (across, down) = (column - x, (row - y) * 2.0);
            let distance = across.hypot(down) / radius;
            let arm = 0.62 + 0.38 * (down.atan2(across) * 5.0 + PI / 2.0).cos();
            (distance < arm)
                .then(|| mix([255.0, 190.0, 110.0], [226.0, 84.0, 52.0], distance * 1.6))
        },
    );
}

/// A tall plant. The top follows the water more than the root.
fn kelp(canvas: &mut Canvas, x: f32, high: f32, seed: u64, time: f32) {
    let root = floor(canvas.rows()) + 0.8;
    let start = share(seed) * TAU;
    let wide = 2.1 * scale(canvas.rows());
    let stem = |up: f32| x + (up / high).powf(1.4) * 3.0 * (time * 0.55 + start - up * 0.16).sin();
    canvas.draw(x - 7.0..x + 7.0, root - high..root, |column, row| {
        let up = root - row;
        let across = column - stem(up);
        // Leaves grow in turn on the left and the right.
        let place = up / 1.7 + if across < 0.0 { 0.5 } else { 0.0 } - across.abs() * 0.22;
        let leaf = (place.rem_euclid(1.0) * PI).sin().powf(0.7) * wide * (1.1 - up / high * 0.6);
        let green = mix([10.0, 66.0, 58.0], [112.0, 172.0, 62.0], up / high);
        match across.abs() {
            ..0.3 => Some(darken(green, 0.3)),
            distance if distance < leaf => Some(lighten(green, 0.12 - 0.05 * across)),
            _ => None,
        }
    });
}

/// Bubbles rise from a few places on the floor and get larger.
fn bubbles(canvas: &mut Canvas, ground: f32, time: f32) {
    let columns = canvas.columns();
    for index in 0..18_u16 {
        let start = share(hash(&(index, "start")));
        let place = (time * (0.05 + 0.03 * start) + start * 7.0).fract();
        let from = [0.2, 0.43, 0.68, 0.81][usize::from(index % 4)] * columns;
        let y = ground - place * (ground - SURFACE);
        let x = from + start * 3.0 + (y * 0.7 + start * TAU).sin() * 0.9;
        let symbol = match place {
            ..0.25 => '.',
            0.25..0.6 => 'o',
            _ => 'O',
        };
        canvas.symbol(x, y, symbol, [206.0, 240.0, 250.0]);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::{buffer::Buffer, layout::Rect};

    use super::*;

    #[test]
    fn water_gets_darker_with_the_depth() {
        let light = |depth: f32| water(depth).iter().sum::<f32>();
        for step in 1..=20_u8 {
            let depth = f32::from(step) / 20.0;
            assert!(light(depth) < light(depth - 0.05), "at {depth}");
        }
    }

    #[test]
    fn paints_windows_of_every_size() {
        let mut scenery = Scenery::default();
        for (columns, rows) in [(1, 1), (50, 14), (80, 24), (300, 90)] {
            for colors in [Colors::All, Colors::None] {
                let canvas = scenery.paint(columns, rows, 12.5, colors);
                assert!((canvas.columns() - f32::from(columns)).abs() < 0.1);
                assert!(floor(canvas.rows()) < canvas.rows());
            }
        }
    }

    #[test]
    fn a_kept_picture_looks_like_a_new_one() {
        let mut scenery = Scenery::default();
        let mut picture = |window: (u16, u16), time, colors, is_new| {
            if is_new {
                scenery = Scenery::default();
            }
            let area = Rect::new(0, 0, window.0, window.1);
            let mut buffer = Buffer::empty(area);
            let canvas = scenery.paint(area.width, area.height, time, colors);
            canvas.show(area, &mut buffer, Colors::All);
            buffer
        };
        // The same light, another light, another window and other colors.
        for (window, time, colors) in [
            ((60, 20), 1.0, Colors::All),
            ((60, 20), 1.1, Colors::All),
            ((60, 20), 1.4, Colors::All),
            ((61, 20), 1.4, Colors::All),
            ((61, 20), 1.4, Colors::None),
        ] {
            let kept = picture(window, time, colors, false);
            assert!(kept == picture(window, time, colors, true), "{time}");
        }
    }
}
