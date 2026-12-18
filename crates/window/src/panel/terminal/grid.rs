//! The drawing of the rows. A row is laid out one time, then it moves with the output without a new layout.

use super::{
    boxes::{self, Shape},
    cells::{self, BOLD, DIM, ITALIC, Look, STRIKE, UNDERLINE},
};
use protocol::{REVERSED_DEFAULT, TerminalColor, TerminalRun};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    rc::Rc,
};
use ui::{Design, console, prelude::*};

pub const LINE: Pixels = console::LINE;

pub struct Painted {
    backs: Vec<(u16, u16, Hsla)>,
    texts: Vec<(u16, ShapedLine)>,
    drawn: Vec<(u16, Shape, Hsla)>,
}

#[derive(Default)]
pub struct Grid {
    rows: Vec<Option<Rc<Painted>>>,
    known: HashMap<u64, Rc<Painted>>,
    look: Option<ui::Look>,
}

fn color(color: TerminalColor, reversed: bool, cx: &App) -> Hsla {
    match color {
        TerminalColor::Ansi(0) if reversed => cx.colors().pane,
        TerminalColor::Ansi(7) if reversed => cx.colors().text,
        TerminalColor::Ansi(index) => console::color(index, cx),
        TerminalColor::Rgb(red, green, blue) => console::true_color(red, green, blue),
    }
}

fn front(look: &Look, cx: &App) -> Hsla {
    let reversed = look.style & REVERSED_DEFAULT != 0;
    let front = look.fg.map_or(cx.colors().text, |fg| color(fg, reversed, cx));
    if look.style & DIM != 0 { front.opacity(0.6) } else { front }
}

fn run(length: usize, look: &Look, color: Hsla) -> TextRun {
    let has = |bit| look.style & bit != 0;
    TextRun {
        len: length,
        font: console::face(has(BOLD), has(ITALIC)),
        color,
        background_color: None,
        underline: has(UNDERLINE).then_some(UnderlineStyle { thickness: px(1.), color: Some(color), wavy: false }),
        strikethrough: has(STRIKE).then_some(StrikethroughStyle { thickness: px(1.), color: Some(color) }),
    }
}

fn layout(runs: &[TerminalRun], cell: Pixels, window: &Window, cx: &App) -> Painted {
    let row = cells::place(runs);
    let text = window.text_system();
    Painted {
        backs: row
            .backs
            .iter()
            .filter_map(|(col, count, look)| {
                Some((*col, *count, color(look.bg?, look.style & REVERSED_DEFAULT != 0, cx)))
            })
            .collect(),
        texts: row
            .pieces
            .into_iter()
            .map(|piece| {
                let runs: Vec<TextRun> =
                    piece.looks.iter().map(|(length, look)| run(*length, look, front(look, cx))).collect();
                let width = if piece.wide { cell * 2. } else { cell };
                (piece.col, text.shape_line(piece.text.into(), console::FONT_SIZE, &runs, Some(width)))
            })
            .collect(),
        drawn: row
            .drawn
            .into_iter()
            .filter_map(|(col, char, look)| Some((col, boxes::shape(char)?, front(&look, cx))))
            .collect(),
    }
}

impl Grid {
    pub fn forget(&mut self) {
        self.rows.clear();
    }

    pub fn changed(&mut self, rows: impl IntoIterator<Item = u16>) {
        for row in rows {
            if let Some(row) = self.rows.get_mut(usize::from(row)) {
                *row = None;
            }
        }
    }

    /// Lays out the rows that changed and gives all of them.
    pub fn rows(
        &mut self,
        lines: &[Vec<TerminalRun>],
        cell: Pixels,
        window: &Window,
        cx: &App,
    ) -> Vec<Option<Rc<Painted>>> {
        let look = Design::global(cx).look;
        if self.look != Some(look) {
            self.look = Some(look);
            self.rows.clear();
            self.known.clear();
        }
        self.rows.resize(lines.len(), None);
        for (slot, runs) in self.rows.iter_mut().zip(lines) {
            if slot.is_some() {
                continue;
            }
            let mut hasher = DefaultHasher::new();
            for run in runs {
                (&run.text, run.fg, run.bg, run.style).hash(&mut hasher);
            }
            let row = self.known.entry(hasher.finish()).or_insert_with(|| Rc::new(layout(runs, cell, window, cx)));
            *slot = Some(row.clone());
        }
        if self.known.len() > lines.len() * 4 + 64 {
            self.known.retain(|_, row| Rc::strong_count(row) > 1);
        }
        self.rows.clone()
    }
}

/// Everything for one frame.
pub struct Picture {
    pub origin: Point<Pixels>,
    pub cell: Pixels,
    pub rows: Vec<Option<Rc<Painted>>>,
    pub selected: Vec<(u16, u16, u16)>,
    pub cursor: Option<Cursor>,
    /// The letters that the input method did not give yet, at the cursor.
    pub pending: Option<ShapedLine>,
    /// The part of the history that is on screen, from 0 to 1.
    pub thumb: Option<(f32, f32)>,
}

pub struct Cursor {
    pub col: u16,
    pub row: u16,
    pub cells: u16,
    pub focused: bool,
    /// The character under the cursor, in the color of the background.
    pub under: Option<ShapedLine>,
}

/// The character that a block cursor covers.
pub fn under_cursor(char: char, window: &Window, cx: &App) -> ShapedLine {
    let look = Look { fg: None, bg: None, style: 0 };
    let text = char.to_string();
    let runs = [run(text.len(), &look, cx.colors().pane)];
    window.text_system().shape_line(text.into(), console::FONT_SIZE, &runs, None)
}

