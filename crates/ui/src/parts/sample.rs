//! What a setting gives, shown beside it. A sample looks like the real part and does nothing: no click, no Tab key.

use super::{Avatar, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, Div, ElementId, IntoElement, SharedString, TestSupportExt as _, accesskit::Role, div, prelude::*,
    px,
};

/// A sample in its box. `says` is what a screen reader reads in place of it.
pub fn sample(
    id: impl Into<ElementId>,
    says: impl Into<SharedString>,
    parts: impl IntoIterator<Item = impl IntoElement>,
    cx: &App,
) -> Div {
    let cover = div().absolute().top_0().left_0().size_full().block_mouse_except_scroll();
    let shown = div()
        .id(id)
        .test_support()
        .role(Role::Image)
        .aria_label(says)
        .relative()
        .col()
        .px(px(16.))
        .py(px(14.))
        .rounded(px(size::RADIUS_CARD))
        .bg(cx.colors().window)
        .children(parts)
        .child(cover);
    div().pt(px(8.)).pb(px(12.)).child(shown)
}

/// A notice as wide as in the sidebar.
pub fn sample_notice(notice: impl IntoElement) -> Div {
    /// The box keeps its height when the notice changes, so the rows under it do not move.
    const HIGH: f32 = 112.;
    div().col().justify_center().w(px(size::SIDEBAR - 16.)).max_w_full().min_h(px(HIGH)).mx_auto().child(notice)
}

/// A message of the user, the answer of Claude, and a small line under it.
pub fn sample_talk(
    ask: impl Into<SharedString>,
    answer: impl Into<SharedString>,
    note: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let ask = div()
        .max_w(gpui_kit::relative(0.8))
        .px(px(14.))
        .py(px(8.))
        .rounded(px(size::RADIUS_FLOATING))
        .bg(c.active)
        .text_color(c.text_strong)
        .child(ask.into());
    div()
        .col()
        .gap(px(12.))
        .type_message()
        .text_color(c.text)
        .child(div().flex().justify_end().child(ask))
        .child(div().child(answer.into()))
        .child(div().type_body().text_color(c.text_soft).child(note.into()))
}

/// A comment of a review: who, where, the text, then when it leaves.
pub fn sample_comment(
    who: impl Into<SharedString>,
    place: impl Into<SharedString>,
    text: impl Into<SharedString>,
    foot: impl IntoIterator<Item = SharedString>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let who = who.into();
    let head = div()
        .row()
        .gap(px(9.))
        .child(div().strong().text_color(c.text_strong).child(who.clone()))
        .child(div().fill().truncate().text_color(c.text_soft).child(place.into()));
    let foot = foot.into_iter().map(|part| div().child(part));
    div().flex().items_start().gap(px(12.)).child(Avatar::new(who).size(26.)).child(
        div()
            .col()
            .fill()
            .min_w_0()
            .gap(px(3.))
            .type_row()
            .text_color(c.text)
            .child(head)
            .child(div().child(text.into()))
            .child(div().row().gap(px(10.)).pt(px(4.)).type_small().text_color(c.text_soft).children(foot)),
    )
}

/// A line of the work of Claude. A nested one is a step of the line above.
pub fn sample_line(glyph: Icon, text: impl Into<SharedString>, nested: bool, cx: &App) -> AnyElement {
    let c = cx.colors();
    div()
        .row()
        .when(nested, |el| el.ml(px(7.)).pl(px(17.)).border_l_1().border_color(c.line_strong))
        .gap(px(10.))
        .min_h(px(24.))
        .type_body()
        .text_color(c.text_soft)
        .child(icon(glyph).size(px(size::ICON_SMALL)).text_color(c.text_faint))
        .child(div().fill().truncate().child(text.into()))
        .into_any_element()
}

/// What Claude says between its tools.
pub fn sample_text(text: impl Into<SharedString>, cx: &App) -> AnyElement {
    div().py(px(4.)).type_row().text_color(cx.colors().text).child(text.into()).into_any_element()
}

/// The lines that a tool gave back, under its own line. `foot` says what the lines are.
pub fn sample_output(
    lines: impl IntoIterator<Item = SharedString>,
    foot: impl Into<SharedString>,
    cx: &App,
) -> AnyElement {
    let c = cx.colors();
    div()
        .col()
        .ml(px(24.))
        .my(px(4.))
        .px(px(12.))
        .py(px(6.))
        .rounded(px(size::RADIUS))
        .bg(c.raised)
        .type_code()
        .text_color(c.text_soft)
        .children(lines.into_iter().map(|line| div().truncate().child(line)))
        .child(div().type_small().pt(px(4.)).text_color(c.text_faint).child(foot.into()))
        .into_any_element()
}
