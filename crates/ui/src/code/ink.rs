//! The styles of colored code, kept one time each. A run names its style with a number of two bytes, where a whole
//! style takes more than one hundred, so the colors of a long diff stay small.

use gpui_kit::HighlightStyle;
use std::{
    collections::HashMap,
    ops::Range,
    sync::{LazyLock, PoisonError, RwLock, RwLockReadGuard},
};

/// A theme gives some tens of styles. The number 0 is the style without color.
struct Inks {
    styles: Vec<HighlightStyle>,
    numbers: HashMap<HighlightStyle, u16>,
}

static INKS: LazyLock<RwLock<Inks>> = LazyLock::new(|| {
    let plain = HighlightStyle::default();
    RwLock::new(Inks { styles: vec![plain], numbers: HashMap::from([(plain, 0)]) })
});

fn inks() -> RwLockReadGuard<'static, Inks> {
    INKS.read().unwrap_or_else(PoisonError::into_inner)
}

fn number(style: HighlightStyle) -> u16 {
    if let Some(&number) = inks().numbers.get(&style) {
        return number;
    }
    let mut inks = INKS.write().unwrap_or_else(PoisonError::into_inner);
    if let Some(&number) = inks.numbers.get(&style) {
        return number;
    }
    let Ok(number) = u16::try_from(inks.styles.len()) else { return 0 };
    inks.styles.push(style);
    inks.numbers.insert(style, number);
    number
}

/// A byte range of one line and its style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    start: u32,
    end: u32,
    ink: u16,
}

impl Run {
    /// A line is never longer than 4 GB, so its offsets fit in 32 bits.
    pub fn new(range: Range<usize>, style: HighlightStyle) -> Self {
        let offset = |at: usize| u32::try_from(at).unwrap_or(u32::MAX);
        Self { start: offset(range.start), end: offset(range.end), ink: number(style) }
    }

    pub fn range(&self) -> Range<usize> {
        self.start as usize..self.end as usize
    }

    /// The same run in a line that lost its first bytes.
    pub fn after(self, bytes: usize) -> Option<Self> {
        let bytes = u32::try_from(bytes).ok()?;
        (self.end > bytes).then(|| Self { start: self.start.saturating_sub(bytes), end: self.end - bytes, ..self })
    }
}

/// The runs with their styles, as a text takes them.
pub fn styled(runs: &[Run]) -> Vec<(Range<usize>, HighlightStyle)> {
    let inks = inks();
    runs.iter().map(|run| (run.range(), inks.styles.get(run.ink as usize).copied().unwrap_or_default())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::hsla;

    #[test]
    fn a_style_keeps_one_number() {
        let red = HighlightStyle { color: Some(hsla(0., 1., 0.5, 1.)), ..Default::default() };
        let blue = HighlightStyle { color: Some(hsla(0.6, 1., 0.5, 1.)), ..Default::default() };
        let runs = [Run::new(0..3, red), Run::new(4..9, blue), Run::new(10..12, red)];
        assert_eq!(runs[0].ink, runs[2].ink);
        assert_ne!(runs[0].ink, runs[1].ink);
        assert_eq!(styled(&runs), [(0..3, red), (4..9, blue), (10..12, red)]);
        assert_eq!(size_of::<Run>(), 12);
    }
}
