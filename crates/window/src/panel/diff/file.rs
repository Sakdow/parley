//! A file of a diff, ready to draw: its lines and the parts that the diff leaves out.

use protocol::{DiffLine, FileDiff, FileStatus};
use std::sync::Arc;
use ui::{
    code::{LineKind, Painter, Runs, language_of},
    prelude::SharedString,
};

/// Git shows three lines around a change. Fewer lines at the end mean the end of the file.
const AROUND: usize = 3;
/// A minified file has lines that no screen can show.
const LONGEST: usize = 2_000;

#[derive(Debug, Clone, PartialEq)]
pub struct CodeLine {
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: SharedString,
}

impl CodeLine {
    pub fn kind(&self) -> LineKind {
        match (self.old, self.new) {
            (Some(_), None) => LineKind::Removed,
            (None, Some(_)) => LineKind::Added,
            _ => LineKind::Same,
        }
    }
}

/// Lines without a change that the diff does not contain.
#[derive(Debug, Clone, PartialEq)]
pub struct Gap {
    pub old: u32,
    pub new: u32,
    /// `None` at the end: only the file knows how many lines remain.
    pub count: Option<u32>,
    /// The function or the class around the lines below.
    pub context: SharedString,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Lines(Vec<CodeLine>),
    Gap(Gap),
}

/// A block of the diff, as git gives it: where it starts in the file after the change, and what is around it.
#[derive(Debug, Clone, PartialEq)]
pub struct Start {
    pub block: u32,
    pub line: u32,
    pub context: SharedString,
}

#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub path: SharedString,
    pub old_path: Option<SharedString>,
    pub status: FileStatus,
    pub added: u32,
    pub removed: u32,
    pub binary: bool,
    pub cut: bool,
    pub blocks: Vec<Block>,
    pub starts: Vec<Start>,
}

/// The colors of the lines of each block.
pub type Colors = Arc<[Vec<Runs>]>;

impl File {
    pub fn new(diff: FileDiff) -> Self {
        let mut blocks = Vec::with_capacity(diff.hunks.len() * 2 + 1);
        let mut starts = Vec::with_capacity(diff.hunks.len());
        let (mut old, mut new) = (1, 1);
        for hunk in diff.hunks {
            let first_old = hunk.lines.iter().find_map(|line| line.old).unwrap_or(old);
            let first_new = hunk.lines.iter().find_map(|line| line.new).unwrap_or(new);
            let count = first_old.saturating_sub(old).min(first_new.saturating_sub(new));
            if count > 0 {
                blocks.push(Block::Gap(Gap { old, new, count: Some(count), context: hunk.context.clone().into() }));
            }
            starts.push(Start { block: blocks.len() as u32, line: hunk.new_start, context: hunk.context.into() });
            old = hunk.lines.iter().rev().find_map(|line| line.old).map_or(old, |last| last + 1);
            new = hunk.lines.iter().rev().find_map(|line| line.new).map_or(new, |last| last + 1);
            blocks.push(Block::Lines(hunk.lines.into_iter().map(code_line).collect()));
        }
        let goes_on = matches!(diff.status, FileStatus::Modified | FileStatus::Renamed);
        if goes_on && blocks.last().is_some_and(ends_with_context) {
            blocks.push(Block::Gap(Gap { old, new, count: None, context: SharedString::default() }));
        }
        Self {
            path: diff.path.into(),
            old_path: diff.old_path.map(Into::into),
            status: diff.status,
            added: diff.added,
            removed: diff.removed,
            binary: diff.binary,
            cut: diff.cut,
            blocks,
            starts,
        }
    }

    pub fn line(&self, block: u32, line: u32) -> Option<&CodeLine> {
        match self.blocks.get(block as usize)? {
            Block::Lines(lines) => lines.get(line as usize),
            Block::Gap(_) => None,
        }
    }

    pub fn start(&self, block: u32) -> Option<&Start> {
        self.starts.iter().find(|start| start.block == block)
    }

    pub fn gap(&self, block: u32) -> Option<&Gap> {
        match self.blocks.get(block as usize)? {
            Block::Gap(gap) => Some(gap),
            Block::Lines(_) => None,
        }
    }

    /// Puts the lines of a gap in its place. `text` is the file after the change.
    pub fn unfold(&mut self, block: u32, text: &str) {
        let Some(Block::Gap(gap)) = self.blocks.get(block as usize) else { return };
        let count = gap.count.unwrap_or(u32::MAX) as usize;
        let lines = text.lines().skip(gap.new as usize - 1).take(count).enumerate().map(|(index, text)| CodeLine {
            old: Some(gap.old + index as u32),
            new: Some(gap.new + index as u32),
            text: readable(text),
        });
        self.blocks[block as usize] = Block::Lines(lines.collect());
    }

    /// The colors read the file as it was for the removed lines, and as it is for the others.
    pub fn paint(&self, painter: &mut Painter) -> Colors {
        let language = language_of(&self.path);
        let blocks = || {
            self.blocks.iter().map(|block| match block {
                Block::Lines(lines) => lines.as_slice(),
                Block::Gap(_) => &[],
            })
        };
        let mut side = |leave: LineKind| {
            let mut text = String::new();
            for line in blocks().flatten().filter(|line| line.kind() != leave) {
                text.push_str(&line.text);
                text.push('\n');
            }
            painter.paint(language, &text).into_iter()
        };
        let mut new = side(LineKind::Removed);
        let has_removed = blocks().flatten().any(|line| line.kind() == LineKind::Removed);
        let mut old = has_removed.then(|| side(LineKind::Added));
        let colors = blocks().map(|lines| {
            let colors = lines.iter().map(|line| match line.kind() {
                LineKind::Added => new.next(),
                LineKind::Removed => old.as_mut().and_then(Iterator::next),
                LineKind::Same => {
                    if let Some(old) = &mut old {
                        old.next();
                    }
                    new.next()
                }
            });
            colors.map(Option::unwrap_or_default).collect()
        });
        colors.collect()
    }
}

