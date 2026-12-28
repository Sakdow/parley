//! A question that Claude asked, in the conversation: the question, its choices, and what the user answered.

use super::icon;
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{App, ElementId, SharedString, TestSupportExt as _, Window, div, prelude::*, px};

#[derive(IntoElement)]
pub struct AskedQuestion {
    id: ElementId,
    question: SharedString,
    choices: Vec<(SharedString, SharedString)>,
    picked: Vec<usize>,
    own: Option<SharedString>,
}

impl AskedQuestion {
    pub fn new(id: impl Into<ElementId>, question: impl Into<SharedString>) -> Self {
        Self { id: id.into(), question: question.into(), choices: Vec::new(), picked: Vec::new(), own: None }
    }

    /// A choice: its label, then what it does.
    pub fn choice(mut self, label: impl Into<SharedString>, detail: impl Into<SharedString>) -> Self {
        self.choices.push((label.into(), detail.into()));
        self
    }

    /// The indexes of the choices that the user picked.
    pub fn picked(mut self, picked: impl IntoIterator<Item = usize>) -> Self {
        self.picked = picked.into_iter().collect();
        self
    }

    /// The answer of the user in their own words.
    pub fn own(mut self, text: impl Into<SharedString>) -> Self {
        self.own = Some(text.into()).filter(|text: &SharedString| !text.trim().is_empty());
        self
    }

    /// What the user answered, in words: the picked labels, then their own text.
    fn answer(&self) -> String {
        let picked = self.picked.iter().filter_map(|index| self.choices.get(*index)).map(|(label, _)| label.as_ref());
        let words: Vec<&str> = picked.chain(self.own.as_deref()).collect();
        if words.is_empty() { "Not answered".into() } else { words.join(", ") }
    }
}

impl RenderOnce for AskedQuestion {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let summary = format!("{} Answer: {}", self.question, self.answer());
        let unanswered = self.picked.is_empty() && self.own.is_none();
        let mark = |glyph: Option<Icon>| {
            let column = div().w(px(size::ICON_SMALL)).flex_none().flex().justify_center();
            column.children(glyph.map(|glyph| icon(glyph).size(px(size::ICON_SMALL))))
        };
        let line = |glyph: Option<Icon>| div().row().gap(px(8.)).min_w_0().child(mark(glyph));
        let choices = self.choices.into_iter().enumerate().map(|(index, (label, detail))| {
            let on = self.picked.contains(&index);
            let detail =
                (!detail.is_empty()).then(|| div().truncate().type_small().text_color(c.text_faint).child(detail));
            line(on.then_some(Icon::Check))
                .text_color(if on { c.signal_text } else { c.text_faint })
                .child(div().flex_none().text_color(if on { c.text } else { c.text_faint }).child(label))
                .children(detail)
        });
        let own = self.own.map(|text| {
            line(Some(Icon::Edit))
                .items_start()
                .text_color(c.text_faint)
                .child(div().fill().text_color(c.text).child(text))
        });
        let not_answered = unanswered.then(|| line(None).type_small().text_color(c.text_faint).child("Not answered"));
        div()
            .id(self.id)
            .test_support()
            .aria_label(summary)
            .col()
            .gap(px(6.))
            .mt(px(12.))
            .mb(px(2.))
            .py(px(2.))
            .pl(px(12.))
            .border_l_2()
            .border_color(c.line_strong)
            .child(line(Some(Icon::Message)).type_small().text_color(c.text_faint).child("Claude asked"))
            .child(div().text_color(c.text).child(self.question))
            .child(div().col().gap(px(4.)).children(choices))
            .children(own)
            .children(not_answered)
    }
}
