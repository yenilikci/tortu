//! The colors of the terminal, and the styles of all text.

use std::ffi::OsString;

use ratatui::style::{Color, Modifier, Style};

use crate::canvas::{Rgb, whole};

/// Behind every text, so that it can be read on top of the water.
const INK: Rgb = [6.0, 16.0, 34.0];
const WHITE: Rgb = [255.0, 255.0, 255.0];
const GOLD: Rgb = [255.0, 214.0, 120.0];
const CORAL: Rgb = [255.0, 142.0, 110.0];
const MIST: Rgb = [170.0, 204.0, 220.0];

/// The colors that the terminal can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Colors {
    /// 24 bits.
    All,
    /// The palette with 256 colors.
    Few,
    /// None, so the picture is made of characters only.
    None,
}

impl Colors {
    /// The nearest color that the terminal can show.
    pub(crate) fn of(self, color: Rgb) -> Color {
        // Fewer shades mean fewer cells that change in each picture.
        let byte = |value: f32| u8::try_from(whole(value)).unwrap_or(u8::MAX);
        match self {
            Self::All => {
                let [r, g, b] = color.map(|value| byte((value / 3.0).round() * 3.0));
                Color::Rgb(r, g, b)
            }
            Self::Few => {
                let [r, g, b] = color.map(|value| match value {
                    // The 6 levels are 0, 95, 135, 175, 215 and 255.
                    ..48.0 => 0,
                    48.0..115.0 => 1,
                    _ => byte((value - 35.0) / 40.0).min(5),
                });
                Color::Indexed(16 + 36 * r + 6 * g + b)
            }
            Self::None => Color::Reset,
        }
    }

    /// Finds out what the terminal can show, from its environment variables.
    pub(crate) fn detect(no_color: Option<OsString>, color_term: Option<OsString>) -> Self {
        if no_color.is_some_and(|value| !value.is_empty()) {
            return Self::None;
        }
        match color_term {
            Some(value) if value == "truecolor" || value == "24bit" => Self::All,
            _ => Self::Few,
        }
    }

    fn on_ink(self, color: Rgb) -> Style {
        Style::new().fg(self.of(color)).bg(self.of(INK))
    }

    /// Names and everything else that matters most.
    pub(crate) fn strong(self) -> Style {
        self.on_ink(WHITE).add_modifier(Modifier::BOLD)
    }

    /// Numbers.
    pub(crate) fn number(self) -> Style {
        self.on_ink(GOLD)
    }

    /// How much something grew.
    pub(crate) fn growth(self) -> Style {
        self.on_ink(CORAL).add_modifier(Modifier::BOLD)
    }

    /// Explanations.
    pub(crate) fn quiet(self) -> Style {
        self.on_ink(MIST)
    }

    /// The selected entry, which stands out without colors too.
    pub(crate) fn selected(self) -> Style {
        let style = Style::new().add_modifier(Modifier::BOLD);
        match self {
            Self::None => style.add_modifier(Modifier::REVERSED),
            _ => style.fg(self.of(INK)).bg(self.of(GOLD)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_what_the_terminal_can_show() {
        let detect = |no_color: Option<&str>, color_term: Option<&str>| {
            Colors::detect(no_color.map(Into::into), color_term.map(Into::into))
        };
        assert_eq!(detect(None, Some("truecolor")), Colors::All);
        assert_eq!(detect(Some(""), Some("24bit")), Colors::All);
        assert_eq!(detect(None, Some("yes")), Colors::Few);
        assert_eq!(detect(None, None), Colors::Few);
        assert_eq!(detect(Some("1"), Some("truecolor")), Colors::None);
    }

    #[test]
    fn finds_the_nearest_color_in_the_palette() {
        assert_eq!(Colors::Few.of([0.0, 0.0, 0.0]), Color::Indexed(16));
        assert_eq!(Colors::Few.of([95.0, 135.0, 175.0]), Color::Indexed(67));
        assert_eq!(Colors::Few.of([300.0, 255.0, 250.0]), Color::Indexed(231));
        assert_eq!(Colors::All.of([10.0, 100.0, 300.0]), Color::Rgb(9, 99, 255));
        assert_eq!(Colors::None.of(WHITE), Color::Reset);
    }

    #[test]
    fn the_selected_entry_stands_out_without_colors() {
        for colors in [Colors::All, Colors::Few, Colors::None] {
            assert_ne!(colors.selected(), colors.strong());
        }
    }
}
