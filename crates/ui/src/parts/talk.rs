//! The conversation of one agent: its task, what it says and does, and what the agents say to each other.

use super::{AgentFace, OnClick, Waves, icon};
use crate::{
    Icon, Layout as _, Tokens as _, Type as _,
    pixel::{Cover, STEM_JOINS, Stem, StemRow, cover, spot, stem},
    size,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Entity, FocusHandle, Focusable as _, ScrollHandle, SharedString,
    Stateful, TestSupportExt as _, Window, accesskit::Role, base::ObservedElement, component::input::TextareaState,
    div, prelude::*, px,
};
use std::rc::Rc;

/// A line of the conversation in its column, in the middle of the page.
pub fn talk_line(content: impl IntoElement) -> Div {
    div().w_full().flex().justify_center().px(px(18.)).child(div().w_full().max_w(px(size::TALK)).child(content))
}

/// How long the row of a merge takes to come, once the light of the branch is there.
const MERGE_COMES: f32 = 0.36;

/// A row of the conversation in its column, with its part of the branch in the margin.
pub fn stem_row(row: Option<StemRow>, content: impl IntoElement, window: &mut Window, cx: &mut App) -> Div {
    let joins = row.filter(|row| row.part == Stem::Joins);
    let light = joins.and_then(|row| row.light);
    let waits = light.is_some_and(|light| light.is_on_its_way());
    let comes = light.filter(|_| !waits);
    let comes = comes.and_then(|_| cover("merge", Cover::Shows, MERGE_COMES, cx.colors().pane, window, cx));
    let content = div().relative().when(waits, |el| el.opacity(0.)).child(content).children(comes);
    let line = div().relative().w_full().max_w(px(size::TALK)).child(content);
    line.children(joins.map(|_| spot(STEM_JOINS))).children(row.map(stem))
}

/// The title of a plain thread over its conversation, then what the thread holds.
pub fn talk_title(
    id: impl Into<ElementId>,
    title: impl IntoElement,
    end: impl IntoIterator<Item = impl IntoElement>,
    cx: &App,
) -> Div {
    let name = div().id(id).test_support().type_page().text_color(cx.colors().text_strong).fill().truncate();
    let name = name.child(title);
    div()
        .row()
        .flex_none()
        .justify_center()
        .h(px(size::SUBJECT_HEAD))
        .px(px(size::PAGE_MARGIN))
        .child(div().row().w_full().max_w(px(size::TALK)).gap(px(6.)).child(name).children(end))
}

/// A message from one agent to another, or the task that Claude gives.
#[derive(IntoElement)]
pub struct TalkCard {
    id: ElementId,
    face: Option<AgentFace>,
    title: SharedString,
    at: SharedString,
    text: AnyElement,
    framed: bool,
    asks: bool,
    children: Vec<AnyElement>,
    on_click: Option<OnClick>,
}

