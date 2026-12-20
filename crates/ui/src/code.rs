//! Lines of code with their colors. A list shows only the lines on screen, so a file of one hundred
//! thousand lines costs the same as a short one.

pub mod block;
pub(crate) mod context;
mod folds;
mod grammar;
mod ink;
mod live;

pub use grammar::warm;
pub use ink::{Run, styled};
pub use live::color;

use crate::{Layout as _, Tokens as _, Type as _, size, style::text as text_px};
use gpui_kit::{
    App, Div, HighlightStyle, SharedString, Stateful, StyledText, component::highlighter::HighlightTheme, div,
    prelude::*, px,
};
use grammar::Grammar;
use ropey::Rope;
use std::{collections::HashMap, sync::Arc};

/// The colors of one line, by byte range in that line.
pub type Runs = Arc<[Run]>;

/// Gives their colors to many texts. Only the background pool uses it.
pub struct Painter {
    theme: Arc<HighlightTheme>,
    grammars: HashMap<&'static str, Option<Grammar>>,
}

impl Painter {
    pub fn new(theme: Arc<HighlightTheme>) -> Self {
        Self { theme, grammars: HashMap::new() }
    }

    /// The colors of each line.
    pub fn paint(&mut self, language: &'static str, text: &str) -> Vec<Runs> {
        let grammar = self.grammars.entry(language).or_insert_with(|| take(language));
        paint(grammar.as_mut(), text, &self.theme)
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        self.grammars.drain().filter_map(|(_, grammar)| grammar).for_each(Grammar::give_back);
    }
}

/// The colors of each line of a text. It can take some milliseconds, so a screen calls it on the
/// background pool and shows the text without colors before.
pub fn highlight(language: &str, text: &str, theme: &HighlightTheme) -> Vec<Runs> {
    let mut grammar = take(language);
    let lines = paint(grammar.as_mut(), text, theme);
    grammar.into_iter().for_each(Grammar::give_back);
    lines
}

fn take(language: &str) -> Option<Grammar> {
    Grammar::name(language).map(|name| Grammar::take(&name))
}

fn paint(grammar: Option<&mut Grammar>, text: &str, theme: &HighlightTheme) -> Vec<Runs> {
    let Some(grammar) = grammar else { return text.split('\n').map(|_| Runs::default()).collect() };
    grammar.read(&Rope::from_str(text));
    let mut lines: Vec<Vec<Run>> = vec![Vec::new()];
    let mut starts = vec![0];
    for (at, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(at + 1);
            lines.push(Vec::new());
        }
    }
    let mut line = 0;
    for (range, style) in grammar.styles(&(0..text.len()), theme) {
        if style == HighlightStyle::default() {
            continue;
        }
        while line + 1 < starts.len() && starts[line + 1] <= range.start {
            line += 1;
        }
        let mut at = line;
        while at < starts.len() && starts[at] < range.end {
            let end = starts.get(at + 1).map_or(text.len(), |next| next - 1);
            let piece = range.start.max(starts[at])..range.end.min(end);
            if piece.start < piece.end {
                lines[at].push(Run::new(piece.start - starts[at]..piece.end - starts[at], style));
            }
            at += 1;
        }
    }
    lines.into_iter().map(Into::into).collect()
}

