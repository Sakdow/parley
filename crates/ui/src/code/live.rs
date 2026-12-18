//! The colors of a text that the user changes. The thread of the window never parses: each change goes to the background
//! pool, and the colors of the last frame move with the text until the new ones arrive.

use super::grammar::{self, Change, Grammar};
use gpui_kit::{
    BackgroundExecutor, Context, HighlightStyle, SharedString, Task, Window,
    component::input::{
        EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, InputHighlighterFactory, Rope,
        RopeExt as _,
    },
};
use std::{cell::RefCell, mem, ops::Range, rc::Rc};

/// The colored parts that stay after their frame. A screen has fewer than one thousand.
const SEEN: usize = 8_000;
/// The longest change that takes the color of the text before it: one letter.
const LETTER: usize = 4;

/// Gives its colors to an editor. Call it one time, before its first frame.
pub fn color(editor: &mut EditorState, cx: &mut Context<EditorState>) {
    let factory: InputHighlighterFactory =
        Rc::new(|language| Grammar::name(language).map(|language| Box::new(Live::new(language)) as _));
    editor.set_highlighter_factory(factory, cx);
}

struct Live {
    language: SharedString,
    state: Rc<RefCell<State>>,
    pool: Option<BackgroundExecutor>,
    reading: Task<()>,
}

#[derive(Default)]
struct State {
    /// `None` while the background pool has it.
    grammar: Option<Grammar>,
    /// The changes that the grammar does not know.
    changes: Vec<Change>,
    is_reading: bool,
    seen: Seen,
    folds: Vec<FoldRange>,
}

impl Live {
    fn new(language: SharedString) -> Self {
        Self { language, state: Rc::default(), pool: None, reading: Task::ready(()) }
    }

    fn change(&mut self, change: Change) {
        let mut state = self.state.borrow_mut();
        match &change.edit {
            Some(edit) => {
                state.seen.shift(edit);
                shift(&mut state.folds, edit);
            }
            None => {
                state.seen = Seen::default();
                state.folds.clear();
            }
        }
        state.changes.push(change);
    }

    /// Starts the work, or leaves the changes to the work that runs.
    fn read(&mut self, folding: bool, cx: &mut Context<EditorState>) {
        if mem::replace(&mut self.state.borrow_mut().is_reading, true) {
            return;
        }
        self.pool = Some(cx.background_executor().clone());
        let (state, language) = (self.state.clone(), self.language.clone());
        self.reading = cx.spawn(async move |editor, cx| {
            let is_first = state.borrow().grammar.is_none();
            let folds = loop {
                let (grammar, changes) = {
                    let mut state = state.borrow_mut();
                    (state.grammar.take(), mem::take(&mut state.changes))
                };
                let language = language.clone();
                let work = cx.background_executor().spawn(async move {
                    let mut grammar = grammar.unwrap_or_else(|| Grammar::take(&language));
                    grammar.follow(&changes);
                    let folds = if folding { grammar.folds() } else { Vec::new() };
                    (grammar, folds)
                });
                let (grammar, folds) = work.await;
                let mut state = state.borrow_mut();
                state.grammar = Some(grammar);
                if state.changes.is_empty() {
                    state.is_reading = false;
                    break (state.folds != folds).then(|| mem::replace(&mut state.folds, folds));
                }
            };
            let _ = editor.update(cx, |editor, cx| {
                match folds {
                    Some(_) => editor.apply_highlighter_fold_candidates(state.borrow().folds.clone(), cx),
                    None => cx.notify(),
                }
                if is_first {
                    // The next file of this language finds its grammar ready.
                    grammar::warm([language], cx);
                }
            });
        });
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        if let (Some(grammar), Some(pool)) = (self.state.borrow_mut().grammar.take(), &self.pool) {
            pool.spawn(async move { grammar.give_back() }).detach();
        }
    }
}

impl InputHighlighter for Live {
    fn language(&self) -> SharedString {
        self.language.clone()
    }

    fn update(
        &mut self,
        edit: Option<InputEdit>,
        text: &Rope,
        folding: bool,
        _: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        self.change(Change { edit, text: text.clone() });
        self.read(folding, cx);
    }

    fn update_batch(
        &mut self,
        edits: &[(InputEdit, Rope)],
        folding: bool,
        _: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        for (edit, text) in edits {
            self.change(Change { edit: Some(*edit), text: text.clone() });
        }
        self.read(folding, cx);
    }

    fn styles(
        &self,
        range: &Range<usize>,
        resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut state = self.state.borrow_mut();
        let Some(grammar) = state.grammar.as_ref().filter(|_| !state.is_reading) else {
            return state.seen.colors(range);
        };
        let styles = grammar.styles(range, resolver);
        state.seen.keep(range, &styles);
        styles
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        self.state.borrow().folds.clone()
    }

    fn fold_ranges_for_edit(&self, range: Range<usize>, text: &Rope) -> Vec<FoldRange> {
        let first = text.offset_to_point(range.start).row;
        let last = text.offset_to_point(range.end.min(text.len())).row;
        let state = self.state.borrow();
        state.folds.iter().filter(|fold| fold.start_line <= last && fold.end_line >= first).copied().collect()
    }
}

fn moved(at: usize, from: usize, to: usize) -> usize {
    (at + to).saturating_sub(from)
}

/// The folds of the rows after a change move with them. A fold around the change grows with it.
fn shift(folds: &mut Vec<FoldRange>, edit: &InputEdit) {
    let (first, old, new) = (edit.start_position.row, edit.old_end_position.row, edit.new_end_position.row);
    if old == new {
        return;
    }
    folds.retain_mut(|fold| {
        if fold.start_line > old {
            fold.start_line = moved(fold.start_line, old, new);
        } else if fold.start_line > first {
            return false;
        }
        if fold.end_line > old {
            fold.end_line = moved(fold.end_line, old, new);
        } else if fold.end_line > first {
            fold.end_line = new;
        }
        fold.end_line > fold.start_line
    });
}

