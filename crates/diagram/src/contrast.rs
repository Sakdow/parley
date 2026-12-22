//! A diagram can give its own fill to a shape. The text of the theme then has to stay readable on it.

use crate::style::{Rgb, Style, hex};
use std::{borrow::Cow, str::FromStr as _};

const DARK_TEXT: Rgb = [0x1F, 0x20, 0x23];
const LIGHT_TEXT: Rgb = [0xF3, 0xF4, 0xF5];
/// How much of its color a band of a sequence keeps, when its text is not readable on the full color.
const BAND: f32 = 0.2;

/// Gives a color to the text of each `style` and `classDef` that sets a fill and no color.
pub fn readable<'a>(source: &'a str, style: &Style) -> Cow<'a, str> {
    if !source.contains("fill:") && !source.contains("rect rgb(") {
        return Cow::Borrowed(source);
    }
    let lines = source.split_inclusive('\n').map(|line| {
        let written = line.trim_end();
        let end = &line[written.len()..];
        match with_color(written, style).or_else(|| with_band(written, style)) {
            Some(written) => Cow::Owned(format!("{written}{end}")),
            None => Cow::Borrowed(line),
        }
    });
    Cow::Owned(lines.collect())
}

fn with_color(line: &str, style: &Style) -> Option<String> {
    let mut words = line.trim_start().splitn(3, char::is_whitespace);
    let (Some("style" | "classDef"), Some(_), Some(set)) = (words.next(), words.next(), words.next()) else {
        return None;
    };
    let set = set.trim_end_matches(';');
    let value = |name: &str| {
        set.split(',')
            .find_map(|part| part.split_once(':').filter(|(key, _)| key.trim() == name))
            .map(|(_, value)| value)
    };
    if value("color").is_some() {
        return None;
    }
    let fill = color(value("fill")?)?;
    if contrast(fill, style.text) >= 4.5 {
        return None;
    }
    let text = if contrast(fill, DARK_TEXT) >= contrast(fill, LIGHT_TEXT) { DARK_TEXT } else { LIGHT_TEXT };
    Some(format!("{},color:{}", line.trim_end_matches(';'), hex(text)))
}

/// The messages in the band of a sequence have no color of their own, so the band gives way.
fn with_band(line: &str, style: &Style) -> Option<String> {
    let start = line.find("rect rgb(")?;
    let band = color(line.get(start + 5..)?)?;
    let [red, green, blue] = band;
    (contrast(band, style.text) < 4.5)
        .then(|| format!("{}rect rgba({red}, {green}, {blue}, {BAND})", line.get(..start).unwrap_or_default()))
}

fn color(text: &str) -> Option<Rgb> {
    let color = svgtypes::Color::from_str(text.trim()).ok()?;
    (color.alpha == 255).then_some([color.red, color.green, color.blue])
}

/// From 1 for the same color to 21 for black on white, as WCAG 2 counts it.
fn contrast(one: Rgb, other: Rgb) -> f32 {
    let light = |color: Rgb| {
        let [red, green, blue] = color.map(|part| {
            let part = f32::from(part) / 255.;
            if part <= 0.04045 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
        });
        0.2126 * red + 0.7152 * green + 0.0722 * blue + 0.05
    };
    let (one, other) = (light(one), light(other));
    one.max(other) / one.min(other)
}
