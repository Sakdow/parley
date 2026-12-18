use crate::{Modes, Mouse};
use alacritty_terminal::Term;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{TermDamage, TermMode};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use protocol::{REVERSED_DEFAULT, TerminalColor, TerminalFrame, TerminalRun};

const BOLD: u8 = 1;
const ITALIC: u8 = 2;
const UNDERLINE: u8 = 4;
const DIM: u8 = 8;
const STRIKE: u8 = 16;

/// Makes the frames of one terminal. It keeps the rows it gave, because the terminal marks more rows than those that differ.
#[derive(Debug, Default)]
pub(crate) struct Frames {
    sent: TerminalFrame,
    rows: Vec<Vec<TerminalRun>>,
}

impl Frames {
    /// `None` if nothing differs from the last frame.
    pub fn next<T>(&mut self, term: &mut Term<T>, title: Option<&str>) -> Option<TerminalFrame> {
        let rows = term.screen_lines();
        let mut marked: Vec<usize> = match term.damage() {
            TermDamage::Full => (0..rows).collect(),
            TermDamage::Partial(lines) => lines.map(|damage| damage.line).filter(|line| *line < rows).collect(),
        };
        term.reset_damage();

        let mut frame = header(term, title.map(str::to_owned));
        let resized = (frame.cols, frame.rows) != (self.sent.cols, self.sent.rows);
        if resized {
            self.rows = vec![Vec::new(); rows];
            marked = (0..rows).collect();
        }
        for index in marked {
            let row = row(term, index);
            if resized || self.rows[index] != row {
                self.rows[index].clone_from(&row);
                frame.lines.push((index as u16, row));
            }
        }

        let lines = std::mem::take(&mut frame.lines);
        if lines.is_empty() && frame == self.sent {
            return None;
        }
        self.sent.clone_from(&frame);
        Some(TerminalFrame { lines, ..frame })
    }
}

pub(crate) fn full<T>(term: &Term<T>, title: Option<String>) -> TerminalFrame {
    let lines = (0..term.screen_lines()).map(|index| (index as u16, row(term, index))).collect();
    TerminalFrame { lines, ..header(term, title) }
}

pub(crate) fn modes(mode: TermMode) -> Modes {
    Modes {
        app_cursor: mode.contains(TermMode::APP_CURSOR),
        app_keypad: mode.contains(TermMode::APP_KEYPAD),
        newline: mode.contains(TermMode::LINE_FEED_NEW_LINE),
        bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
        alt_screen: mode.contains(TermMode::ALT_SCREEN),
        alternate_scroll: mode.contains(TermMode::ALTERNATE_SCROLL),
        focus: mode.contains(TermMode::FOCUS_IN_OUT),
        mouse: if mode.contains(TermMode::MOUSE_MOTION) {
            Mouse::Motion
        } else if mode.contains(TermMode::MOUSE_DRAG) {
            Mouse::Drag
        } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
            Mouse::Click
        } else {
            Mouse::Off
        },
        sgr_mouse: mode.contains(TermMode::SGR_MOUSE),
        utf8_mouse: mode.contains(TermMode::UTF8_MOUSE),
    }
}

/// The color of an index that no program changed, or `None` for a color of the theme.
pub(crate) fn fixed_color(index: usize) -> Option<Rgb> {
    let index = u8::try_from(index).ok()?;
    let (r, g, b) = match index {
        0..=15 => return None,
        16..=231 => {
            let level = |step: u8| if step == 0 { 0 } else { 55 + step * 40 };
            let cube = index - 16;
            (level(cube / 36), level(cube / 6 % 6), level(cube % 6))
        }
        232.. => {
            let grey = 8 + (index - 232) * 10;
            (grey, grey, grey)
        }
    };
    Some(Rgb { r, g, b })
}

fn header<T>(term: &Term<T>, title: Option<String>) -> TerminalFrame {
    let grid = term.grid();
    let offset = grid.display_offset();
    let cursor = grid.cursor.point;
    let cursor_row = cursor.line.0 as usize + offset;
    let visible = term.mode().contains(TermMode::SHOW_CURSOR) && cursor_row < grid.screen_lines();
    TerminalFrame {
        cols: grid.columns() as u16,
        rows: grid.screen_lines() as u16,
        lines: Vec::new(),
        cursor: visible.then_some((cursor.column.0 as u16, cursor_row as u16)),
        title,
        history: (grid.history_size() - offset) as u32,
        below: offset as u32,
        modes: modes(*term.mode()),
    }
}

