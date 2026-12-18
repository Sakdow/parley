//! The lines and the blocks of Unicode, as rectangles of one cell. The line of a terminal is higher than the letters
//! of the font, so the glyphs of the font leave a hole between two rows.

/// How thick the line is toward each side: up, right, down, left. 0 for no line, 1 for a light one, 2 for a heavy one.
type Arms = [u8; 4];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    Lines(Arms),
    Corner(Arms),
    /// Left, top, right, bottom and opacity, from 0 to 1.
    Block([f32; 4], f32),
}

pub fn is_drawn(char: char) -> bool {
    matches!(char, '\u{2500}'..='\u{259F}') && shape(char).is_some()
}

pub fn shape(char: char) -> Option<Shape> {
    let part = |eighths: u32| eighths as f32 / 8.;
    Some(match char {
        '─' | '╌' | '┄' | '┈' => Shape::Lines([0, 1, 0, 1]),
        '━' | '╍' | '┅' | '┉' | '═' => Shape::Lines([0, 2, 0, 2]),
        '│' | '╎' | '┆' | '┊' => Shape::Lines([1, 0, 1, 0]),
        '┃' | '╏' | '┇' | '┋' | '║' => Shape::Lines([2, 0, 2, 0]),
        '┌' => Shape::Lines([0, 1, 1, 0]),
        '┐' => Shape::Lines([0, 0, 1, 1]),
        '└' => Shape::Lines([1, 1, 0, 0]),
        '┘' => Shape::Lines([1, 0, 0, 1]),
        '├' => Shape::Lines([1, 1, 1, 0]),
        '┤' => Shape::Lines([1, 0, 1, 1]),
        '┬' => Shape::Lines([0, 1, 1, 1]),
        '┴' => Shape::Lines([1, 1, 0, 1]),
        '┼' => Shape::Lines([1, 1, 1, 1]),
        '┏' | '╔' => Shape::Lines([0, 2, 2, 0]),
        '┓' | '╗' => Shape::Lines([0, 0, 2, 2]),
        '┗' | '╚' => Shape::Lines([2, 2, 0, 0]),
        '┛' | '╝' => Shape::Lines([2, 0, 0, 2]),
        '┣' | '╠' => Shape::Lines([2, 2, 2, 0]),
        '┫' | '╣' => Shape::Lines([2, 0, 2, 2]),
        '┳' | '╦' => Shape::Lines([0, 2, 2, 2]),
        '┻' | '╩' => Shape::Lines([2, 2, 0, 2]),
        '╋' | '╬' => Shape::Lines([2, 2, 2, 2]),
        '╴' => Shape::Lines([0, 0, 0, 1]),
        '╵' => Shape::Lines([1, 0, 0, 0]),
        '╶' => Shape::Lines([0, 1, 0, 0]),
        '╷' => Shape::Lines([0, 0, 1, 0]),
        '╭' => Shape::Corner([0, 1, 1, 0]),
        '╮' => Shape::Corner([0, 0, 1, 1]),
        '╯' => Shape::Corner([1, 0, 0, 1]),
        '╰' => Shape::Corner([1, 1, 0, 0]),
        '▀' => Shape::Block([0., 0., 1., 0.5], 1.),
        '▁'..='█' => Shape::Block([0., 1. - part(char as u32 - 0x2580), 1., 1.], 1.),
        '▉'..='▏' => Shape::Block([0., 0., part(0x2590 - char as u32), 1.], 1.),
        '▐' => Shape::Block([0.5, 0., 1., 1.], 1.),
        '░' => Shape::Block([0., 0., 1., 1.], 0.25),
        '▒' => Shape::Block([0., 0., 1., 1.], 0.5),
        '▓' => Shape::Block([0., 0., 1., 1.], 0.75),
        '▔' => Shape::Block([0., 0., 1., 0.125], 1.),
        '▕' => Shape::Block([0.875, 0., 1., 1.], 1.),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blocks_grow_from_the_bottom_and_from_the_left() {
        assert_eq!(shape('▄'), Some(Shape::Block([0., 0.5, 1., 1.], 1.)));
        assert_eq!(shape('█'), Some(Shape::Block([0., 0., 1., 1.], 1.)));
        assert_eq!(shape('▌'), Some(Shape::Block([0., 0., 0.5, 1.], 1.)));
        assert_eq!(shape('▏'), Some(Shape::Block([0., 0., 0.125, 1.], 1.)));
    }

    #[test]
    fn a_letter_is_not_drawn() {
        assert!(!is_drawn('a') && !is_drawn('▚'));
        assert!(is_drawn('╭') && is_drawn('═'));
    }
}
