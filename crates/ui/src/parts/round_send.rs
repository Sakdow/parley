//! The last step of a review: the check before the send, and the bar that leads to it.

use super::{
    Dot, OnClick, Tone, icon,
    round::{COLUMN, EDGE},
};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, Hsla, SharedString, TestSupportExt as _, Window, accesskit::Role, div,
    linear_color_stop, linear_gradient, prelude::*, px,
};
use std::{rc::Rc, time::Duration};

/// The narrowest place where two lines of the bar can be read.
const BAR_TEXT: f32 = 130.;
/// The characters that fit on one line of this place.
const BAR_SHORT: usize = 20;

/// A review that left: its verdict, when it left, and what the user can still do.
pub fn round_done(
    mark: (Icon, Hsla),
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    actions: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let text = div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .flex_grow(1.)
        .flex_shrink(1.)
        .flex_basis(px(200.))
        .min_w_0()
        .gap_x(px(10.))
        .child(div().type_message().strong().text_color(c.text_strong).child(title.into()))
        .child(div().type_body().text_color(c.text_soft).child(detail.into()));
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .mt(px(24.))
        .gap_x(px(12.))
        .gap_y(px(8.))
        .child(icon(mark.0).size(px(18.)).text_color(mark.1))
        .child(text)
        .child(div().row().flex_none().gap(px(4.)).children(actions))
}

/// What does not fit with the choice of the user.
pub fn round_warning(id: &'static str, text: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    let text = text.into();
    div()
        .id(id)
        .test_support()
        .role(Role::Status)
        .aria_label(text.clone())
        .row()
        .mt(px(8.))
        .gap(px(9.))
        .type_row()
        .text_color(cx.colors().text_strong)
        .child(Dot::new(Tone::Signal))
        .child(text)
}

/// The title of the last step, then the state of the pull request.
pub fn round_gate(
    title: impl Into<SharedString>,
    facts: impl IntoIterator<Item = (Icon, Hsla, SharedString)>,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let title = title.into();
    let fact = move |(glyph, hue, text): (Icon, Hsla, SharedString)| {
        div()
            .row()
            .flex_none()
            .h(px(22.))
            .gap(px(7.))
            .type_body()
            .text_color(c.text_soft)
            .child(icon(glyph).size(px(14.)).text_color(hue))
            .child(text)
    };
    let head = (!title.is_empty())
        .then(|| div().mt(px(24.)).type_subject().line_height(px(24.)).text_color(c.text_strong).child(title));
    let facts = div().flex().flex_wrap().mt(px(4.)).gap_x(px(18.)).gap_y(px(2.)).children(facts.into_iter().map(fact));
    div().col().children(head).child(facts)
}

/// One verdict that the user can give.
pub struct VerdictCard {
    name: SharedString,
    icon: Icon,
    hue: Hsla,
    tag: SharedString,
}

impl VerdictCard {
    pub fn new(name: impl Into<SharedString>, icon: Icon, hue: Hsla) -> Self {
        Self { name: name.into(), icon, hue, tag: SharedString::default() }
    }

    /// Who proposes it.
    pub fn tag(mut self, tag: impl Into<SharedString>) -> Self {
        self.tag = tag.into();
        self
    }
}

