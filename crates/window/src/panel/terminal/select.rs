//! The text that the mouse selected. The lines count from the first row of the history, so the selection stays on its
//! text while new rows come.

/// A line, and a column between two cells.
pub type Spot = (i64, u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub from: Spot,
    pub to: Spot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Cell,
    Word,
    Line,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub unit: Unit,
    /// What the first click took. A drag always keeps it.
    anchor: Span,
    head: Span,
}

impl Selection {
    pub fn new(unit: Unit, anchor: Span) -> Self {
        Self { unit, anchor, head: anchor }
    }

    pub fn extend(&mut self, head: Span) {
        self.head = head;
    }

    /// `None` if the pointer did not cross a cell.
    pub fn span(&self) -> Option<Span> {
        let from = self.anchor.from.min(self.head.from);
        let to = self.anchor.to.max(self.head.to);
        (from < to).then_some(Span { from, to })
    }

    /// The selected columns of a line.
    pub fn on_line(&self, line: i64, cols: u16) -> Option<(u16, u16)> {
        let Span { from, to } = self.span()?;
        if line < from.0 || line > to.0 {
            return None;
        }
        let start = if line == from.0 { from.1 } else { 0 };
        let end = if line == to.0 { to.1 } else { cols };
        (start < end).then_some((start, end))
    }

    /// The first and the last cell, as the engine counts them: a row of the visible part, or a negative one above it.
    pub fn cells(&self, top: i64, cols: u16) -> Option<((u16, i32), (u16, i32))> {
        let Span { from, to } = self.span()?;
        let last = if to.1 == 0 { (to.0 - 1, cols.saturating_sub(1)) } else { (to.0, to.1 - 1) };
        let place = |(line, col): Spot| Some((col, i32::try_from(line - top).ok()?));
        Some((place(from)?, place(last)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: i64, col: u16) -> Span {
        Span { from: (line, col), to: (line, col) }
    }

    #[test]
    fn a_click_selects_nothing() {
        assert_eq!(Selection::new(Unit::Cell, at(3, 4)).span(), None);
    }

    #[test]
    fn a_drag_works_in_the_two_directions() {
        let mut selection = Selection::new(Unit::Cell, at(3, 4));
        selection.extend(at(1, 8));
        assert_eq!(selection.on_line(1, 80), Some((8, 80)));
        assert_eq!(selection.on_line(2, 80), Some((0, 80)));
        assert_eq!(selection.on_line(3, 80), Some((0, 4)));
        assert_eq!(selection.on_line(4, 80), None);
        assert_eq!(selection.cells(2, 80), Some(((8, -1), (3, 1))));
    }

    #[test]
    fn a_word_stays_selected_when_the_pointer_goes_back() {
        let mut selection = Selection::new(Unit::Word, Span { from: (0, 5), to: (0, 9) });
        selection.extend(Span { from: (0, 1), to: (0, 3) });
        assert_eq!(selection.span(), Some(Span { from: (0, 1), to: (0, 9) }));
    }

    #[test]
    fn a_selection_that_ends_at_the_start_of_a_line_stops_before_it() {
        let mut selection = Selection::new(Unit::Cell, at(0, 2));
        selection.extend(at(1, 0));
        assert_eq!(selection.cells(0, 80), Some(((2, 0), (79, 0))));
    }
}