fn row<T>(term: &Term<T>, index: usize) -> Vec<TerminalRun> {
    let grid = term.grid();
    let row = &grid[Line(index as i32 - grid.display_offset() as i32)];
    let mut runs: Vec<TerminalRun> = Vec::new();
    for cell in &row[Column(0)..Column(grid.columns())] {
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let (fg, bg, style) = look(cell, term.colors());
        match runs.last_mut() {
            Some(run) if (run.fg, run.bg, run.style) == (fg, bg, style) => push(&mut run.text, cell),
            _ => {
                let mut text = String::new();
                push(&mut text, cell);
                runs.push(TerminalRun { text, fg, bg, style });
            }
        }
    }
    cut_blank_end(&mut runs);
    runs
}

fn push(text: &mut String, cell: &Cell) {
    if cell.flags.contains(Flags::HIDDEN) {
        text.push_str(if cell.flags.contains(Flags::WIDE_CHAR) { "  " } else { " " });
        return;
    }
    // The grid keeps the tab in its first cell.
    text.push(if cell.c == '\t' { ' ' } else { cell.c });
    text.extend(cell.zerowidth().into_iter().flatten());
}

fn cut_blank_end(runs: &mut Vec<TerminalRun>) {
    while let Some(run) = runs.last_mut() {
        if run.bg.is_some() || run.style & (UNDERLINE | STRIKE) != 0 {
            return;
        }
        run.text.truncate(run.text.trim_end_matches(' ').len());
        if !run.text.is_empty() {
            return;
        }
        runs.pop();
    }
}

fn look(cell: &Cell, colors: &Colors) -> (Option<TerminalColor>, Option<TerminalColor>, u8) {
    let mut style = 0;
    for (flag, bit) in [
        (Flags::BOLD, BOLD),
        (Flags::ITALIC, ITALIC),
        (Flags::ALL_UNDERLINES, UNDERLINE),
        (Flags::DIM, DIM),
        (Flags::STRIKEOUT, STRIKE),
    ] {
        if cell.flags.intersects(flag) {
            style |= bit;
        }
    }
    let (fg, bg) = (color(cell.fg, colors), color(cell.bg, colors));
    if !cell.flags.contains(Flags::INVERSE) {
        return (fg, bg, style);
    }
    if fg.is_none() || bg.is_none() {
        style |= REVERSED_DEFAULT;
    }
    (bg.or(Some(TerminalColor::Ansi(0))), fg.or(Some(TerminalColor::Ansi(7))), style)
}

fn color(color: Color, colors: &Colors) -> Option<TerminalColor> {
    let index = match color {
        Color::Spec(value) => return Some(rgb(value)),
        Color::Indexed(index) => usize::from(index),
        Color::Named(name) => name as usize,
    };
    const FIRST_DIM: usize = NamedColor::DimBlack as usize;
    const LAST_DIM: usize = NamedColor::DimWhite as usize;
    match index {
        _ if colors[index].is_some() => colors[index].map(rgb),
        0..=15 => Some(TerminalColor::Ansi(index as u8)),
        FIRST_DIM..=LAST_DIM => Some(TerminalColor::Ansi((index - FIRST_DIM) as u8)),
        _ => fixed_color(index).map(rgb),
    }
}

