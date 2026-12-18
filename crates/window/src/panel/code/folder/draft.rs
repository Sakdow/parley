//! The text of a proposed rule or of a wrong line, in an editor that is as high as its text.

use super::FolderView;
use crate::client::Ask as _;
use gpui_kit::component::input::{
    EditorState, GutterDecoration, GutterDecorationCollection, InputEvent, LineDecoration, LineDecorationProvider,
};
use protocol::{DecisionId, DecisionKind, RepoId};
use std::{ops::Range, rc::Rc};
use ui::{Design, prelude::*};

const MOST: usize = 24;
/// The width of a letter of the code.
const LETTER: f32 = 7.5;

pub struct Draft {
    pub decision: DecisionId,
    pub editor: Entity<EditorState>,
    /// The line that is wrong. `None` for a new rule.
    pub old: Option<String>,
    /// The answer left. The engine did not confirm it yet.
    pub sent: bool,
    strip: GutterDecorationCollection,
    _events: [Subscription; 2],
}

/// Each line of the text is new.
struct Added;

impl LineDecorationProvider for Added {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        rows.map(|row| LineDecoration::new(row).with_background(cx.colors().added_back)).collect()
    }
}

pub fn repo_of(kind: &DecisionKind) -> Option<&RepoId> {
    match kind {
        DecisionKind::Rule(rule) => Some(&rule.repo),
        DecisionKind::Stale(line) => Some(&line.repo),
        _ => None,
    }
}

impl Draft {
    pub fn new(decision: DecisionId, window: &mut Window, cx: &mut Context<FolderView>) -> Option<Self> {
        let (text, old) = match &cx.replica().decisions.get(&decision)?.kind {
            DecisionKind::Rule(rule) => (rule.text.clone(), None),
            DecisionKind::Stale(line) => (line.text.clone(), Some(line.text.clone())),
            _ => return None,
        };
        let is_rule = old.is_none();
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx)
                .language("markdown")
                .soft_wrap(true)
                .indent_guides(false)
                .active_line_only_when_focused(true)
                .line_number(is_rule)
                .folding(is_rule)
                .default_value(text);
            ui::code::color(&mut editor, cx);
            editor
        });
        let strip = editor.update(cx, |editor, cx| {
            editor.create_line_decorations_collection(Rc::new(Added), cx);
            editor.create_gutter_decorations_collection(Vec::new(), cx)
        });
        let id = decision.clone();
        let paint = move |this: &mut FolderView, cx: &mut Context<FolderView>| {
            if let Some(draft) = this.drafts.iter().find(|draft| draft.decision == id) {
                draft.paint(cx);
            }
            cx.notify();
        };
        let repaint = paint.clone();
        let events = [
            cx.subscribe(&editor, move |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    paint(this, cx);
                }
            }),
            cx.observe_global::<Design>(move |this, cx| repaint(this, cx)),
        ];
        let draft = Self { decision, editor, old, sent: false, strip, _events: events };
        draft.paint(cx);
        Some(draft)
    }

    /// The strip of the added lines goes to the end of the text.
    fn paint(&self, cx: &mut App) {
        let (end, color) = (self.editor.read(cx).text().len(), cx.colors().added);
        self.strip.set(vec![GutterDecoration::new(0..end).with_color(color)], cx);
    }

    pub fn text(&self, cx: &App) -> String {
        self.editor.read(cx).text().to_string()
    }

    /// A wrong line that did not change is still wrong.
    pub fn can_save(&self, cx: &App) -> bool {
        let text = self.text(cx);
        !self.sent && !text.trim().is_empty() && self.old.as_ref() != Some(&text)
    }

    pub fn height(&self, cx: &App) -> Pixels {
        let editor = self.editor.read(cx);
        let width = editor.text_bounds().map_or(0., |bounds| bounds.size.width.as_f32());
        let letters = if width > 0. { (width / LETTER) as usize } else { usize::MAX };
        px(rows(&editor.text().to_string(), letters.max(1)).min(MOST) as f32 * size::CODE_LINE)
    }
}

/// The rows of a text when its long lines go on below.
fn rows(text: &str, letters: usize) -> usize {
    text.split('\n').map(|line| line.chars().count().div_ceil(letters).max(1)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_takes_many_rows() {
        assert_eq!(rows("one\n\ntwo", 80), 3);
        assert_eq!(rows(&"a".repeat(170), 80), 3);
        assert_eq!(rows("", usize::MAX), 1);
    }
}
