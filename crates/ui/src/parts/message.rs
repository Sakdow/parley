//! The message that starts something, and the line below a message box.

use super::{Button, WorkMark};
use crate::{Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{AnyElement, App, Div, IntoElement, SharedString, div, prelude::*, px};

/// The width of the window that asks.
const ASK: f32 = 640.;

/// Asks something of Claude: the text, what the text names, then where the message goes.
pub fn ask_card(text: impl IntoElement, under: Option<AnyElement>, foot: impl IntoElement, cx: &App) -> Div {
    let c = *cx.colors();
    let foot = div().pl(px(16.)).pr(px(10.)).py(px(8.)).border_t_1().border_color(c.line).child(foot);
    div()
        .floating(cx)
        .w(px(ASK))
        .max_w_full()
        .col()
        .child(div().px(px(18.)).pt(px(16.)).pb(px(8.)).child(text))
        .children(under.map(|under| div().px(px(10.)).pb(px(6.)).child(under)))
        .child(foot)
}

/// What the text names, such as a ticket. Enter opens it.
pub fn named_card(
    mark: Option<WorkMark>,
    title: impl Into<SharedString>,
    line: impl Into<SharedString>,
    place: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let title = div().truncate().text_color(c.text_strong).child(title.into());
    let line = div().truncate().type_small().text_color(c.text_soft).child(line.into());
    div()
        .row()
        .gap(px(12.))
        .py(px(10.))
        .pl(px(12.))
        .pr(px(10.))
        .rounded(px(size::RADIUS_FIELD))
        .bg(c.hover)
        .children(mark.map(|mark| mark.size(28.)))
        .child(div().col().fill().child(title).child(line))
        .child(div().flex_none().type_small().text_color(c.text_faint).child(place.into()))
}

/// The line below a message: its choices on the left, the button that sends it on the right.
pub fn message_foot(start: Vec<AnyElement>, end: Vec<AnyElement>) -> Div {
    let start = div().row().gap(px(2.)).fill().ml(px(-12.)).children(start);
    div().row().gap(px(4.)).child(start).children(end)
}

/// A search that finds nothing, with what the user can do in its place.
pub fn nothing_here(text: impl Into<SharedString>, acts: impl IntoIterator<Item = Button>, cx: &App) -> Div {
    let text = div().type_row().text_color(cx.colors().text_soft).child(text.into());
    div()
        .col()
        .items_center()
        .gap(px(10.))
        .pt(px(34.))
        .pb(px(30.))
        .child(text)
        .child(div().row().gap(px(8.)).children(acts))
}
