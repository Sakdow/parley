//! The colors and the font of a terminal. The programs name sixteen colors, the theme gives them.

use crate::{
    Design, size, style,
    tokens::{Palette, Tokens as _},
};
use gpui_kit::{App, Font, FontFeatures, FontStyle, FontWeight, Hsla, Pixels, font, px, rgb};
use std::sync::{Arc, LazyLock};

pub const FONT_SIZE: Pixels = px(12.5);
pub const LINE: Pixels = px(size::CODE_LINE);

static NO_LIGATURES: LazyLock<FontFeatures> =
    LazyLock::new(|| FontFeatures(Arc::new(vec![("calt".into(), 0), ("liga".into(), 0)])));

pub type Colors = [Hsla; 16];

/// Black is a visible band on the pane and white stays readable on it, in the two looks.
pub(crate) fn colors(p: &Palette, dark: bool) -> Colors {
    let bright = |mut color: Hsla| {
        color.l = (color.l + if dark { 0.09 } else { -0.07 }).clamp(0., 1.);
        color
    };
    let base = [p.removed, p.added, p.number, p.function, p.keyword, p.type_name];
    let [red, green, yellow, blue, magenta, cyan] = base;
    let [bright_red, bright_green, bright_yellow, bright_blue, bright_magenta, bright_cyan] = base.map(bright);
    [
        if dark { p.line_strong } else { p.text },
        red,
        green,
        yellow,
        blue,
        magenta,
        cyan,
        p.text_soft,
        p.text_faint,
        bright_red,
        bright_green,
        bright_yellow,
        bright_blue,
        bright_magenta,
        bright_cyan,
        p.text,
    ]
}

pub fn color(index: u8, cx: &App) -> Hsla {
    Design::global(cx).console.get(usize::from(index)).copied().unwrap_or(cx.colors().text)
}

/// A color that the program gives itself.
pub fn true_color(red: u8, green: u8, blue: u8) -> Hsla {
    rgb(u32::from_be_bytes([0, red, green, blue])).into()
}

pub fn face(bold: bool, italic: bool) -> Font {
    Font {
        weight: if bold { FontWeight::MEDIUM } else { FontWeight::NORMAL },
        style: if italic { FontStyle::Italic } else { FontStyle::Normal },
        features: NO_LIGATURES.clone(),
        ..font(style::mono())
    }
}

/// The width of one cell.
pub fn cell(cx: &App) -> Pixels {
    let text = cx.text_system();
    let id = text.resolve_font(&face(false, false));
    text.ch_advance(id, FONT_SIZE).unwrap_or(FONT_SIZE * 0.6)
}
