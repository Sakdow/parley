use lsp_types::Position;

/// The unit of a column in the messages of a server. The protocol of the app always uses UTF-16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Encoding {
    Utf8,
    Utf16,
    Utf32,
}

impl Encoding {
    /// A server that says nothing uses UTF-16.
    pub fn of_server(name: Option<&str>) -> Self {
        match name {
            Some("utf-8") => Self::Utf8,
            Some("utf-32") => Self::Utf32,
            _ => Self::Utf16,
        }
    }

    fn width(self, c: char) -> usize {
        match self {
            Self::Utf8 => c.len_utf8(),
            Self::Utf16 => c.len_utf16(),
            Self::Utf32 => 1,
        }
    }

    /// The byte of `line` at `column`, never inside a character and never after the end.
    fn byte(self, line: &str, column: usize) -> usize {
        let mut left = column;
        for (byte, c) in line.char_indices() {
            let width = self.width(c);
            if left < width {
                return byte;
            }
            left -= width;
        }
        line.len()
    }

    fn column(self, line: &str, byte: usize) -> usize {
        line.char_indices().take_while(|(at, _)| *at < byte).map(|(_, c)| self.width(c)).sum()
    }
}

pub(crate) struct Lines<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    pub fn new(text: &'a str) -> Self {
        let breaks = text.bytes().enumerate().filter(|(_, byte)| *byte == b'\n').map(|(at, _)| at + 1);
        Self { text, starts: std::iter::once(0).chain(breaks).collect() }
    }

    /// The line from 0 without its line break. Empty after the end.
    pub fn line(&self, index: usize) -> &'a str {
        let Some(&start) = self.starts.get(index) else { return "" };
        let end = self.starts.get(index + 1).map_or(self.text.len(), |next| next - 1);
        let line = &self.text[start..end];
        line.strip_suffix('\r').unwrap_or(line)
    }

    /// The byte of a position of the app. A position after the end gives the end.
    pub fn offset(&self, (line, column): (u32, u32)) -> usize {
        let index = line.saturating_sub(1) as usize;
        match self.starts.get(index) {
            Some(start) => start + Encoding::Utf16.byte(self.line(index), column.saturating_sub(1) as usize),
            None => self.text.len(),
        }
    }

    pub fn position(&self, offset: usize) -> (u32, u32) {
        let index = self.starts.partition_point(|start| *start <= offset).saturating_sub(1);
        let column = Encoding::Utf16.column(self.line(index), offset - self.starts[index]);
        (index as u32 + 1, column as u32 + 1)
    }

    pub fn window_to_server(&self, (line, column): (u32, u32), encoding: Encoding) -> Position {
        let (index, column) = (line.saturating_sub(1), column.saturating_sub(1));
        if encoding == Encoding::Utf16 {
            return Position::new(index, column);
        }
        let text = self.line(index as usize);
        Position::new(index, encoding.column(text, Encoding::Utf16.byte(text, column as usize)) as u32)
    }

    pub fn server_to_window(&self, at: Position, encoding: Encoding) -> (u32, u32) {
        let column = match encoding {
            Encoding::Utf16 => at.character as usize,
            _ => {
                let text = self.line(at.line as usize);
                Encoding::Utf16.column(text, encoding.byte(text, at.character as usize))
            }
        };
        (at.line.saturating_add(1), (column as u32).saturating_add(1))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    const TEXT: &str = "let é = \"🦀x\";\r\nsecond\n\nlast";

    #[test]
    fn lines_have_no_line_break() {
        let lines = Lines::new(TEXT);
        assert_eq!(lines.line(0), "let é = \"🦀x\";");
        assert_eq!((lines.line(1), lines.line(2), lines.line(3), lines.line(9)), ("second", "", "last", ""));
    }

    #[test]
    fn each_encoding_gives_the_same_place() {
        let lines = Lines::new(TEXT);
        let x = (1, 12);
        assert_eq!(&TEXT[lines.offset(x)..][..1], "x");
        assert_eq!(lines.window_to_server(x, Encoding::Utf16), Position::new(0, 11));
        assert_eq!(lines.window_to_server(x, Encoding::Utf8), Position::new(0, 14));
        assert_eq!(lines.window_to_server(x, Encoding::Utf32), Position::new(0, 10));
        for encoding in [Encoding::Utf8, Encoding::Utf16, Encoding::Utf32] {
            assert_eq!(lines.server_to_window(lines.window_to_server(x, encoding), encoding), x);
        }
    }

    #[test]
    fn a_column_inside_a_character_goes_to_its_start() {
        let lines = Lines::new(TEXT);
        assert_eq!(lines.offset((1, 11)), lines.offset((1, 10)));
        assert_eq!(lines.server_to_window(Position::new(0, 12), Encoding::Utf8), (1, 10));
    }

    #[test]
    fn a_position_after_the_end_is_clamped() {
        let lines = Lines::new(TEXT);
        assert_eq!(lines.offset((2, 99)), TEXT.find("second").unwrap() + 6);
        assert_eq!(lines.offset((99, 1)), TEXT.len());
        assert_eq!(lines.server_to_window(Position::new(1, 99), Encoding::Utf8), (2, 7));
    }

    #[test]
    fn offsets_and_positions_are_inverse() {
        let lines = Lines::new(TEXT);
        for (offset, _) in TEXT.char_indices().filter(|(_, c)| *c != '\n' && *c != '\r') {
            assert_eq!(lines.offset(lines.position(offset)), offset);
        }
        assert_eq!(lines.position(TEXT.len()), (4, 5));
    }

    #[test]
    fn a_server_without_an_encoding_uses_utf_16() {
        assert_eq!(Encoding::of_server(None), Encoding::Utf16);
        assert_eq!(Encoding::of_server(Some("utf-8")), Encoding::Utf8);
    }
}