impl TalkCard {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, text: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            face: None,
            title: title.into(),
            at: SharedString::default(),
            text: text.into_any_element(),
            framed: false,
            asks: false,
            children: Vec::new(),
            on_click: None,
        }
    }

    pub fn face(mut self, face: AgentFace) -> Self {
        self.face = Some(face);
        self
    }

    pub fn at(mut self, at: impl Into<SharedString>) -> Self {
        self.at = at.into();
        self
    }

    /// The task has an edge. A message between two agents has a dark back.
    pub fn framed(mut self) -> Self {
        self.framed = true;
        self
    }

    /// It waits for the user.
    pub fn asks(mut self, asks: bool) -> Self {
        self.asks = asks;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

/// The buttons under the text.
impl ParentElement for TalkCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for TalkCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let head = div()
            .row()
            .gap(px(8.))
            .type_small()
            .text_color(c.text_soft)
            .children(self.face.map(|face| face.size(18.)))
            .child(self.title.clone())
            .child(div().text_color(c.text_faint).child(self.at))
            .when(self.asks, |el| el.child(super::Dot::new(super::Tone::Signal)));
        div()
            .id(self.id)
            .test_support()
            .aria_label(self.title)
            .col()
            .gap(px(4.))
            .my(px(8.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(size::RADIUS_CARD))
            .border_1()
            .border_color(if self.framed { c.line } else { c.window })
            .when(!self.framed, |el| el.bg(c.window))
            .child(head)
            .child(div().type_row().child(self.text))
            .when(!self.children.is_empty(), |el| el.child(div().row().gap(px(6.)).children(self.children)))
            .when_some(self.on_click, |el, action| {
                el.role(Role::Button)
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.hover))
                    .focus_visible(move |s| s.border_color(c.text_strong))
                    .on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// The tools between two texts, on one line. A click shows them under it.
pub fn talk_tools(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    open: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let text = text.into();
    let glyph = if open { Icon::ChevronDown } else { Icon::ChevronRight };
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(text.clone())
        .aria_expanded(open)
        .tab_index(0)
        .row()
        .gap(px(6.))
        .min_h(px(28.))
        .cursor_pointer()
        .text_color(c.text_faint)
        .hover(move |s| s.text_color(c.text))
        .focus_visible(move |s| s.text_color(c.link))
        .child(div().min_w_0().truncate().child(text))
        .child(icon(glyph).size(px(12.)))
        .on_click(on_click)
}

/// What the user wrote to the agent. `note` says when the agent did not read it yet.
pub fn talk_yours(
    id: impl Into<ElementId>,
    text: impl IntoElement,
    note: Option<&'static str>,
    cx: &App,
) -> AnyElement {
    let c = cx.colors();
    let bubble = div()
        .max_w(gpui_kit::relative(0.86))
        .px(px(14.))
        .py(px(8.))
        .rounded(px(size::RADIUS_CARD))
        .bg(c.active)
        .type_row()
        .text_color(c.text)
        .child(text);
    let note = note.map(|note| div().type_small().text_color(c.text_faint).child(note));
    let line = div().id(id).test_support().col().items_end().gap(px(4.)).py(px(8.));
    line.child(bubble).children(note).into_any_element()
}

/// A text of the agent.
pub fn talk_text(text: impl IntoElement, cx: &App) -> Div {
    div().py(px(6.)).type_row().text_color(cx.colors().text).child(text)
}

/// The conversation of one agent: its head, its lines, then the box where the user writes.
pub fn talk_page(head: impl IntoElement, lines: impl IntoElement, foot: Option<AnyElement>) -> Div {
    div().col().size_full().child(head).child(div().col().fill().min_h_0().relative().child(lines)).children(foot)
}

/// The agents of one conversation above the one that the user picked. The list takes a part of the height at most.
pub fn talk_room(
    id: &'static str,
    focus: &FocusHandle,
    scroll: &ScrollHandle,
    agents: impl IntoIterator<Item = impl IntoElement>,
    talk: impl IntoElement,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let list = div()
        .id("room-agents")
        .role(Role::List)
        .col()
        .flex_none()
        .max_h(gpui_kit::relative(0.4))
        .overflow_y_scroll()
        .track_scroll(scroll)
        .p(px(8.))
        .border_b_1()
        .border_color(cx.colors().line)
        .children(agents);
    div()
        .id(id)
        .test_support()
        .role(Role::Group)
        .aria_label("Agents")
        .track_focus(focus)
        .col()
        .size_full()
        .child(list)
        .child(div().col().fill().min_h_0().child(talk))
}

/// What the agent does now.
pub fn talk_now(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .row()
        .gap(px(10.))
        .pt(px(4.))
        .pb(px(12.))
        .type_row()
        .text_color(cx.colors().text_soft)
        .child(Waves::new())
        .child(div().fill().truncate().child(text.into()))
}

/// Why the agent does nothing.
pub fn talk_still(text: impl Into<SharedString>, cx: &App) -> Div {
    div().pt(px(4.)).pb(px(12.)).text_color(cx.colors().text_faint).child(text.into())
}

/// The box where the user writes to one agent. It takes one line and grows with the text.
#[derive(IntoElement)]
pub struct WriteBox {
    state: Entity<TextareaState>,
    name: SharedString,
    ready: bool,
    on_send: Option<OnClick>,
}

impl WriteBox {
    /// `ready` is true when there is a text to send.
    pub fn new(state: &Entity<TextareaState>, name: impl Into<SharedString>, ready: bool) -> Self {
        Self { state: state.clone(), name: name.into(), ready, on_send: None }
    }

    pub fn on_send(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_send = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for WriteBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let focused = self.state.focus_handle(cx).is_focused(window);
        let send = div()
            .id("send-to-agent")
            .test_support()
            .role(Role::Button)
            .aria_label("Send")
            .tab_index(0)
            .row()
            .justify_center()
            .flex_none()
            .size(px(28.))
            .rounded_full()
            .border_1()
            .border_color(c.line.opacity(0.))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .when_else(
                self.ready,
                |el| el.bg(c.inverse).text_color(c.on_inverse),
                |el| el.bg(c.hover).text_color(c.text_faint),
            )
            .child(icon(Icon::ArrowUp).size(px(15.)))
            .when_some(self.on_send.filter(|_| self.ready), |el, action| {
                el.cursor_pointer().on_click(move |event, window, cx| action(event, window, cx))
            });
        let write = div()
            .flex()
            .items_end()
            .gap(px(8.))
            .w_full()
            .max_w(px(size::WRITE))
            .pl(px(14.))
            .pr(px(7.))
            .py(px(6.))
            .rounded(px(size::RADIUS_CARD))
            .bg(c.raised)
            .border_1()
            .border_color(if focused { c.line_strong } else { c.line })
            .child(div().fill().py(px(3.)).child(super::text_area(&self.state, self.name)))
            .child(send);
        div().col().flex_none().items_center().px(px(14.)).pb(px(14.)).child(write)
    }
}
