//! A picture made of characters.
//!
//! Every character cell is two pixels wide and two pixels high. A cell can
//! show only two colors, so the closest pair is chosen for its four pixels.
//! Positions are in columns and rows, as numbers with fractions.

use std::ops::Range;

use ratatui::{buffer::Buffer, layout::Rect, style::Style};

use crate::theme::Colors;

/// Red, green and blue from 0 to 255.
pub(crate) type Rgb = [f32; 3];

/// The characters for each set of pixels: 1 is the upper left, 2 the upper
/// right, 4 the lower left and 8 the lower right.
const QUADRANTS: [char; 16] = [
    ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
];

/// Colors closer than this look the same, so a cell needs only one of them.
const SAME_COLOR: f32 = 700.0;

#[derive(Clone, Copy, Debug, Default)]
struct Pixel {
    color: Rgb,
    /// Part of a thing in the water, and not the water.
    is_solid: bool,
}

#[derive(Clone, Copy, Debug)]
struct Glyph {
    symbol: char,
    color: Rgb,
}

#[derive(Clone, Debug)]
pub(crate) struct Canvas {
    columns: u16,
    rows: u16,
    pixels: Vec<Pixel>,
    /// One character for each cell, on top of the pixels.
    glyphs: Vec<Option<Glyph>>,
}

impl Canvas {
    /// Makes a canvas filled with the color that `color` gives each position.
    pub(crate) fn new(columns: u16, rows: u16, color: impl Fn(f32, f32) -> Rgb) -> Self {
        let cells = usize::from(columns) * usize::from(rows);
        let mut canvas = Self {
            columns,
            rows,
            pixels: vec![Pixel::default(); cells * 4],
            glyphs: vec![None; cells],
        };
        canvas.fill(0.0..columns.into(), 0.0..rows.into(), false, |x, y| {
            Some(color(x, y))
        });
        canvas
    }

    pub(crate) fn columns(&self) -> f32 {
        self.columns.into()
    }

    pub(crate) fn rows(&self) -> f32 {
        self.rows.into()
    }

    /// Draws a thing: `color` gives each position inside the ranges its color,
    /// or nothing where the thing is not.
    pub(crate) fn draw(
        &mut self,
        x: Range<f32>,
        y: Range<f32>,
        color: impl Fn(f32, f32) -> Option<Rgb>,
    ) {
        self.fill(x, y, true, color);
    }

    fn fill(
        &mut self,
        x: Range<f32>,
        y: Range<f32>,
        is_solid: bool,
        color: impl Fn(f32, f32) -> Option<Rgb>,
    ) {
        for row in pixels(&y, self.rows) {
            for column in pixels(&x, self.columns) {
                let center = |pixel| f32::from(pixel) / 2.0 + 0.25;
                if let Some(color) = color(center(column), center(row)) {
                    let index = usize::from(row) * usize::from(self.columns) * 2;
                    self.pixels[index + usize::from(column)] = Pixel { color, is_solid };
                    let cell = self.cell(column / 2, row / 2);
                    self.glyphs[cell] = None;
                }
            }
        }
    }

    /// Puts characters on the cells of a thing that was just drawn. They show
    /// only where the thing fills the whole cell.
    pub(crate) fn texture(
        &mut self,
        x: Range<f32>,
        y: Range<f32>,
        symbol: impl Fn(f32, f32) -> Option<char>,
    ) {
        for row in cells(&y, self.rows) {
            for column in cells(&x, self.columns) {
                let quad = self.quad(column, row);
                if quad.iter().any(|pixel| !pixel.is_solid) {
                    continue;
                }
                let center = |cell| f32::from(cell) + 0.5;
                if let Some(symbol) = symbol(center(column), center(row)) {
                    let color = lighten(average(&quad), 0.28);
                    let cell = self.cell(column, row);
                    self.glyphs[cell] = Some(Glyph { symbol, color });
                }
            }
        }
    }

    /// Gives everything the brown tones of an old photograph.
    pub(crate) fn fade(&mut self) {
        self.recolor(|_, _, color| {
            let [red, green, blue] = color;
            let light = red * 0.35 + green * 0.5 + blue * 0.15;
            mix(color, [light * 1.12, light * 0.94, light * 0.68], 0.86)
        });
    }

    /// Gives everything that is on the canvas now another color, which `color`
    /// makes from the position and the old one.
    pub(crate) fn recolor(&mut self, color: impl Fn(f32, f32, Rgb) -> Rgb) {
        for row in 0..self.rows {
            for column in 0..self.columns {
                let (x, y) = (f32::from(column), f32::from(row));
                let places = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
                for (index, (right, down)) in
                    self.pixel_indexes(column, row).into_iter().zip(places)
                {
                    let pixel = &mut self.pixels[index];
                    pixel.color = color(x + right, y + down, pixel.color);
                }
                let cell = self.cell(column, row);
                if let Some(glyph) = &mut self.glyphs[cell] {
                    glyph.color = color(x + 0.5, y + 0.5, glyph.color);
                }
            }
        }
    }