fn rgb(value: Rgb) -> TerminalColor {
    TerminalColor::Rgb(value.r, value.g, value.b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Size;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::grid::Scroll;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    struct Screen {
        term: Term<VoidListener>,
        parser: Processor<StdSyncHandler>,
        frames: Frames,
    }

    impl Screen {
        fn new(cols: u16, rows: u16) -> Self {
            let config = Config { scrolling_history: 100, ..Default::default() };
            let term = Term::new(config, &Size { cols, rows }, VoidListener);
            let mut screen = Self { term, parser: Processor::new(), frames: Frames::default() };
            assert_eq!(screen.next().unwrap().lines.len(), usize::from(rows));
            screen
        }

        fn write(&mut self, text: &str) -> &mut Self {
            self.parser.advance(&mut self.term, text.as_bytes());
            self
        }

        fn next(&mut self) -> Option<TerminalFrame> {
            self.frames.next(&mut self.term, None)
        }

        fn first_row(&mut self, text: &str) -> Vec<TerminalRun> {
            self.write(text).next().unwrap().lines.remove(0).1
        }
    }

    fn run(text: &str) -> TerminalRun {
        TerminalRun { text: text.into(), fg: None, bg: None, style: 0 }
    }

    #[test]
    fn a_frame_has_only_the_rows_that_differ() {
        let mut screen = Screen::new(20, 5);
        let frame = screen.write("one\r\ntwo").next().unwrap();
        assert_eq!(frame.lines, [(0, vec![run("one")]), (1, vec![run("two")])]);
        assert_eq!(frame.cursor, Some((3, 1)));

        assert_eq!(screen.next(), None);
        assert_eq!(screen.write("\x1b[1;1Hone").write("\x1b[2;4H").next(), None, "the same text is not a change");

        let frame = screen.write("\x1b[4;1Hx").next().unwrap();
        assert_eq!(frame.lines, [(3, vec![run("x")])]);

        let frame = screen.write("\x1b[1;1H").next().unwrap();
        assert_eq!((frame.lines, frame.cursor), (vec![], Some((0, 0))));
    }

    #[test]
    fn a_scroll_gives_the_rows_that_moved() {
        let mut screen = Screen::new(20, 3);
        screen.write("a\r\nb\r\nb").next();
        let frame = screen.write("\r\nc").next().unwrap();
        assert_eq!(frame.lines, [(0, vec![run("b")]), (2, vec![run("c")])], "row 1 keeps the same text");
        assert_eq!(frame.history, 1);
    }

    #[test]
    fn history_is_the_number_of_rows_above_the_view() {
        let mut screen = Screen::new(20, 2);
        let frame = screen.write("1\r\n2\r\n3\r\n4").next().unwrap();
        assert_eq!((frame.history, frame.cursor), (2, Some((1, 1))));

        screen.term.scroll_display(Scroll::Delta(1));
        let frame = screen.next().unwrap();
        assert_eq!(frame.lines, [(0, vec![run("2")]), (1, vec![run("3")])]);
        assert_eq!((frame.history, frame.below, frame.cursor), (1, 1, None), "the cursor is below the view");

        let frame = screen.write("\r\n5").next().unwrap();
        assert_eq!((frame.lines, frame.history, frame.below), (Vec::new(), 1, 2), "new output does not move the view");
    }

    #[test]
    fn a_new_size_gives_all_the_rows() {
        let mut screen = Screen::new(20, 3);
        screen.write("a").next();
        screen.term.resize(Size { cols: 30, rows: 4 });
        let frame = screen.next().unwrap();
        assert_eq!((frame.cols, frame.rows, frame.lines.len()), (30, 4, 4));
        assert_eq!(frame.lines[0].1, [run("a")]);
    }

    #[test]
    fn cells_of_the_same_style_make_one_run() {
        let runs = Screen::new(40, 1).first_row("ab\x1b[1mcd\x1b[0;3;4;9me\x1b[0;2mf\x1b[0m g");
        let expected = [("ab", 0), ("cd", BOLD), ("e", ITALIC | UNDERLINE | STRIKE), ("f", DIM), (" g", 0)];
        assert_eq!(runs, expected.map(|(text, style)| TerminalRun { style, ..run(text) }));
    }

    #[test]
    fn colors() {
        let runs = Screen::new(40, 1).first_row(
            "\x1b[31ma\x1b[92mb\x1b[38;5;9mc\x1b[38;5;16md\x1b[38;5;208me\x1b[38;5;255mf\x1b[38;2;1;2;3mg\x1b[0;44mh",
        );
        let fg: Vec<_> = runs.iter().map(|run| run.fg).collect();
        use TerminalColor::{Ansi, Rgb};
        assert_eq!(
            fg,
            [
                Some(Ansi(1)),
                Some(Ansi(10)),
                Some(Ansi(9)),
                Some(Rgb(0, 0, 0)),
                Some(Rgb(255, 135, 0)),
                Some(Rgb(238, 238, 238)),
                Some(Rgb(1, 2, 3)),
                None
            ]
        );
        assert_eq!(runs[7].bg, Some(Ansi(4)));
    }

    #[test]
    fn a_program_can_change_the_palette() {
        let runs = Screen::new(40, 1).first_row("\x1b]4;1;#0a0b0c\x07\x1b]10;#010203\x07a\x1b[31mb");
        assert_eq!(runs[0].fg, Some(TerminalColor::Rgb(1, 2, 3)));
        assert_eq!(runs[1].fg, Some(TerminalColor::Rgb(10, 11, 12)));
    }

    #[test]
    fn reverse_video() {
        use TerminalColor::Ansi;
        let runs = Screen::new(40, 1).first_row("\x1b[31;42;7ma\x1b[0;7mb\x1b[0;7;31mc");
        assert_eq!((runs[0].fg, runs[0].bg, runs[0].style), (Some(Ansi(2)), Some(Ansi(1)), 0));
        assert_eq!((runs[1].fg, runs[1].bg, runs[1].style), (Some(Ansi(0)), Some(Ansi(7)), REVERSED_DEFAULT));
        assert_eq!((runs[2].fg, runs[2].bg, runs[2].style), (Some(Ansi(0)), Some(Ansi(1)), REVERSED_DEFAULT));
    }

    #[test]
    fn wide_and_combining_characters() {
        let mut screen = Screen::new(10, 2);
        let frame = screen.write("日本e\u{301}x").next().unwrap();
        assert_eq!(frame.lines[0].1, [run("日本e\u{301}x")]);
        assert_eq!(frame.cursor, Some((6, 0)));

        let frame = screen.write("\x1b[1;1H\x1b[2K123456789日").next().unwrap();
        assert_eq!(frame.lines, [(0, vec![run("123456789")]), (1, vec![run("日")])], "a wide character wraps whole");
    }

    #[test]
    fn hidden_text_and_tabs_are_blank() {
        assert_eq!(Screen::new(40, 1).first_row("a\x1b[8msecret\x1b[0mb"), [run("a      b")]);
        assert_eq!(Screen::new(40, 1).first_row("a\tb"), [run("a       b")]);
    }

    #[test]
    fn the_blank_end_of_a_row_is_absent_if_it_has_no_color() {
        assert_eq!(Screen::new(20, 1).first_row("a \x1b[1m  \x1b[0m  "), [run("a")]);
        let runs = Screen::new(6, 1).first_row("a\x1b[41m\x1b[K");
        assert_eq!(runs[1].text.len(), 5);
        assert_eq!(Screen::new(20, 1).first_row("a\x1b[4m  ")[1].text, "  ");
    }

    #[test]
    fn hidden_cursor() {
        let mut screen = Screen::new(10, 1);
        assert_eq!(screen.write("\x1b[?25l").next().unwrap().cursor, None);
        assert_eq!(screen.write("\x1b[?25h").next().unwrap().cursor, Some((0, 0)));
    }

    #[test]
    fn the_alternate_screen_gives_the_main_screen_back() {
        let mut screen = Screen::new(10, 2);
        screen.write("main").next();
        let frame = screen.write("\x1b[?1049h\x1b[Halt").next().unwrap();
        assert_eq!(frame.lines, [(0, vec![run("alt")])]);
        assert!(modes(*screen.term.mode()).alt_screen);
        let frame = screen.write("\x1b[?1049l").next().unwrap();
        assert_eq!(frame.lines, [(0, vec![run("main")])]);
    }

    #[test]
    fn modes_of_the_program() {
        let mut screen = Screen::new(10, 2);
        assert_eq!(modes(*screen.term.mode()), Modes { alternate_scroll: true, ..Default::default() });
        screen.write("\x1b[?1h\x1b=\x1b[?2004h\x1b[?1004h\x1b[?1002h\x1b[?1006h");
        let expected = Modes {
            app_cursor: true,
            app_keypad: true,
            bracketed_paste: true,
            alternate_scroll: true,
            focus: true,
            mouse: Mouse::Drag,
            sgr_mouse: true,
            ..Default::default()
        };
        assert_eq!(modes(*screen.term.mode()), expected);
        screen.write("\x1b[?1003h");
        assert_eq!(modes(*screen.term.mode()).mouse, Mouse::Motion);
    }

    #[test]
    fn a_full_frame_does_not_take_the_changes_of_the_next_frame() {
        let mut screen = Screen::new(10, 2);
        screen.write("a");
        let full = full(&screen.term, Some("title".into()));
        assert_eq!(full.lines, [(0, vec![run("a")]), (1, vec![])]);
        assert_eq!(full.title.as_deref(), Some("title"));
        assert_eq!(screen.next().unwrap().lines, [(0, vec![run("a")])]);
    }
}