fn code_line(line: DiffLine) -> CodeLine {
    CodeLine { old: line.old, new: line.new, text: readable(&line.text) }
}

fn ends_with_context(block: &Block) -> bool {
    match block {
        Block::Lines(lines) => lines.iter().rev().take_while(|line| line.kind() == LineKind::Same).count() >= AROUND,
        Block::Gap(_) => false,
    }
}

/// The text engine draws nothing for a tab.
fn readable(text: &str) -> SharedString {
    let text = text.trim_end_matches('\r');
    if text.len() <= LONGEST && !text.contains('\t') {
        return text.to_string().into();
    }
    let end = text.char_indices().nth(LONGEST).map_or(text.len(), |(end, _)| end);
    let mut short = text[..end].replace('\t', "    ");
    if end < text.len() {
        short.push('…');
    }
    short.into()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use protocol::Hunk;
    use ui::prelude::test;

    /// `" a"` is a line that stays, `"+a"` an added one and `"-a"` a removed one.
    pub fn hunk(old_start: u32, new_start: u32, context: &str, lines: &[&str]) -> Hunk {
        let (mut old, mut new) = (old_start, new_start);
        let lines = lines.iter().map(|line| {
            let (mark, text) = line.split_at(1);
            let has = (mark != "+", mark != "-");
            let line = DiffLine { old: has.0.then_some(old), new: has.1.then_some(new), text: text.into() };
            old += u32::from(has.0);
            new += u32::from(has.1);
            line
        });
        Hunk { old_start, new_start, context: context.into(), lines: lines.collect() }
    }

    pub fn diff(path: &str, hunks: Vec<Hunk>) -> FileDiff {
        let lines = || hunks.iter().flat_map(|hunk| &hunk.lines);
        FileDiff {
            path: path.into(),
            old_path: None,
            status: FileStatus::Modified,
            added: lines().filter(|line| line.old.is_none()).count() as u32,
            removed: lines().filter(|line| line.new.is_none()).count() as u32,
            hunks,
            binary: false,
            cut: false,
        }
    }

    fn two_hunks() -> File {
        File::new(diff(
            "a.py",
            vec![
                hunk(3, 3, "", &[" c", "-d", "+D", "+E", " e"]),
                hunk(12, 13, "def g():", &[" l", "-m", " n", " o", " p"]),
            ],
        ))
    }

    #[test]
    fn the_lines_between_the_hunks_are_gaps() {
        let file = two_hunks();
        let gaps: Vec<_> = (0..file.blocks.len() as u32).map(|block| file.gap(block).cloned()).collect();
        assert_eq!(gaps[0], Some(Gap { old: 1, new: 1, count: Some(2), context: "".into() }));
        assert_eq!(gaps[2], Some(Gap { old: 6, new: 7, count: Some(6), context: "def g():".into() }));
        assert_eq!(gaps[4], Some(Gap { old: 17, new: 17, count: None, context: "".into() }));
    }

    #[test]
    fn a_hunk_that_stops_before_three_lines_ends_the_file() {
        let file = File::new(diff("a.py", vec![hunk(1, 1, "", &["-a", "+b", " c", " d"])]));
        assert_eq!(file.blocks.len(), 1);
    }

    #[test]
    fn a_new_file_has_no_gap() {
        let mut new = diff("a.py", vec![hunk(0, 1, "", &["+a", "+b", "+c", "+d"])]);
        new.status = FileStatus::Added;
        assert_eq!(File::new(new).blocks.len(), 1);
    }

    #[test]
    fn a_gap_takes_its_lines_from_the_new_file() {
        let mut file = two_hunks();
        let text: String = (1..=20).map(|n| format!("line {n}\n")).collect();
        file.unfold(2, &text);
        file.unfold(4, &text);
        assert_eq!(file.line(2, 0), Some(&CodeLine { old: Some(6), new: Some(7), text: "line 7".into() }));
        assert_eq!(file.line(2, 5).map(|line| line.new), Some(Some(12)));
        assert_eq!(file.line(2, 6), None);
        assert_eq!(file.line(4, 3).map(|line| line.text.clone()), Some("line 20".into()));
    }

    #[test]
    fn each_line_has_the_colors_of_its_side() {
        let lines = ["-x = 'old'", "+x = 'new'", "+y = 12", " # end"];
        let file = File::new(diff("a.py", vec![hunk(1, 1, "", &lines)]));
        let mut painter = Painter::new(ui::prelude::component::highlighter::HighlightTheme::default_dark());
        let colors = file.paint(&mut painter);
        assert_eq!(colors[0].len(), 4);
        let text = |line: usize, part: usize| &lines[line][1..][colors[0][line][part].range()];
        let last = |line: usize| text(line, colors[0][line].len() - 1);
        assert_eq!((last(0), last(1), last(2), last(3)), ("'old'", "'new'", "12", "# end"));
    }

    #[test]
    fn a_line_has_no_tab_and_a_limit() {
        assert_eq!(readable("\tif a {\r").as_ref(), "    if a {");
        assert_eq!(readable(&"é".repeat(5_000)).chars().count(), LONGEST + 1);
    }
}