pub fn verdict_cards(
    selected: Option<usize>,
    cards: impl IntoIterator<Item = VerdictCard>,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let on_pick = Rc::new(on_pick);
    let card = move |(index, card): (usize, VerdictCard)| {
        let on = selected == Some(index);
        let action = on_pick.clone();
        let name = div()
            .row()
            .gap(px(9.))
            .type_row()
            .strong()
            .text_color(c.text_strong)
            .child(icon(card.icon).text_color(if on { card.hue } else { c.text_soft }))
            .child(card.name.clone());
        div()
            .id(("verdict", index))
            .test_support()
            .role(Role::RadioButton)
            .aria_label(card.name)
            .aria_selected(on)
            .tab_index(0)
            .col()
            .justify_center()
            .flex_1()
            .flex_basis(px(150.))
            .min_h(px(58.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(size::RADIUS_FIELD))
            .border_1()
            .border_color(if on { c.text_strong } else { c.line_strong })
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .child(name)
            .when(!card.tag.is_empty(), |el| {
                el.child(div().pl(px(25.)).type_small().text_color(c.text_faint).child(card.tag))
            })
            .on_click(move |_, window, cx| action(index, window, cx))
    };
    let cards = cards.into_iter().enumerate().map(card);
    div().flex().flex_wrap().mt(px(16.)).gap(px(8.)).children(cards)
}

/// A comment as it leaves, or as it stays.
#[derive(IntoElement)]
pub struct SendRow {
    id: SharedString,
    title: SharedString,
    text: SharedString,
    place: SharedString,
    mark: (Icon, Hsla),
    why: SharedString,
    goes: bool,
    on_flip: Option<OnClick>,
    on_open: Option<OnClick>,
}

impl SendRow {
    pub fn new(
        id: impl Into<SharedString>,
        mark: (Icon, Hsla),
        title: impl Into<SharedString>,
        text: impl Into<SharedString>,
        goes: bool,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            text: text.into(),
            place: SharedString::default(),
            mark,
            why: SharedString::default(),
            goes,
            on_flip: None,
            on_open: None,
        }
    }

    pub fn place(mut self, place: impl Into<SharedString>) -> Self {
        self.place = place.into();
        self
    }

    /// Why it does not leave.
    pub fn why(mut self, why: impl Into<SharedString>) -> Self {
        self.why = why.into();
        self
    }

    /// Puts it in the review or out of it. Without this action the user has no choice left.
    pub fn on_flip(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_flip = Some(Rc::new(action));
        self
    }

    pub fn on_open(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for SendRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let goes = self.goes;
        let check = match self.on_flip {
            None if goes => icon(Icon::Check).size(px(14.)).text_color(c.added).into_any_element(),
            None => icon(Icon::Close).size(px(14.)).text_color(c.text_faint).into_any_element(),
            Some(action) => div()
                .id(SharedString::from(format!("flip-{}", self.id)))
                .test_support()
                .role(Role::CheckBox)
                .aria_label(self.title.clone())
                .aria_selected(goes)
                .tab_index(0)
                .row()
                .justify_center()
                .size(px(18.))
                .rounded(px(size::RADIUS_SMALL))
                .border_1()
                .border_color(if goes { c.inverse } else { c.line_strong })
                .when(goes, |el| el.bg(c.inverse).child(icon(Icon::Check).size(px(13.)).text_color(c.on_inverse)))
                .cursor_pointer()
                .focus_visible(move |s| s.border_color(c.text_strong))
                .on_click(move |event, window, cx| action(event, window, cx))
                .into_any_element(),
        };
        let head = div()
            .row()
            .gap(px(8.))
            .child(icon(self.mark.0).size(px(14.)).text_color(self.mark.1))
            .child(div().fill().truncate().type_row().strong().text_color(c.text_strong).child(self.title.clone()))
            .child(div().flex_none().type_code().type_small().text_color(c.text_faint).child(self.place));
        let under = |text: SharedString, hue: Hsla| {
            (!text.is_empty()).then(|| div().pl(px(22.)).pt(px(1.)).type_body().text_color(hue).child(text))
        };
        let open = div()
            .id(SharedString::from(format!("leaves-{}", self.id)))
            .test_support()
            .role(Role::Button)
            .aria_label(self.title)
            .tab_index(0)
            .col()
            .fill()
            .cursor_pointer()
            .focus_visible(move |s| s.bg(c.hover))
            .child(head)
            .children(under(self.text, c.text_soft))
            .children(under(self.why, c.text_strong))
            .when_some(self.on_open, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)));
        div()
            .flex()
            .items_start()
            .gap(px(12.))
            .py(px(9.))
            .border_t_1()
            .border_color(c.line)
            .child(div().row().flex_none().justify_center().w(px(18.)).min_h(px(20.)).child(check))
            .child(open)
    }
}

/// The bar at the bottom of the review: where it is, and the next step. The line under it goes down while the user can
/// still undo.
#[derive(IntoElement)]
pub struct RoundBar {
    text: SharedString,
    leaves: Option<Duration>,
    over: bool,
    is_tight: bool,
    actions: Vec<AnyElement>,
}

impl RoundBar {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), leaves: None, over: false, is_tight: false, actions: Vec::new() }
    }

    /// The page goes on behind the bar, so nothing hides it above.
    pub fn over(mut self) -> Self {
        self.over = true;
        self
    }

    /// There is only room for the buttons. A screen reader still says the text.
    pub fn tight(mut self, is_tight: bool) -> Self {
        self.is_tight = is_tight;
        self
    }

    /// The time that stays before it leaves, when the bar comes.
    pub fn leaves(mut self, after: Option<Duration>) -> Self {
        self.leaves = after;
        self
    }
}

/// One or two lines, or nothing. Without the room, the text goes to a line that the height cuts.
fn bar_text(text: SharedString, cx: &App) -> Div {
    let line = || div().h(px(40.));
    let is_short = text.chars().count() <= BAR_SHORT;
    let words = line().col().justify_center().child(div().line_clamp(2).child(text));
    let words = match is_short {
        true => words.flex_none(),
        false => words.flex_grow(1.).flex_shrink(1.).flex_basis(px(BAR_TEXT)).min_w(px(BAR_TEXT)),
    };
    let text = div().flex().flex_wrap().min_w_0().h(px(40.)).overflow_hidden().child(line()).child(words);
    text.type_body().text_color(cx.colors().text_soft)
}

impl ParentElement for RoundBar {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for RoundBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let fade = linear_gradient(180., linear_color_stop(c.pane.opacity(0.), 0.), linear_color_stop(c.pane, 1.));
        let shade = div().absolute().left_0().right_0().top(px(-24.)).h(px(24.)).bg(fade);
        let drain = self.leaves.map(|after| super::note::drain(after, cx));
        let bar = div()
            .id("round-bar")
            .test_support()
            .role(Role::Status)
            .aria_label(self.text.clone())
            .occlude()
            .relative()
            .row()
            .max_w(px(COLUMN))
            .min_h(px(44.))
            .overflow_hidden()
            .gap(px(8.))
            .pl(px(if self.is_tight { 7. } else { 14. }))
            .pr(px(7.))
            .rounded(px(size::RADIUS_CARD))
            .bg(c.raised)
            .border_1()
            .border_color(c.edge())
            .shadow_sm()
            .when(!self.is_tight, |el| el.child(bar_text(self.text, cx).mr(px(10.))))
            .children(self.actions)
            .children(drain);
        div()
            .relative()
            .flex_none()
            .flex()
            .justify_center()
            .px(px(EDGE))
            .pb(px(14.))
            .when(!self.over, |el| el.child(shade))
            .child(bar)
    }
}