    /// Writes one character, if the position is on the canvas.
    pub(crate) fn symbol(&mut self, x: f32, y: f32, symbol: char, color: Rgb) {
        for row in cells(&(y..y + 0.01), self.rows) {
            for column in cells(&(x..x + 0.01), self.columns) {
                let cell = self.cell(column, row);
                self.glyphs[cell] = Some(Glyph { symbol, color });
            }
        }
    }

    fn cell(&self, column: u16, row: u16) -> usize {
        usize::from(row) * usize::from(self.columns) + usize::from(column)
    }

    /// The four pixels of a cell, in the order of [`QUADRANTS`].
    fn quad(&self, column: u16, row: u16) -> [Pixel; 4] {
        let indexes = self.pixel_indexes(column, row);
        indexes.map(|index| self.pixels[index])
    }

    fn pixel_indexes(&self, column: u16, row: u16) -> [usize; 4] {
        let width = usize::from(self.columns) * 2;
        let first = usize::from(row) * 2 * width + usize::from(column) * 2;
        [first, first + 1, first + width, first + width + 1]
    }

    /// Shows the canvas in `area`, which has the size of the canvas.
    pub(crate) fn show(&self, area: Rect, buffer: &mut Buffer, colors: Colors) {
        for row in 0..self.rows {
            for column in 0..self.columns {
                let quad = self.quad(column, row);
                let glyph = self.glyphs[self.cell(column, row)];
                let (symbol, front, back) = match glyph {
                    _ if colors == Colors::None => (shade(&quad, glyph), [0.0; 3], [0.0; 3]),
                    Some(glyph) => (glyph.symbol, glyph.color, average(&quad)),
                    None => reduce(&quad),
                };
                let style = Style::new().fg(colors.of(front)).bg(colors.of(back));
                buffer[(area.x + column, area.y + row)]
                    .set_char(symbol)
                    .set_style(style);
            }
        }
    }
}

/// Finds a character and two colors that look most like the four pixels.
fn reduce(quad: &[Pixel; 4]) -> (char, Rgb, Rgb) {
    let has_edge = quad.iter().any(|pixel| pixel.is_solid != quad[0].is_solid);
    let is_front: [bool; 4] = if has_edge {
        quad.map(|pixel| pixel.is_solid)
    } else {
        let far = |from: Rgb| {
            let distance = |pixel: &Pixel| difference(pixel.color, from);
            quad.iter()
                .max_by(|a, b| distance(a).total_cmp(&distance(b)))
                .map_or(from, |pixel| pixel.color)
        };
        let one = far(quad[0].color);
        let other = far(one);
        if difference(one, other) < SAME_COLOR {
            return (' ', average(quad), average(quad));
        }
        quad.map(|pixel| difference(pixel.color, one) < difference(pixel.color, other))
    };
    let side = |front: bool| {
        let same = quad.iter().zip(is_front).filter(|(_, it)| *it == front);
        average(same.map(|(pixel, _)| pixel))
    };
    let bits = [1, 2, 4, 8].iter().zip(is_front);
    let index: usize = bits.map(|(bit, front)| if front { *bit } else { 0 }).sum();
    (QUADRANTS[index], side(true), side(false))
}

/// A character that is as dense as the cell is bright. Water stays empty.
fn shade(quad: &[Pixel; 4], glyph: Option<Glyph>) -> char {
    const DENSITY: [char; 10] = ['.', ':', '-', '=', '+', '*', 'o', '#', '%', '@'];
    if quad.iter().all(|pixel| !pixel.is_solid) {
        return glyph.map_or(' ', |glyph| glyph.symbol);
    }
    let [r, g, b] = average(quad);
    let light = (r * 0.3 + g * 0.6 + b * 0.1) / 25.6;
    DENSITY[usize::from(whole(light)).min(9)]
}

fn average<'a>(pixels: impl IntoIterator<Item = &'a Pixel>) -> Rgb {
    let mut sum = [0.0; 3];
    let mut count = 0.0;
    for pixel in pixels {
        sum = add(sum, pixel.color);
        count += 1.0;
    }
    sum.map(|value| value / f32::max(count, 1.0))
}

