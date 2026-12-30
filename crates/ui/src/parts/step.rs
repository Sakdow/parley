//! The parts of the page of a work: its steps, the task of one of them, and the head of the message box.

use super::{OnClick, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Hsla, SharedString, Stateful, TestSupportExt as _, Window,
    accesskit::Role, base::ObservedElement, div, prelude::*, px,
};
use std::rc::Rc;

/// The width of the words of the user in the conversation.
const SAID: f32 = 0.86;
const DOT: f32 = 24.;

/// The frame around the message box and what is above the message.
pub fn message_card(focused: bool, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .col()
        .relative()
        .rounded(px(size::RADIUS_CARD))
        .border_1()
        .border_color(if focused { c.line_strong } else { c.line })
        .bg(c.raised)
}

/// What the step must do, at the top of its conversation.
#[derive(IntoElement)]
pub struct TaskCard {
    id: ElementId,
    title: SharedString,
    text: SharedString,
    open: Option<(bool, OnClick)>,
}

impl TaskCard {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self { id: id.into(), title: title.into(), text: text.into(), open: None }
    }

    /// The text has more lines, and a click shows them.
    pub fn opens(mut self, open: bool, toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.open = Some((open, Rc::new(toggle)));
        self
    }
}

impl RenderOnce for TaskCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let arrow = self.open.as_ref().map(|(open, _)| {
            icon(if *open { Icon::ChevronUp } else { Icon::ChevronDown }).size(px(12.)).text_color(c.text_faint)
        });
        let head = div()
            .row()
            .justify_between()
            .type_small()
            .text_color(c.text_faint)
            .child(self.title.clone())
            .children(arrow);
        div()
            .id(self.id)
            .test_support()
            .col()
            .gap(px(1.))
            .px(px(11.))
            .py(px(8.))
            .rounded(px(size::RADIUS_FIELD))
            .border_1()
            .border_color(c.line)
            .text_color(c.text_soft)
            .child(head)
            .child(self.text)
            .when_some(self.open, |el, (open, toggle)| {
                el.role(Role::Button)
                    .aria_label(self.title)
                    .aria_expanded(open)
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(move |s| s.border_color(c.line_strong))
                    .focus_visible(move |s| s.border_color(c.text_strong))
                    .on_click(move |event, window, cx| toggle(event, window, cx))
            })
    }
}

/// The name of a step on a thin line, where it starts in the whole conversation.
pub fn parting(glyph: Icon, name: impl Into<SharedString>, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .row()
        .gap(px(9.))
        .type_small()
        .text_color(c.text_faint)
        .child(icon(glyph).size(px(size::ICON_SMALL)))
        .child(div().flex_none().child(name.into()))
        .child(div().fill().h(px(1.)).bg(c.line))
}

/// Words of the user that Claude did not read yet, over the chips of their files.
pub fn said(id: impl Into<ElementId>, text: impl Into<SharedString>, chips: Vec<AnyElement>, cx: &App) -> Div {
    let c = cx.colors();
    let text: SharedString = text.into();
    let silent = text.is_empty();
    let bubble = div()
        .id(id)
        .test_support()
        .max_w(gpui_kit::relative(SAID))
        .px(px(14.))
        .py(px(8.))
        .rounded(px(size::RADIUS_CARD))
        .bg(c.active)
        .type_message()
        .text_color(c.text)
        .child(text);
    div()
        .col()
        .items_end()
        .gap(px(6.))
        .when(!silent, |el| el.child(bubble))
        .when(!chips.is_empty(), |el| el.child(div().row().flex_wrap().justify_end().gap(px(6.)).children(chips)))
}

/// Where one step of a work is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepLook {
    /// It did not start.
    Later,
    Works,
    Waits,
    Done,
    /// Its result can be wrong, because a step before it ran again.
    Old,
    Failed,
}

/// The steps of a work on one line: an icon for each one that ran, a small dot for the others.
#[derive(IntoElement)]
pub struct StepLine {
    id: SharedString,
    steps: Vec<(Icon, SharedString, StepLook)>,
}

impl StepLine {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self { id: id.into(), steps: Vec::new() }
    }

    pub fn step(mut self, glyph: Icon, name: impl Into<SharedString>, look: StepLook) -> Self {
        self.steps.push((glyph, name.into(), look));
        self
    }
}

