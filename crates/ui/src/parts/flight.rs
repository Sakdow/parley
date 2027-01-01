//! A message or an answer on its way to its place in the conversation.

use super::ChoiceRow;
use crate::{
    Tokens as _, Type as _,
    motion::{ease_in_out, ease_out},
    pixel::spot,
    size,
};
use gpui_kit::{AnyElement, App, Bounds, Div, Pixels, Point, SharedString, div, point, prelude::*, px};

/// The space around the text of a message.
const SIDE: f32 = 14.;
const TOP: f32 = 9.;

/// `from` is the text in the box and `to` the message in the conversation, both in the window. `over` is the corner of
/// the parent. `part` goes from 0 to 1.
pub fn message_flight(
    text: SharedString,
    from: Bounds<Pixels>,
    to: Bounds<Pixels>,
    over: Point<Pixels>,
    part: f32,
    cx: &App,
) -> AnyElement {
    let done = ease_out(part.clamp(0., 1.));
    let start = from.origin - point(px(SIDE), px(TOP));
    let place = start + (to.origin - start) * done - over;
    // The frame of the message comes when the text is out of the box.
    let back = cx.colors().hover.opacity(((part - 0.3) / 0.5).clamp(0., 1.));
    div()
        .absolute()
        .left(place.x)
        .top(place.y)
        .w(to.size.width)
        .max_h(to.size.height)
        .overflow_hidden()
        .px(px(SIDE))
        .py(px(TOP))
        .rounded(px(size::RADIUS_FLOATING))
        .bg(back)
        .type_message()
        .text_color(cx.colors().text)
        .child(text)
        .into_any_element()
}

/// The option that the user took, on its way from the question to its line in the conversation. It goes away as it
/// arrives. `to` is `None` while the line is not on the screen, and the option then goes away at its place.
pub fn choice_flight(
    row: ChoiceRow,
    from: Bounds<Pixels>,
    to: Option<Bounds<Pixels>>,
    page: Bounds<Pixels>,
    part: f32,
    cx: &App,
) -> AnyElement {
    let done = ease_in_out(part.clamp(0., 1.));
    let end = to.map_or(from.origin, |to| point(to.left(), to.center().y - from.size.height / 2.));
    let end = point(end.x, end.y.max(page.top()));
    let place = from.origin + (end - from.origin) * done - page.origin;
    div()
        .absolute()
        .left(place.x)
        .top(place.y)
        .w(from.size.width)
        .rounded(px(size::RADIUS_FIELD))
        .bg(cx.colors().active)
        .opacity(1. - ((done - 0.7) / 0.3).clamp(0., 1.))
        .child(row)
        .into_any_element()
}

/// A question that closes from its top, from its height `full` down to `end`, the height of the lines `after` it. They
/// come with the light `comes`. Nothing in it takes a click.
pub struct Closing {
    pub full: Pixels,
    pub end: Pixels,
    pub part: f32,
    pub comes: f32,
}

impl Closing {
    /// The lines tell their height under `name`.
    pub fn draw(self, question: AnyElement, after: Vec<AnyElement>, name: SharedString) -> AnyElement {
        let low = || div().absolute().left_0().right_0().bottom_0();
        let after = (!after.is_empty()).then(|| low().opacity(self.comes).child(spot(name)).children(after));
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(self.full + (self.end - self.full) * ease_in_out(self.part))
            .overflow_hidden()
            .child(low().h(self.full).child(question))
            .children(after)
            .child(div().absolute().inset_0().occlude())
            .into_any_element()
    }
}

/// Keeps the place of something while it flies elsewhere.
pub fn away(content: impl IntoElement, flies: bool) -> Div {
    div().when(flies, |el| el.invisible()).child(content)
}

/// Hides the part under it, in the color of the page.
pub fn page_lid(cx: &App) -> Div {
    div().absolute().inset_0().bg(cx.colors().pane)
}

/// Something under the points that hide it or show it.
pub fn veiled(content: impl IntoElement, veil: Option<AnyElement>) -> Div {
    div().relative().child(content).children(veil)
}