fn add(a: Rgb, b: Rgb) -> Rgb {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn difference(a: Rgb, b: Rgb) -> f32 {
    let square = |index: usize| (a[index] - b[index]).powi(2);
    square(0) + square(1) + square(2)
}

/// Goes from `a` to `b` as `share` goes from 0 to 1.
pub(crate) fn mix(a: Rgb, b: Rgb, share: f32) -> Rgb {
    let share = share.clamp(0.0, 1.0);
    let part = |index: usize| a[index] + (b[index] - a[index]) * share;
    [part(0), part(1), part(2)]
}

pub(crate) fn lighten(color: Rgb, share: f32) -> Rgb {
    mix(color, [255.0; 3], share)
}

pub(crate) fn darken(color: Rgb, share: f32) -> Rgb {
    mix(color, [0.0, 4.0, 12.0], share)
}

/// The pixels that touch a range of positions.
fn pixels(range: &Range<f32>, cells: u16) -> Range<u16> {
    whole(range.start * 2.0).min(cells * 2)..whole((range.end * 2.0).ceil()).min(cells * 2)
}

/// The cells that touch a range of positions.
fn cells(range: &Range<f32>, count: u16) -> Range<u16> {
    // A position left of the canvas must not end up in its first column.
    let start = if range.end < 0.0 {
        count
    } else {
        whole(range.start)
    };
    start.min(count)..whole(range.end.ceil()).min(count)
}

/// Rounds down to a whole number. What is out of range becomes the nearest
/// number in it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the cast from f32 stops at 0 and u16::MAX, which is what drawing needs"
)]
pub(crate) fn whole(value: f32) -> u16 {
    value as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: Rgb = [0.0; 3];
    const RED: Rgb = [255.0, 0.0, 0.0];

    /// The characters of a canvas, row by row.
    fn text(canvas: &Canvas, colors: Colors) -> Vec<String> {
        let area = Rect::new(0, 0, canvas.columns, canvas.rows);
        let mut buffer = Buffer::empty(area);
        canvas.show(area, &mut buffer, colors);
        let cells = buffer.content.chunks(usize::from(area.width));
        cells
            .map(|row| row.iter().map(ratatui::buffer::Cell::symbol).collect())
            .collect()
    }

    #[test]
    fn shows_four_pixels_in_one_cell() {
        let mut canvas = Canvas::new(3, 1, |_, _| BLACK);
        canvas.draw(0.0..3.0, 0.0..1.0, |x, y| {
            (x + y < 1.1 || (2.0..2.5).contains(&x)).then_some(RED)
        });

        assert_eq!(text(&canvas, Colors::All), ["▛ ▌"]);
    }

    #[test]
    fn keeps_two_colors_apart_inside_a_thing() {
        let mut canvas = Canvas::new(1, 1, |_, _| BLACK);
        let blue = [0.0, 0.0, 255.0];
        canvas.draw(0.0..1.0, 0.0..1.0, |_, y| {
            Some(if y < 0.5 { RED } else { blue })
        });

        let shown = text(&canvas, Colors::All);
        assert!(shown == ["▀"] || shown == ["▄"], "{shown:?}");
    }

    #[test]
    fn writes_on_a_thing_only_where_it_fills_the_cell() {
        let mut canvas = Canvas::new(3, 1, |_, _| BLACK);
        canvas.draw(0.5..3.0, 0.0..1.0, |_, _| Some(RED));
        canvas.texture(0.0..3.0, 0.0..1.0, |x, _| (x < 2.0).then_some('x'));

        assert_eq!(text(&canvas, Colors::All), ["▐x "]);
    }

    #[test]
    fn covers_a_character_with_what_is_drawn_later() {
        let mut canvas = Canvas::new(2, 1, |_, _| BLACK);
        canvas.symbol(0.5, 0.5, 'o', RED);
        canvas.symbol(1.5, 0.5, 'o', RED);
        canvas.draw(1.0..2.0, 0.0..1.0, |_, _| Some(RED));

        assert_eq!(text(&canvas, Colors::All), ["o "]);
    }

    #[test]
    fn ignores_what_is_outside() {
        let mut canvas = Canvas::new(2, 2, |_, _| BLACK);
        for (x, y) in [(-0.5, 0.5), (0.5, -3.0), (2.0, 0.5), (0.5, 9.0)] {
            canvas.symbol(x, y, 'o', RED);
            canvas.draw(x - 0.4..x - 0.1, y..y + 0.1, |x, y| {
                assert!((0.0..2.0).contains(&x) && (0.0..2.0).contains(&y));
                None
            });
        }

        assert_eq!(text(&canvas, Colors::All), ["  ", "  "]);
    }

    #[test]
    fn uses_dense_characters_for_bright_things_without_colors() {
        let mut canvas = Canvas::new(4, 1, |_, _| RED);
        canvas.draw(0.0..1.0, 0.0..1.0, |_, _| Some([255.0; 3]));
        canvas.draw(1.0..2.0, 0.0..1.0, |_, _| Some(BLACK));
        canvas.symbol(2.5, 0.5, 'o', RED);

        assert_eq!(text(&canvas, Colors::None), ["@.o "]);
    }
}
