//! The steps of a work in their order, one card for each step, and the form of a step.

use super::{AgentFace, OnClick, icon, ticket_page::TEXT};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size, style};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Entity, Focusable as _, SharedString, Stateful, TestSupportExt as _,
    Window,
    accesskit::Role,
    base::ObservedElement,
    component::input::{Input, InputState},
    div,
    prelude::*,
    px,
};
use std::rc::Rc;

const CARD: f32 = 50.;
const GAP: f32 = 12.;
/// The margin of the line that goes back to a step.
const LOOP: f32 = 26.;
/// The place of the line between two cards.
const THREAD: f32 = 24.;
const FACE: f32 = 26.;

/// The cards of the steps. `backs` are the steps that go back to a step before them, with how many times. A tight page
/// has no room at the left of the line that goes back, so these words cut the line.
pub fn flow_page(
    cards: impl IntoIterator<Item = impl IntoElement>,
    backs: impl IntoIterator<Item = (usize, usize, SharedString)>,
    end: impl IntoElement,
    tight: bool,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let backs = backs.into_iter().map(|(from, to, says)| {
        let (top, high) = (to as f32 * (CARD + GAP) + CARD / 2., (from - to) as f32 * (CARD + GAP));
        let line = div()
            .absolute()
            .inset_0()
            .border_l_1()
            .border_t_1()
            .border_b_1()
            .border_color(c.text_faint)
            .rounded_tl(px(7.))
            .rounded_bl(px(7.));
        let head = icon(Icon::ChevronRight).size(px(10.)).text_color(c.text_soft);
        div()
            .absolute()
            .left(px(2.))
            .top(px(top))
            .w(px(17.))
            .h(px(high))
            .child(line)
            .child(div().absolute().right(px(-3.)).top(px(-5.)).child(head))
            .child(
                div()
                    .absolute()
                    .top(px(high / 2. - 9.))
                    .w(px(40.))
                    .flex()
                    .when_else(
                        tight,
                        |el| el.left(px(-20.)).justify_center().bg(c.pane),
                        |el| el.left(px(-48.)).justify_end(),
                    )
                    .whitespace_nowrap()
                    .type_small()
                    .text_color(c.text_soft)
                    .child(says),
            )
    });
    div().relative().col().pl(px(LOOP)).children(backs).children(cards).child(div().flex().ml(px(4.)).child(end))
}

/// The line between two steps. The button on it adds a step there.
pub fn flow_gap(
    at: usize,
    on_add: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    menu: Option<impl IntoElement>,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let is_open = menu.is_some();
    let add = div()
        .id(("add-after", at))
        .test_support()
        .role(Role::Button)
        .aria_label("Add a step here")
        .tab_index(0)
        .absolute()
        .left(px(THREAD - 10.))
        .top(px(-4.))
        .size(px(20.))
        .row()
        .justify_center()
        .rounded_full()
        .bg(c.text_strong)
        .text_color(c.pane)
        .cursor_pointer()
        .when(!is_open, |el| el.opacity(0.).group_hover("flow-gap", |s| s.opacity(1.)).focus_visible(|s| s.opacity(1.)))
        .child(icon(Icon::Plus).size(px(11.)))
        .on_click(on_add);
    div()
        .group("flow-gap")
        .relative()
        .h(px(GAP))
        .child(div().absolute().left(px(THREAD)).top_0().bottom_0().w(px(1.)).bg(c.line_strong))
        .child(add)
        .children(menu)
}

/// One step. A click opens its form in the card.
#[derive(IntoElement)]
pub struct FlowCard {
    id: SharedString,
    face: AgentFace,
    name: SharedString,
    by: SharedString,
    text: SharedString,
    stops: bool,
    tight: bool,
    open: Option<(AnyElement, AnyElement)>,
    on_stop: Option<OnClick>,
    on_click: Option<OnClick>,
}

