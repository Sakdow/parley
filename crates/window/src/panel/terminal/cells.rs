//! The place of each character in the grid.

use protocol::{TerminalColor, TerminalRun};
use unicode_width::UnicodeWidthChar as _;

pub const BOLD: u8 = 1;
pub const ITALIC: u8 = 2;
pub const UNDERLINE: u8 = 4;
pub const DIM: u8 = 8;
pub const STRIKE: u8 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub fg: Option<TerminalColor>,
    pub bg: Option<TerminalColor>,
    pub style: u8,
}

/// A text that the shaper can lay out at once. A wide character is always alone.
#[derive(Debug, PartialEq, Eq)]
pub struct Piece {
    pub col: u16,
    pub text: String,
    /// The length in bytes of each part with its own look.
    pub looks: Vec<(usize, Look)>,
    pub wide: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub pieces: Vec<Piece>,
    pub backs: Vec<(u16, u16, Look)>,
    /// The lines and the blocks that the grid draws itself, so that they join from cell to cell.
    pub drawn: Vec<(u16, char, Look)>,
}

fn width(char: char) -> u16 {
    char.width().unwrap_or(0) as u16
}

pub fn place(runs: &[TerminalRun]) -> Row {
    let mut row = Row::default();
    let mut open: Option<Piece> = None;
    let mut col = 0;
    for run in runs {
        let look = Look { fg: run.fg, bg: run.bg, style: run.style };
        let start = col;
        for char in run.text.chars() {
            let cells = width(char);
            if super::boxes::is_drawn(char) {
                row.pieces.extend(open.take());
                row.drawn.push((col, char, look));
            } else if cells > 1 {
                row.pieces.extend(open.take());
                let text = char.to_string();
                row.pieces.push(Piece { col, looks: vec![(text.len(), look)], text, wide: true });
            } else {
                let piece = open.get_or_insert_with(|| Piece { col, text: String::new(), looks: vec![], wide: false });
                piece.text.push(char);
                match piece.looks.last_mut() {
                    Some((length, last)) if *last == look => *length += char.len_utf8(),
                    _ => piece.looks.push((char.len_utf8(), look)),
                }
            }
            col += cells;
        }
        if run.bg.is_some() && col > start {
            row.backs.push((start, col - start, look));
        }
    }
    row.pieces.extend(open);
    row.pieces.retain(|piece| !piece.text.trim().is_empty() || piece.looks.iter().any(|(_, look)| has_line(look)));
    row
}

fn has_line(look: &Look) -> bool {
    look.style & (UNDERLINE | STRIKE) != 0
}

/// The characters of a row with the column of each one.
fn columns(runs: &[TerminalRun]) -> Vec<(u16, char)> {
    let mut col = 0;
    let mut cells = Vec::new();
    for char in runs.iter().flat_map(|run| run.text.chars()) {
        cells.push((col, char));
        col += width(char);
    }
    cells
}

pub fn char_at(runs: &[TerminalRun], col: u16) -> Option<char> {
    columns(runs).into_iter().rev().find(|(at, char)| *at <= col && col < *at + width(*char)).map(|(_, char)| char)
}

/// The word or the path around a cell, from its first cell to the one after its last.
pub fn word(runs: &[TerminalRun], col: u16) -> (u16, u16) {
    let cells = columns(runs);
    let is_word = |char: char| char.is_alphanumeric() || "_-./~:@%+#=".contains(char);
    let Some(at) = cells.iter().rposition(|(start, _)| *start <= col) else { return (col, col + 1) };
    if !is_word(cells[at].1) {
        return (cells[at].0, cells[at].0 + width(cells[at].1).max(1));
    }
    let from = cells[..at].iter().rposition(|(_, char)| !is_word(*char)).map_or(0, |index| index + 1);
    let until = cells[at..].iter().position(|(_, char)| !is_word(*char)).map_or(cells.len(), |index| at + index);
    let last = cells[until - 1];
    (cells[from].0, last.0 + width(last.1).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, fg: Option<u8>) -> TerminalRun {
        TerminalRun { text: text.into(), fg: fg.map(TerminalColor::Ansi), bg: None, style: 0 }
    }

    #[test]
    fn runs_of_several_colors_stay_in_one_piece() {
        let row = place(&[run("git ", Some(2)), run("status", None)]);
        assert_eq!(row.pieces.len(), 1);
        assert_eq!(row.pieces[0].text, "git status");
        assert_eq!(row.pieces[0].looks.iter().map(|(length, _)| *length).collect::<Vec<_>>(), [4, 6]);
    }

    #[test]
    fn a_wide_character_takes_two_cells_and_its_own_piece() {
        let row = place(&[run("a漢b", None)]);
        let pieces: Vec<_> = row.pieces.iter().map(|piece| (piece.col, piece.text.as_str(), piece.wide)).collect();
        assert_eq!(pieces, [(0, "a", false), (1, "漢", true), (3, "b", false)]);
        assert_eq!(char_at(&[run("a漢b", None)], 2), Some('漢'));
        assert_eq!(char_at(&[run("a漢b", None)], 9), None);
    }

    #[test]
    fn a_mark_stays_with_its_letter() {
        let row = place(&[run("e\u{301}t", None)]);
        assert_eq!(row.pieces.len(), 1);
        assert_eq!(char_at(&[run("e\u{301}t", None)], 1), Some('t'));
    }

    #[test]
    fn the_lines_of_a_table_are_drawn() {
        let row = place(&[run("│ ok │", None)]);
        assert_eq!(row.drawn.iter().map(|(col, char, _)| (*col, *char)).collect::<Vec<_>>(), [(0, '│'), (5, '│')]);
        assert_eq!(row.pieces[0].col, 1);
    }

    #[test]
    fn a_double_click_takes_a_path() {
        let runs = [run("edit src/search/db.ts:12 now", None)];
        assert_eq!(word(&runs, 9), (5, 24));
        assert_eq!(word(&runs, 4), (4, 5));
        assert_eq!(word(&runs, 26), (25, 28));
    }
}