/// The colors of the last frames, in the order of the text. A text without a style is not in it.
#[derive(Default)]
struct Seen(Vec<(Range<usize>, HighlightStyle)>);

impl Seen {
    fn places(&self, range: &Range<usize>) -> Range<usize> {
        let from = self.0.partition_point(|(part, _)| part.end <= range.start);
        let to = self.0.partition_point(|(part, _)| part.start < range.end);
        from..to.max(from)
    }

    fn keep(&mut self, range: &Range<usize>, styles: &[(Range<usize>, HighlightStyle)]) {
        if self.0.len() > SEEN {
            self.0.clear();
        }
        let places = self.places(range);
        let colored = styles.iter().filter(|(_, style)| *style != HighlightStyle::default());
        self.0.splice(places, colored.cloned());
    }

    fn colors(&self, range: &Range<usize>) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut colors = Vec::new();
        let mut at = range.start;
        for (part, style) in &self.0[self.places(range)] {
            let part = part.start.max(at)..part.end.min(range.end);
            if part.start > at {
                colors.push((at..part.start, HighlightStyle::default()));
            }
            if part.start < part.end {
                at = part.end;
                colors.push((part, *style));
            }
        }
        if at < range.end {
            colors.push((at..range.end, HighlightStyle::default()));
        }
        colors
    }

    /// A letter after a colored word has the color of this word until the next parse.
    fn shift(&mut self, edit: &InputEdit) {
        let InputEdit { start_byte: start, old_end_byte: old, new_end_byte: new, .. } = *edit;
        let is_letter = start == old && new - start <= LETTER;
        for (part, _) in &mut self.0 {
            if part.start >= old {
                part.start = moved(part.start, old, new);
            } else if part.start > start {
                part.start = new;
            }
            if part.end > old || (part.end == old && is_letter) {
                part.end = moved(part.end, old, new);
            } else if part.end > start {
                part.end = start;
            }
        }
        self.0.retain(|(part, _)| part.start < part.end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{component::input::Point, red};

    /// Replaces `old` bytes at `start` by `new` bytes, on one row.
    fn edit(start: usize, old: usize, new: usize) -> InputEdit {
        let point = |column| Point { row: 0, column };
        InputEdit {
            start_byte: start,
            old_end_byte: start + old,
            new_end_byte: start + new,
            start_position: point(start),
            old_end_position: point(start + old),
            new_end_position: point(start + new),
        }
    }

    fn seen(parts: &[Range<usize>]) -> Seen {
        let style = HighlightStyle { color: Some(red()), ..HighlightStyle::default() };
        Seen(parts.iter().map(|part| (part.clone(), style)).collect())
    }

    fn after(change: InputEdit) -> Vec<Range<usize>> {
        let mut seen = seen(&[0..4, 6..9, 12..20]);
        seen.shift(&change);
        seen.0.into_iter().map(|(part, _)| part).collect()
    }

    #[test]
    fn the_colors_move_with_the_text() {
        assert_eq!(after(edit(5, 0, 1)), [0..4, 7..10, 13..21]);
        assert_eq!(after(edit(7, 1, 0)), [0..4, 6..8, 11..19]);
        assert_eq!(after(edit(2, 12, 0)), [0..2, 2..8]);
        assert!(after(edit(0, 20, 5)).is_empty());
    }

    #[test]
    fn a_letter_takes_the_color_of_its_word_and_a_long_text_does_not() {
        assert_eq!(after(edit(4, 0, 1)), [0..5, 7..10, 13..21]);
        assert_eq!(after(edit(6, 0, 1)), [0..4, 7..10, 13..21]);
        assert_eq!(after(edit(4, 0, 400)), [0..4, 406..409, 412..420]);
    }

    #[test]
    fn the_colors_cover_the_whole_range() {
        let colors = seen(&[0..4, 6..9, 12..20]).colors(&(2..14));
        let parts: Vec<_> = colors.iter().map(|(part, style)| (part.clone(), style.color.is_some())).collect();
        assert_eq!(parts, [(2..4, true), (4..6, false), (6..9, true), (9..12, false), (12..14, true)]);
        assert_eq!(Seen::default().colors(&(3..9)), [(3..9, HighlightStyle::default())]);
    }

    #[test]
    fn a_frame_replaces_the_colors_of_its_range_only() {
        let mut seen = seen(&[0..4, 6..9, 12..20]);
        seen.keep(&(5..11), &[(5..11, HighlightStyle::default())]);
        assert_eq!(seen.0.iter().map(|(part, _)| part.clone()).collect::<Vec<_>>(), [0..4, 12..20]);
    }

    #[test]
    fn the_folds_follow_their_rows() {
        let rows = |first, old, new| {
            let mut edit = edit(0, 0, 0);
            (edit.start_position.row, edit.old_end_position.row, edit.new_end_position.row) = (first, old, new);
            let mut folds = vec![FoldRange::new(0, 9), FoldRange::new(2, 4), FoldRange::new(6, 8)];
            shift(&mut folds, &edit);
            folds.iter().map(|fold| (fold.start_line, fold.end_line)).collect::<Vec<_>>()
        };
        assert_eq!(rows(5, 5, 7), [(0, 11), (2, 4), (8, 10)]);
        assert_eq!(rows(3, 3, 4), [(0, 10), (2, 5), (7, 9)]);
        assert_eq!(rows(1, 5, 1), [(0, 5), (2, 4)]);
    }
}