impl FlowCard {
    /// `by` is who does it, and `text` says what it does.
    pub fn new(
        id: impl Into<SharedString>,
        face: AgentFace,
        name: impl Into<SharedString>,
        by: impl Into<SharedString>,
        text: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            face,
            name: name.into(),
            by: by.into(),
            text: text.into(),
            stops: false,
            tight: false,
            open: None,
            on_stop: None,
            on_click: None,
        }
    }

    /// The work waits for the user after it. The button changes it.
    pub fn stops(mut self, stops: bool, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.stops = stops;
        self.on_stop = Some(Rc::new(action));
        self
    }

    /// There is little room, so what the work does after it is only an icon.
    pub fn tight(mut self, tight: bool) -> Self {
        self.tight = tight;
        self
    }

    /// The field of its name takes the place of its words, and its form with its actions is below.
    pub fn open(mut self, name: impl IntoElement, form: impl IntoElement, foot: impl IntoElement) -> Self {
        self.open = Some((name.into_any_element(), div().col().child(form).child(foot).into_any_element()));
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for FlowCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let is_open = self.open.is_some();
        let (field, form) = self.open.map_or((None, None), |(field, form)| (Some(field), Some(form)));
        let words = || {
            let names = div()
                .row()
                .gap(px(8.))
                .line_height(px(18.))
                .child(
                    div().type_row().line_height(px(18.)).truncate().text_color(c.text_strong).child(self.name.clone()),
                )
                .child(div().flex_1().min_w_0().truncate().text_color(c.text_faint).child(self.by.clone()));
            let text = div().w_full().truncate().line_height(px(18.)).text_color(c.text_soft).child(self.text.clone());
            div().col().child(names).child(text).into_any_element()
        };
        let head = div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Button)
            .aria_label(self.name.clone())
            .aria_expanded(is_open)
            .tab_index(0)
            .row()
            // The edge of the card is a part of its height.
            .h(px(CARD - 2.))
            .gap(px(12.))
            .px(px(12.))
            .cursor_pointer()
            .child(div().row().justify_center().flex_none().w(px(28.)).child(self.face.size(FACE)))
            .child(div().fill().child(field.unwrap_or_else(words)))
            .when(!is_open, |el| {
                el.children(self.on_stop.map(|action| gate(&self.id, self.stops, self.tight, action, cx)))
            })
            .child(
                div()
                    .row()
                    .justify_center()
                    .flex_none()
                    .w(px(16.))
                    .text_color(c.text_faint)
                    .child(icon(if is_open { Icon::ChevronUp } else { Icon::ChevronDown }).size(px(13.))),
            )
            .focus_visible(move |s| s.bg(c.hover))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)));
        div()
            .col()
            .rounded(px(size::RADIUS_CARD))
            .border_1()
            .border_color(c.line)
            .bg(c.raised)
            .child(head)
            .children(form.map(|form| div().pt(px(2.)).pb(px(12.)).pl(px(52.)).pr(px(14.)).child(form)))
    }
}

/// What the work does after the step.
fn gate(id: &SharedString, stops: bool, tight: bool, action: OnClick, cx: &App) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let (name, glyph) = if stops { ("Stops for you", Icon::Pause) } else { ("Goes on", Icon::ArrowDown) };
    div()
        .id(SharedString::from(format!("{id}-stop")))
        .test_support()
        .role(Role::Button)
        .aria_label(name)
        .aria_selected(stops)
        .tab_index(0)
        .row()
        .flex_none()
        .h(px(size::BUTTON))
        .gap(px(7.))
        .px(px(10.))
        .rounded(px(size::RADIUS))
        .whitespace_nowrap()
        .cursor_pointer()
        .when_else(stops, |el| el.bg(c.hover).text_color(c.text_strong), |el| el.text_color(c.text_faint))
        .hover(move |s| s.text_color(c.text_strong))
        .focus_visible(move |s| s.text_color(c.link))
        .when(stops || tight, |el| el.child(icon(glyph).size(px(11.))))
        .when_else(tight, |el| el.tooltip(super::tip(name)), |el| el.child(name))
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            action(event, window, cx)
        })
}

/// The field of the name of an open step. A click in it does not close the card.
pub fn flow_name(state: &Entity<InputState>, window: &Window, cx: &App) -> Div {
    let c = cx.colors();
    let focused = state.focus_handle(cx).is_focused(window);
    let input = Input::new(state).aria_label("Name of the step").appearance(false).p_0().text_size(style::text(14.));
    div()
        .row()
        .h(px(30.))
        .ml(px(-9.))
        .px(px(9.))
        .rounded(px(size::RADIUS))
        .border_1()
        .border_color(if focused { c.text_faint } else { c.line_strong })
        .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(input)
}

/// The line above the steps: the lists to start from, then what the user can do with them.
pub fn flow_bar(lists: impl IntoElement, end: Option<impl IntoElement>) -> Div {
    div().flex().flex_wrap().items_center().gap(px(8.)).pb(px(14.)).child(lists).child(div().flex_1()).children(end)
}

/// The actions on the open step. The last one goes to the right.
pub fn flow_foot(actions: impl IntoIterator<Item = impl IntoElement>, last: impl IntoElement) -> Div {
    div().row().flex_wrap().gap(px(2.)).pt(px(8.)).ml(px(-10.)).children(actions).child(div().flex_1()).child(last)
}

/// What a step must do: its prompt and who reads it, then its choices and its icon.
pub fn step_form(
    prompt: impl IntoElement,
    also: impl Into<SharedString>,
    open: impl IntoElement,
    choices: impl IntoElement,
    signs: Option<impl IntoElement>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let also = div()
        .flex()
        .flex_wrap()
        .gap_x(px(5.))
        .pt(px(6.))
        .type_small()
        .text_color(c.text_faint)
        .child(also.into())
        .child(div().text_color(c.text_soft).child(open));
    div()
        .col()
        .child(prompt)
        .child(also)
        .child(div().pt(px(8.)).child(choices))
        .children(signs.map(|signs| div().pt(px(8.)).child(signs)))
}

/// The page that shows the steps before the start: a text in the soft color, then the steps in the column of the
/// ticket.
pub fn flow_sheet(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    parts: impl IntoIterator<Item = AnyElement>,
    width: f32,
    cx: &App,
) -> Stateful<Div> {
    let text = div().type_row().pb(px(14.)).text_color(cx.colors().text_soft).child(text.into());
    let steps = div().w_full().max_w(px(TEXT)).col().children(parts);
    let column = div().col().pt(px(24.)).pb(px(56.)).child(text).child(steps);
    div().id(id).size_full().overflow_y_scroll().child(super::ticket_page::wide_line(column, width))
}
