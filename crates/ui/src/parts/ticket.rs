//! The list of the tickets: what each one misses, its status and the button that starts it.

use super::{Avatar, Dot, OnClick, WorkMark, board_row};
use crate::{Layout as _, Tokens as _, Type as _, Waves, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, Hsla, SharedString, TestSupportExt as _, Window, accesskit::Role, div,
    prelude::*, px, relative,
};
use std::rc::Rc;

/// The columns of a row after its two texts. The one of the status gets smaller with the page.
const STATE: (f32, f32) = (112., 176.);
const STATE_PART: f32 = 0.19;
const KEY: f32 = 84.;

/// A card in a list, with the margin of its rows.
pub fn board_note(card: impl IntoElement) -> Div {
    div().px(px(12.)).pt(px(18.)).child(card)
}

/// Why the list has no ticket, with the space that a list has above its first row.
pub fn board_none(empty: impl IntoElement) -> Div {
    div().pt(px(40.)).child(empty)
}

/// A switch and its name, at the right end of a line.
pub fn end_switch(name: impl Into<SharedString>, switch: impl IntoElement, cx: &App) -> Div {
    div().row().flex_none().ml_auto().gap(px(10.)).text_color(cx.colors().text_soft).child(name.into()).child(switch)
}

/// One ticket of the list. Its children are the buttons that show when the pointer is on it.
#[derive(IntoElement)]
pub struct TicketRow {
    id: SharedString,
    mark: WorkMark,
    title: SharedString,
    tag: Option<SharedString>,
    says: SharedString,
    face: Option<SharedString>,
    note: Option<SharedString>,
    works: bool,
    waits: bool,
    state: SharedString,
    hue: Hsla,
    key: SharedString,
    menu: Option<AnyElement>,
    selected: bool,
    actions: Vec<AnyElement>,
    on_state: Option<OnClick>,
    on_click: Option<OnClick>,
}

impl TicketRow {
    /// `hue` is the color of the stage of the status.
    pub fn new(
        id: impl Into<SharedString>,
        mark: WorkMark,
        title: impl Into<SharedString>,
        state: impl Into<SharedString>,
        hue: Hsla,
    ) -> Self {
        Self {
            id: id.into(),
            mark,
            title: title.into(),
            tag: None,
            says: SharedString::default(),
            face: None,
            note: None,
            works: false,
            waits: false,
            state: state.into(),
            hue,
            key: SharedString::default(),
            menu: None,
            selected: false,
            actions: Vec::new(),
            on_state: None,
            on_click: None,
        }
    }

    /// A word after the title, such as a high priority.
    pub fn tag(mut self, tag: Option<impl Into<SharedString>>) -> Self {
        self.tag = tag.map(Into::into);
        self
    }

    /// What the ticket misses, or what happens on it.
    pub fn says(mut self, says: impl Into<SharedString>) -> Self {
        self.says = says.into();
        self
    }

    /// The person that has it, before the text.
    pub fn face(mut self, name: Option<impl Into<SharedString>>) -> Self {
        self.face = name.map(Into::into);
        self
    }

    /// Where it is, after the text, when the list has tickets of more than one place.
    pub fn note(mut self, note: Option<impl Into<SharedString>>) -> Self {
        self.note = note.map(Into::into);
        self
    }

    /// Claude works on it now.
    pub fn works(mut self, works: bool) -> Self {
        self.works = works;
        self
    }

    /// It waits for the user.
    pub fn waits(mut self, waits: bool) -> Self {
        self.waits = waits;
        self
    }

    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = key.into();
        self
    }

    /// The open menu of the status.
    pub fn menu(mut self, menu: Option<impl IntoElement>) -> Self {
        self.menu = menu.map(IntoElement::into_any_element);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn on_state(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_state = Some(Rc::new(action));
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl ParentElement for TicketRow {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for TicketRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let says = [&self.title, &self.says, &self.state, &self.key];
        let name = says.into_iter().filter(|part| !part.is_empty()).map(ToString::to_string).collect::<Vec<_>>();
        let title = div()
            .row()
            .flex_basis(px(0.))
            .flex_grow(1.5)
            .min_w_0()
            .gap(px(9.))
            .child(div().type_row().min_w_0().truncate().text_color(c.text_strong).child(self.title))
            .children(self.tag.map(|tag| small_tag(tag, cx)));
        let line = div()
            .row()
            .flex_basis(px(0.))
            .flex_grow(1.)
            .min_w_0()
            .gap(px(8.))
            .text_color(if self.works || self.waits { c.text } else { c.text_soft })
            .when(self.works, |el| el.child(Waves::new().size(14.)))
            .when(self.waits && !self.works, |el| el.child(Dot::hue(c.signal)))
            .children(self.face.map(|name| Avatar::new(name).size(20.)))
            .child(
                // The note gives its room first.
                div()
                    .when_else(self.note.is_some(), |el| el.flex_none().max_w(relative(0.6)), |el| el.min_w_0())
                    .truncate()
                    .child(self.says),
            )
            .children(self.note.map(|note| small_tag(note, cx).flex_shrink_1().min_w(px(40.)).truncate()));
        let state = div()
            .id(SharedString::from(format!("{}-state", self.id)))
            .test_support()
            .role(Role::Button)
            .aria_label(SharedString::from(format!("Status: {}", self.state)))
            .tab_index(0)
            .row()
            .max_w_full()
            .h(px(size::BUTTON))
            .mx(px(-8.))
            .px(px(8.))
            .gap(px(7.))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .hover(move |s| s.bg(c.active))
            .focus_visible(move |s| s.bg(c.active))
            .child(Dot::hue(self.hue))
            .child(div().min_w_0().truncate().child(self.state))
            .when_some(self.on_state, |el, action| {
                el.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    action(event, window, cx)
                })
            });
        let state = div()
            .relative()
            .flex()
            .flex_none()
            .w(relative(STATE_PART))
            .min_w(px(STATE.0))
            .max_w(px(STATE.1))
            .text_color(c.text_soft)
            .child(state)
            .children(self.menu);
        let key = div().flex_none().w(px(KEY)).type_small().flex().justify_end().whitespace_nowrap();
        let (selected, acts) = (self.selected, !self.actions.is_empty());
        // The action takes the place of the key.
        let key = key.when(acts && selected, |el| el.opacity(0.));
        let key = key.when(acts, |el| el.group_hover("ticket-row", |s| s.opacity(0.)));
        board_row(self.id, name.join(", "), size::ROW_ONE, selected, cx)
            .group("ticket-row")
            .relative()
            .child(div().row().justify_center().flex_none().w(px(28.)).child(self.mark.size(24.)))
            .child(title)
            .child(line)
            .child(state)
            .child(key.text_color(c.text_faint).child(self.key))
            .when(acts, |el| {
                el.child(
                    div()
                        .absolute()
                        .right(px(9.))
                        .top(px(4.))
                        .rounded(px(size::RADIUS))
                        .bg(c.raised)
                        .when(!selected, |el| el.opacity(0.).group_hover("ticket-row", |s| s.opacity(1.)))
                        .children(self.actions),
                )
            })
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer().on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// A word in a thin edge, beside a title.
pub(super) fn small_tag(text: SharedString, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .flex_none()
        .type_small()
        .px(px(5.))
        .rounded(px(4.))
        .border_1()
        .border_color(c.line_strong)
        .text_color(c.text_soft)
        .child(text)
}