pub fn pending(text: &str, window: &Window, cx: &App) -> ShapedLine {
    let look = Look { fg: None, bg: None, style: UNDERLINE };
    let runs = [run(text.len(), &look, cx.colors().text)];
    window.text_system().shape_line(text.to_string().into(), console::FONT_SIZE, &runs, None)
}

impl Picture {
    /// The edges fall on whole pixels of the screen, so two cells of one color show no line between them.
    fn area(&self, col: u16, row: u16, count: u16, window: &Window) -> Bounds<Pixels> {
        let scale = window.scale_factor();
        let snap = |value: Pixels| px((value * scale).as_f32().round() / scale);
        let left = snap(self.origin.x + self.cell * f32::from(col));
        let right = snap(self.origin.x + self.cell * f32::from(col + count));
        let top = snap(self.origin.y + LINE * f32::from(row));
        let bottom = snap(self.origin.y + LINE * f32::from(row + 1));
        Bounds::from_corners(point(left, top), point(right, bottom))
    }

    pub fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let c = *cx.colors();
        for (index, row) in self.rows.iter().enumerate() {
            let Some(row) = row else { continue };
            for (col, count, color) in &row.backs {
                window.paint_quad(fill(self.area(*col, index as u16, *count, window), *color));
            }
        }
        for (row, from, to) in &self.selected {
            window.paint_quad(fill(self.area(*from, *row, to - from, window), c.selection));
        }
        for (index, row) in self.rows.iter().enumerate() {
            let Some(row) = row else { continue };
            for (col, shape, color) in &row.drawn {
                paint_shape(self.area(*col, index as u16, 1, window), *shape, *color, window);
            }
            for (col, line) in &row.texts {
                self.text(line, *col, index as u16, window, cx);
            }
        }
        if let Some(cursor) = &self.cursor {
            self.paint_cursor(cursor, window, cx);
        }
        if let Some((from, to)) = self.thumb {
            let height = (bounds.size.height * (to - from)).max(px(24.));
            let top = bounds.top() + (bounds.size.height - height) * from.min(1.);
            let at = Bounds::new(point(bounds.right() - px(6.), top), size(px(4.), height));
            window.paint_quad(fill(at, c.line_strong).corner_radii(px(2.)));
        }
    }

    fn text(&self, line: &ShapedLine, col: u16, row: u16, window: &mut Window, cx: &mut App) {
        let at = point(self.origin.x + self.cell * f32::from(col), self.area(col, row, 1, window).top());
        let _ = line.paint(at, LINE, TextAlign::Left, None, window, cx);
    }

    fn paint_cursor(&self, cursor: &Cursor, window: &mut Window, cx: &mut App) {
        let c = *cx.colors();
        let at = self.area(cursor.col, cursor.row, cursor.cells, window);
        if let Some(pending) = &self.pending {
            let back = Bounds::new(at.origin, size(pending.width(), LINE));
            window.paint_quad(fill(back, c.pane));
            self.text(pending, cursor.col, cursor.row, window, cx);
        } else if cursor.focused {
            window.paint_quad(fill(at, c.text).corner_radii(px(1.)));
            if let Some(under) = &cursor.under {
                self.text(under, cursor.col, cursor.row, window, cx);
            }
        } else {
            window.paint_quad(outline(at, c.text_faint, BorderStyle::Solid));
        }
    }
}

fn paint_shape(cell: Bounds<Pixels>, shape: Shape, color: Hsla, window: &mut Window) {
    let scale = window.scale_factor();
    let snap = |value: Pixels| px((value * scale).as_f32().round() / scale);
    let light = px((scale.round().max(1.)) / scale);
    let center = point(snap(cell.center().x - light / 2.), snap(cell.center().y - light / 2.));
    match shape {
        Shape::Block([left, top, right, bottom], opacity) => {
            let from = point(snap(cell.left() + cell.size.width * left), snap(cell.top() + cell.size.height * top));
            let to = point(snap(cell.left() + cell.size.width * right), snap(cell.top() + cell.size.height * bottom));
            window.paint_quad(fill(Bounds::from_corners(from, to), color.opacity(opacity)));
        }
        Shape::Lines([up, right, down, left]) => {
            let heavy = up.max(right).max(down).max(left) > 1;
            let thick = if heavy { light * 2. } else { light };
            let (x, y) = (center.x, center.y);
            if left > 0 || right > 0 {
                let from = if left > 0 { cell.left() } else { x };
                let to = if right > 0 { cell.right() } else { x + thick };
                window.paint_quad(fill(Bounds::from_corners(point(from, y), point(to, y + thick)), color));
            }
            if up > 0 || down > 0 {
                let from = if up > 0 { cell.top() } else { y };
                let to = if down > 0 { cell.bottom() } else { y + thick };
                window.paint_quad(fill(Bounds::from_corners(point(x, from), point(x + thick, to)), color));
            }
        }
        Shape::Corner([up, right, _, _]) => {
            let (up, right) = (up > 0, right > 0);
            let (left_edge, right_edge) =
                if right { (center.x, cell.right()) } else { (cell.left(), center.x + light) };
            let (top_edge, bottom_edge) = if up { (cell.top(), center.y + light) } else { (center.y, cell.bottom()) };
            let at = Bounds::from_corners(point(left_edge, top_edge), point(right_edge, bottom_edge));
            let none = px(0.);
            let radius = cell.size.width * 0.5;
            let radii = Corners {
                top_left: if !up && right { radius } else { none },
                top_right: if !up && !right { radius } else { none },
                bottom_right: if up && !right { radius } else { none },
                bottom_left: if up && right { radius } else { none },
            };
            let edges = Edges {
                top: if up { none } else { light },
                bottom: if up { light } else { none },
                left: if right { light } else { none },
                right: if right { none } else { light },
            };
            window.paint_quad(quad(at, radii, transparent_black(), edges, color, BorderStyle::Solid));
        }
    }
}