impl RenderOnce for StepLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let id = self.id.clone();
        let steps = self.steps.into_iter().enumerate().map(move |(at, (glyph, name, look))| {
            let mark = |back: Hsla, ink: Hsla| {
                div()
                    .row()
                    .justify_center()
                    .size(px(20.))
                    .rounded_full()
                    .bg(back)
                    .child(icon(glyph).size(px(13.)).text_color(ink))
            };
            let plain = |ink: Hsla| div().child(icon(glyph).size(px(13.)).text_color(ink));
            let mark = match look {
                StepLook::Later => div().size(px(4.)).rounded_full().bg(c.line_strong),
                StepLook::Works => mark(c.claude, c.window),
                StepLook::Waits => mark(c.signal, c.window),
                StepLook::Done => plain(c.text_soft),
                StepLook::Old => plain(c.text_faint).opacity(0.6),
                StepLook::Failed => plain(c.removed),
            };
            div()
                .id(ElementId::NamedInteger(id.clone(), at as u64))
                .row()
                .justify_center()
                .flex_none()
                .size(px(DOT))
                .tooltip(super::tip(name))
                .child(mark)
        });
        let steps = steps.collect::<Vec<_>>();
        div().id(self.id).row().children(steps)
    }
}

/// A line of a result: the mark of its state, its title, a short text at the end, and the words under it.
#[derive(IntoElement)]
pub struct ResultLine {
    id: ElementId,
    mark: AnyElement,
    title: SharedString,
    end: Option<SharedString>,
    lines: Vec<AnyElement>,
    tight: bool,
    on_click: Option<OnClick>,
}

impl ResultLine {
    pub fn new(id: impl Into<ElementId>, mark: impl IntoElement, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            mark: mark.into_any_element(),
            title: title.into(),
            end: None,
            lines: Vec::new(),
            tight: false,
            on_click: None,
        }
    }

    /// A line of a list that the user reads at a glance.
    pub fn tight(mut self) -> Self {
        self.tight = true;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }

    pub fn end(mut self, end: impl Into<SharedString>) -> Self {
        self.end = Some(end.into());
        self
    }
}

impl ParentElement for ResultLine {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.lines.extend(elements);
    }
}

impl RenderOnce for ResultLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let title = div().row().items_start().gap(px(16.)).child(
            div()
                .fill()
                .type_row()
                .when(!self.tight, |el| el.strong())
                .text_color(c.text_strong)
                .child(self.title.clone()),
        );
        let title = title.children(self.end.map(|end| div().flex_none().text_color(c.text_faint).child(end)));
        div()
            .id(self.id)
            .test_support()
            .aria_label(self.title)
            .flex()
            .items_start()
            .gap(px(if self.tight { 8. } else { 12. }))
            .mx(px(-10.))
            .px(px(10.))
            .py(px(if self.tight { 4. } else { 7. }))
            .rounded(px(size::RADIUS_FIELD))
            .child(div().row().justify_center().flex_none().w(px(size::ICON)).h(px(20.)).child(self.mark))
            .child(div().col().fill().gap(px(if self.tight { 0. } else { 2. })).child(title).children(self.lines))
            .when_some(self.on_click, |el, action| {
                el.role(Role::Button)
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.hover))
                    .focus_visible(move |s| s.bg(c.hover))
                    .on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// One row of the choice between the parts of a conversation, and who does the step at the end.
pub fn part_bar(cx: &App) -> Div {
    div().row().flex_none().justify_between().h(px(44.)).px(px(16.)).border_b_1().border_color(cx.colors().line)
}

/// A band above a result that says why it can be wrong.
pub fn old_band(id: impl Into<ElementId>, text: impl Into<SharedString>, cx: &App) -> ObservedElement<Stateful<Div>> {
    let (c, text) = (cx.colors(), text.into());
    div()
        .id(id)
        .test_support()
        .role(Role::Status)
        .aria_label(text.clone())
        .row()
        .flex_none()
        .gap(px(9.))
        .min_h(px(38.))
        .py(px(9.))
        .px(px(20.))
        .border_b_1()
        .border_color(c.line)
        .text_color(c.text_soft)
        .child(icon(Icon::Undo).size(px(size::ICON_SMALL)))
        .child(div().fill().child(text))
}
