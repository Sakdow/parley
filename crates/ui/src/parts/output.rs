//! What a command or a tool printed, in the thread.

use crate::{Layout as _, Tokens as _, Type as _, code::LineKind, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, SharedString, TestSupportExt as _, Window, div, prelude::*, px,
};
use std::sync::Arc;

type Toggle = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A long text shows `lines` lines and opens in place, because the thread is the only part that scrolls. A failed
/// command shows its end, where the error is.
#[derive(IntoElement)]
pub struct OutputBlock {
    id: ElementId,
    text: SharedString,
    lines: usize,
    tail: bool,
    is_start: bool,
    whole: Option<(bool, Toggle)>,
    actions: Vec<AnyElement>,
    kinds: Option<Arc<[LineKind]>>,
    bare: bool,
}

impl OutputBlock {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>, lines: usize) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            lines,
            tail: false,
            is_start: false,
            whole: None,
            actions: Vec::new(),
            kinds: None,
            bare: false,
        }
    }

    /// Each line of the text is one that a change adds, removes or keeps.
    pub fn change(mut self, kinds: Arc<[LineKind]>) -> Self {
        self.kinds = Some(kinds);
        self
    }

    /// The text alone, inside a [`ToolBlock`](super::ToolBlock).
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Shows the last lines in place of the first ones.
    pub fn tail(mut self) -> Self {
        self.tail = true;
        self
    }

    /// `text` is only the start of the whole one.
    pub fn start(mut self, is_start: bool) -> Self {
        self.is_start = is_start;
        self
    }

    /// Whether the whole text shows, and what the button that opens it does. Without it, a long text stays cut.
    pub fn whole(mut self, whole: bool, toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.whole = Some((whole, Box::new(toggle)));
        self
    }

    /// Buttons after the one that opens the text.
    pub fn actions(mut self, actions: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.actions.extend(actions.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl RenderOnce for OutputBlock {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let long = self.is_start || shown_lines(&self.text) > self.lines;
        let whole = self.whole.as_ref().is_some_and(|(whole, _)| *whole);
        let cut = long && !whole;
        let text = match (cut, self.tail) {
            (false, _) => self.text.clone(),
            (true, false) => self.text.lines().take(self.lines).collect::<Vec<_>>().join("\n").into(),
            (true, true) => {
                let lines: Vec<&str> = self.text.lines().collect();
                lines[lines.len().saturating_sub(self.lines)..].join("\n").into()
            }
        };
        let height = px(self.lines as f32 * size::CODE_LINE);
        let side = px(if self.bare { 12. } else { 0. });
        // A line that wraps makes the text taller than its count: the end of a cut tail stays at the bottom.
        let body = div()
            .col()
            .type_code()
            .text_color(c.text_soft)
            .when(cut, |el| el.max_h(height).overflow_hidden())
            .when(cut && self.tail, |el| el.justify_end());
        let body = match self.kinds {
            Some(kinds) => body.children(text.lines().zip(kinds.iter()).map(|(line, kind)| {
                let (sign, back) = match kind {
                    LineKind::Same => ("", None),
                    LineKind::Added => ("+", Some(c.added_back)),
                    LineKind::Removed => ("−", Some(c.removed_back)),
                };
                let sign = div().flex_none().w(px(16.)).text_color(c.text_faint).child(sign);
                let line = div().fill().min_h(px(size::CODE_LINE)).child(line.to_string());
                div().flex().px(side).when_some(back, |el, back| el.bg(back)).child(sign).child(line)
            })),
            None => body.child(div().px(side).child(text)),
        };
        let count = self.text.lines().count();
        let opener = self.whole.filter(|_| long).map(|(whole, toggle)| {
            let label = SharedString::from(match (whole, count) {
                (true, _) => "Collapse".to_string(),
                (false, 2..) if !self.is_start => format!("Show {count} lines"),
                (false, _) => "Show all".to_string(),
            });
            div()
                .id("whole")
                .test_support()
                .role(gpui_kit::accesskit::Role::Button)
                .aria_label(label.clone())
                .aria_expanded(whole)
                .tab_index(0)
                .type_small()
                .text_color(c.text_faint)
                .cursor_pointer()
                .hover(move |s| s.text_color(c.text))
                .focus_visible(move |s| s.text_color(c.link))
                .on_click(toggle)
                .child(label)
        });
        let footer = (opener.is_some() || !self.actions.is_empty())
            .then(|| div().row().px(side).gap(px(10.)).children(opener).children(self.actions));
        div()
            .id(self.id)
            .test_support()
            .col()
            .when(!self.bare, |el| el.bg(c.window).rounded(px(8.)).p(px(10.)))
            .gap(px(6.))
            .child(body)
            .children(footer)
    }
}

/// The lines that a text takes once wrapped, counted with a narrow line so that a cut never hides its button.
pub fn shown_lines(text: &str) -> usize {
    const NARROW: usize = 80;
    text.lines().map(|line| line.chars().count().div_ceil(NARROW).max(1)).sum()
}
