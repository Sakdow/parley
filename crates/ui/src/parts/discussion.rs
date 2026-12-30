//! What people write to each other on a pull request: who, when, on which line, then the text and its answers.

use super::{Avatar, Dot, ExcerptLine, OnClick, Tone, icon, remark_place};
use crate::{Icon, Layout as _, Tokens as _, Type as _, code::styled, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Hsla, SharedString, Stateful, StyledText, TestSupportExt as _, Window,
    accesskit::Role, base::ObservedElement, div, prelude::*, px, relative,
};
use std::rc::Rc;

/// What one person wrote. Its children are the text, then the answers.
#[derive(IntoElement)]
pub struct Discussion {
    id: ElementId,
    author: SharedString,
    name: SharedString,
    at: SharedString,
    verdict: Option<(Icon, Hsla, SharedString)>,
    place: Option<(SharedString, OnClick)>,
    waits: bool,
    is_answer: bool,
    actions: Vec<AnyElement>,
    children: Vec<AnyElement>,
}

impl Discussion {
    /// `author` gives its hue to the face.
    pub fn new(id: impl Into<ElementId>, author: impl Into<SharedString>, at: impl Into<SharedString>) -> Self {
        let author = author.into();
        Self {
            id: id.into(),
            name: author.clone(),
            author,
            at: at.into(),
            verdict: None,
            place: None,
            waits: false,
            is_answer: false,
            actions: Vec::new(),
            children: Vec::new(),
        }
    }

    /// The name to show, in place of the one of the author.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }

    /// What the review of this person decided.
    pub fn verdict(mut self, verdict: Option<(Icon, Hsla, SharedString)>) -> Self {
        self.verdict = verdict;
        self
    }

    /// The file and the line. A click opens them.
    pub fn place(
        mut self,
        place: impl Into<SharedString>,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.place = Some((place.into(), Rc::new(action)));
        self
    }

    /// The user did not answer.
    pub fn waits(mut self, waits: bool) -> Self {
        self.waits = waits;
        self
    }

    /// An answer under the first text: its face is smaller.
    pub fn answer(mut self) -> Self {
        self.is_answer = true;
        self
    }

    /// At the right end of the first line.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl ParentElement for Discussion {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Discussion {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (face, gap) = if self.is_answer { (22., 10.) } else { (26., 12.) };
        let verdict = self.verdict.map(|(mark, hue, text)| {
            div().row().flex_none().gap(px(5.)).text_color(hue).child(icon(mark).size(px(14.))).child(text)
        });
        let place = self.place.map(|(place, action)| {
            let id = SharedString::from(format!("place-{:?}", self.id));
            remark_place(id, place, move |event, window, cx| action(event, window, cx), cx)
        });
        let wait = self
            .waits
            .then(|| div().id("waits").test_support().aria_label("Waits for you").child(Dot::new(Tone::Signal)));
        let head = div()
            .row()
            .min_h(px(20.))
            .gap(px(8.))
            .type_body()
            .text_color(c.text_faint)
            .child(div().flex_none().strong().text_color(c.text_strong).child(self.name))
            .children(verdict)
            .children(place)
            .child(div().flex_none().child(self.at))
            .children(wait)
            .child(div().flex_1())
            .children(self.actions);
        div()
            .id(self.id)
            .test_support()
            .flex()
            .items_start()
            .gap(px(gap))
            .when_else(self.is_answer, |el| el.mt(px(12.)), |el| el.py(px(12.)))
            .child(Avatar::new(self.author).size(face))
            .child(div().col().fill().pt(px(if self.is_answer { 1. } else { 3. })).child(head).children(self.children))
    }
}

/// The text of one person.
pub fn discussion_text(text: impl IntoElement) -> Div {
    div().mt(px(3.)).type_message().child(text)
}

/// The line of the code that the discussion is about, without the spaces before it.
pub fn discussion_code(line: &ExcerptLine, cx: &App) -> Div {
    let c = cx.colors();
    let code = line.text.trim_start();
    let cut = line.text.len() - code.len();
    let text = StyledText::new(code.to_string());
    let text = match &line.runs {
        Some(runs) => text.with_highlights(styled(&runs.iter().filter_map(|run| run.after(cut)).collect::<Vec<_>>())),
        None => text,
    };
    div()
        .mt(px(6.))
        .mb(px(4.))
        .px(px(11.))
        .py(px(5.))
        .rounded(px(7.))
        .bg(c.window)
        .type_code()
        .text_color(c.text)
        .truncate()
        .child(text)
}

/// A faint line about the discussion.
pub fn discussion_note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().type_small().text_color(cx.colors().text_faint).child(text.into())
}

/// An action in the text, without the look of a button.
pub fn text_action(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let name = name.into();
    div()
        .id(id.into())
        .test_support()
        .role(Role::Button)
        .aria_label(name.clone())
        .tab_index(0)
        .flex_none()
        .type_body()
        .text_color(c.text_soft)
        .cursor_pointer()
        .hover(move |s| s.text_color(c.text_strong))
        .focus_visible(move |s| s.text_color(c.link))
        .child(name)
        .on_click(on_click)
}

/// An action at the left of its line, under a text.
pub fn action_line(action: impl IntoElement) -> Div {
    div().flex().mt(px(7.)).child(action)
}

/// Under a field: where the text goes, or why it did not go, then the buttons.
pub fn write_foot(
    text: impl Into<SharedString>,
    fails: bool,
    actions: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let text = text.into();
    let words = div()
        .id("write-foot")
        .test_support()
        .aria_label(text.clone())
        .fill()
        .truncate()
        .text_color(if fails { c.removed } else { c.text_faint })
        .child(text);
    div().row().gap(px(8.)).type_body().child(words).children(actions)
}

/// Discussions in grey while they come.
pub fn discussion_waits(cx: &App) -> Div {
    let c = *cx.colors();
    let bar = |width: f32| div().h(px(10.)).w(relative(width)).rounded(px(size::RADIUS_SMALL)).bg(c.hover);
    let one = |width: f32| {
        let words = div().col().fill().gap(px(9.)).pt(px(6.)).child(bar(0.2)).child(bar(width));
        div()
            .flex()
            .gap(px(12.))
            .py(px(12.))
            .child(div().flex_none().size(px(26.)).rounded_full().bg(c.hover))
            .child(words)
    };
    div().col().children([0.62, 0.8, 0.5].map(one))
}