/// The language of a file, as the highlighter names it.
pub fn language_of(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or(path);
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    match (name, extension) {
        ("Makefile", _) | (_, "mk") => "make",
        ("Cargo.lock", _) | (_, "toml") => "toml",
        (_, "ts" | "mts" | "cts") => "typescript",
        (_, "tsx" | "jsx") => "tsx",
        (_, "js" | "mjs" | "cjs") => "javascript",
        (_, "py" | "pyi") => "python",
        (_, "go") => "go",
        (_, "rs") => "rust",
        (_, "sh" | "bash" | "zsh") | (".envrc", _) => "bash",
        (_, "css" | "scss") => "css",
        (_, "html" | "vue" | "svelte") => "html",
        (_, "json" | "jsonc") => "json",
        (_, "md" | "mdx") => "markdown",
        (_, "sql") => "sql",
        (_, "yml" | "yaml") => "yaml",
        (_, "diff" | "patch") => "diff",
        _ => "text",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Same,
    Added,
    Removed,
}

/// One line as the diff and the file views draw it.
pub struct Line {
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub kind: LineKind,
    pub text: SharedString,
    pub runs: Option<Runs>,
    /// The diff shows two columns of numbers.
    pub both: bool,
    pub lit: bool,
}

const NUMBER_WIDTH: f32 = 36.;
const WRAPPED_NUMBER_WIDTH: f32 = 34.;

/// The height is always the same, so the list can find a line without a layout.
pub fn line(id: usize, line: Line, cx: &App) -> Stateful<Div> {
    let c = cx.colors();
    frame(id, &line, NUMBER_WIDTH, cx)
        .min_w_full()
        .h(px(size::CODE_LINE))
        .child(div().flex_none().whitespace_nowrap().pl(px(14.)).pr(px(24.)).text_color(c.text).child(colored(line)))
}

/// A line that goes on below when it is too long, for a list with items of different heights.
pub fn wrapped(id: usize, line: Line, cx: &App) -> Stateful<Div> {
    let c = cx.colors();
    frame(id, &line, WRAPPED_NUMBER_WIDTH, cx)
        .w_full()
        .min_h(px(size::CODE_LINE))
        .child(div().fill().whitespace_normal().pl(px(14.)).pr(px(12.)).text_color(c.text).child(colored(line)))
}

fn colored(line: Line) -> StyledText {
    let text = StyledText::new(line.text);
    match &line.runs {
        Some(runs) => text.with_highlights(styled(runs)),
        None => text,
    }
}

/// The mark of the change and the numbers.
fn frame(id: usize, line: &Line, width: f32, cx: &App) -> Stateful<Div> {
    let c = cx.colors();
    let (back, mark) = match line.kind {
        LineKind::Same => (None, None),
        LineKind::Added => (Some(c.added_back), Some(c.added)),
        LineKind::Removed => (Some(c.removed_back), Some(c.removed)),
    };
    let number = |value: Option<u32>| {
        div()
            .w(px(width))
            .flex_none()
            .text_right()
            .text_size(text_px(11.5))
            .text_color(c.text_faint.opacity(0.8))
            .children(value.map(|n| n.to_string()))
    };
    div()
        .id(id)
        .type_code()
        .flex()
        .when_some(back, |el, back| el.bg(back))
        .when(line.lit, |el| el.bg(c.selection))
        .child(div().w(px(3.)).flex_none().when_some(mark, |el, mark| el.bg(mark)))
        .when(line.both, |el| el.child(number(line.old)))
        .child(number(line.new))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_has_its_own_colors() {
        let text = "fn main() {\n    let a = \"é\";\n}\n/* one\ntwo */\n";
        let lines = highlight("rust", text, &HighlightTheme::default_dark());
        assert_eq!(lines.len(), 6);
        for (line, runs) in text.split('\n').zip(&lines) {
            for range in runs.iter().map(Run::range) {
                assert!(
                    line.is_char_boundary(range.start) && line.is_char_boundary(range.end) && range.end <= line.len()
                );
            }
        }
        assert!(!lines[0].is_empty() && !lines[1].is_empty());
        assert!(!lines[3].is_empty() && !lines[4].is_empty(), "a comment on two lines has its color on both");
    }

    #[test]
    fn a_parser_that_serves_again_gives_the_same_colors() {
        let theme = HighlightTheme::default_dark();
        let mut painter = Painter::new(theme.clone());
        for text in ["def a():\n    return \"one\"  # two\n", "x = 1\n", "class B:\n    pass\n\n\nprint('c')\n"] {
            assert_eq!(painter.paint("python", text), highlight("python", text, &theme));
        }
    }

    #[test]
    fn a_path_gives_its_language() {
        assert_eq!(language_of("src/a.test.ts"), "typescript");
        assert_eq!(language_of("Makefile"), "make");
        assert_eq!(language_of("LICENSE"), "text");
    }
}
