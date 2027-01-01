//! The parts of a page that the user reads: its column in the middle of the window, its head, its sections and its
//! facts.

use super::icon;
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, Div, ElementId, SharedString, Stateful, TestSupportExt as _, accesskit::Role, div, prelude::*, px,
};

/// Under this width the head of a page puts its actions under its title.
const TITLE_MIN: f32 = 360.;
/// Under this width the text of a page leaves the right column to its facts and goes under them.
const TEXT_MIN: f32 = 420.;
/// The facts above the text do not take more than this width.
const FACTS_ABOVE: f32 = 360.;

/// The place of the page beside the sidebar, with the line of the engine at its top. `spot` is its name for the points
/// that cover it, see [`crate::pixel::spot`].
pub fn page_place(
    is_beside: bool,
    line: Option<AnyElement>,
    page: impl IntoElement,
    spot: &'static str,
    cx: &App,
) -> Div {
    let c = cx.colors();
    div()
        .relative()
        .col()
        .fill()
        .h_full()
        .overflow_hidden()
        .bg(c.pane)
        .border_t_1()
        .when(is_beside, |el| el.border_l_1().rounded_tl(px(size::RADIUS_CARD)))
        .border_color(c.line)
        .children(line)
        .child(div().flex_1().w_full().min_h_0().child(page))
        .child(crate::pixel::spot(spot))
}

/// The width of the page, in the middle of the window.
pub fn page_column() -> Div {
    div().w_full().max_w(px(size::PAGE + 2. * size::PAGE_MARGIN)).mx_auto().px(px(size::PAGE_MARGIN))
}

/// The title and the lines under it on the left, the actions on the right. A narrow place puts the actions under the
/// title.
pub fn page_title(title: impl IntoElement, actions: impl IntoIterator<Item = impl IntoElement>) -> Div {
    let title = div().col().flex_grow(1.).flex_basis(px(TITLE_MIN)).min_w_0().child(title);
    div()
        .flex()
        .flex_wrap()
        .items_start()
        .gap_x(px(24.))
        .gap_y(px(14.))
        .child(title)
        .child(div().row().flex_wrap().max_w_full().gap(px(6.)).children(actions))
}

/// The buttons of the top bar after the mark: the sidebar, then back and forward, which are close to each other.
pub fn top_ways(sidebar: impl IntoElement, back: impl IntoElement, forward: impl IntoElement) -> Div {
    let ways = div().row().gap(px(2.)).child(back).child(forward);
    div().row().flex_none().gap(px(6.)).pl(px(5.)).pr(px(4.)).child(sidebar).child(ways)
}

/// The column of what the user writes, under a conversation.
pub fn write_dock(margin: f32, parts: impl IntoIterator<Item = AnyElement>) -> Div {
    let column = div().relative().w_full().max_w(px(size::WRITE)).col().children(parts);
    div().w_full().flex().justify_center().px(px(margin)).pt(px(4.)).pb(px(8.)).child(column)
}

/// The line of marks under the title of a page: its state, the place it comes from.
pub fn page_marks() -> Div {
    div().row().flex_wrap().gap_x(px(18.)).gap_y(px(4.)).mt(px(8.))
}

/// A link in the head of a page. The arrow says that it opens elsewhere: in a panel or in the browser.
pub fn page_link(id: impl Into<ElementId>, text: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let link = cx.colors().link;
    div()
        .id(id)
        .role(Role::Link)
        .tab_index(0)
        .row()
        .gap(px(5.))
        .min_w_0()
        .cursor_pointer()
        .text_color(link)
        .border_b_1()
        .border_color(link.opacity(0.))
        .hover(move |s| s.border_color(link))
        .focus_visible(move |s| s.border_color(link))
        .child(div().truncate().child(text.into()))
        .child(icon(Icon::External).size(px(12.)).flex_none())
}

/// The text of a page, with its facts in a column on the right. A narrow place puts the facts above the text: they
/// come first in the reversed row, and the text takes the extra width before them.
pub fn page_body(text: impl IntoElement, facts: impl IntoElement) -> Div {
    let facts = div().flex_grow(1.).flex_basis(px(size::PAGE_SIDE)).max_w(px(FACTS_ABOVE)).min_w_0().child(facts);
    let text = div().flex_grow(1000.).flex_shrink(1.).flex_basis(px(TEXT_MIN)).min_w_0().child(text);
    div()
        .flex()
        .flex_row_reverse()
        .flex_wrap()
        .justify_start()
        .items_start()
        .gap_x(px(48.))
        .gap_y(px(32.))
        .child(facts)
        .child(text)
}

/// The title of a part of the page, over a line. A child added after it goes on the right.
pub fn page_section(title: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .pb(px(7.))
        .mb(px(12.))
        .border_b_1()
        .border_color(cx.colors().line)
        .child(div().strong().child(title.into()))
}

/// A fact in words: its name on the left, its value on the right. A long value is cut.
pub fn fact(name: impl Into<SharedString>, value: impl Into<SharedString>, cx: &App) -> Div {
    fact_line(name, div().min_w_0().truncate().child(value.into()), cx)
}

/// A fact: its name on the left, its value on the right.
pub fn fact_line(name: impl Into<SharedString>, value: impl IntoElement, cx: &App) -> Div {
    let name = div().flex_none().text_color(cx.colors().text_faint).child(name.into());
    div().flex().gap(px(12.)).child(name).child(div().fill().flex().justify_end().child(value))
}

/// A name in a column of fixed width, then its controls. The controls of a group line up.
pub fn label_line(
    name: impl Into<SharedString>,
    controls: impl IntoIterator<Item = impl IntoElement>,
    cx: &App,
) -> Div {
    let name = div().flex_none().w(px(96.)).text_color(cx.colors().text_soft).child(name.into());
    let controls = div().row().gap(px(4.)).children(controls);
    div().flex().items_center().gap(px(16.)).min_h(px(size::BUTTON)).child(name).child(controls)
}

/// A [`label_line`] that belongs to the line above it, such as the zoom of a chosen image. Its name steps in.
pub fn sub_line(name: impl Into<SharedString>, controls: impl IntoIterator<Item = impl IntoElement>, cx: &App) -> Div {
    let name = div().flex_none().w(px(96.)).pl(px(12.)).text_color(cx.colors().text_faint).child(name.into());
    let controls = div().row().gap(px(4.)).children(controls);
    div().flex().items_center().gap(px(16.)).min_h(px(size::BUTTON)).child(name).child(controls)
}

/// A fact with an action after its value, such as a button that looks again. A wrong value has the color of a signal.
pub fn fact_action(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    value: impl Into<SharedString>,
    wrong: bool,
    action: impl IntoElement,
    cx: &App,
) -> Div {
    let color = if wrong { cx.colors().signal_text } else { cx.colors().text };
    let value = div().id(id.into()).test_support().text_color(color).child(value.into());
    fact_line(name, div().flex().items_center().gap(px(12.)).child(value).child(action), cx).items_center()
}

/// A group of facts under the first ones, with a small title.
pub fn fact_group(title: impl Into<SharedString>, cx: &App) -> Div {
    let title = div().type_small().truncate().text_color(cx.colors().text_faint).child(title.into());
    div().col().gap(px(6.)).pt(px(10.)).child(title)
}

/// A part of a form: its title and its help, then its controls under them. Each control keeps its own width.
pub fn form_part(title: impl Into<SharedString>, help: impl Into<SharedString>, cx: &App) -> Div {
    let help = div().type_small().text_color(cx.colors().text_faint).child(help.into());
    div()
        .col()
        .items_start()
        .gap(px(10.))
        .child(div().col().gap(px(2.)).child(div().strong().child(title.into())).child(help))
}

/// A line that says a state, such as a wait or an empty list. A button can follow the text.
pub fn faint_line(text: impl Into<SharedString>, cx: &App) -> Div {
    div().row().gap(px(10.)).text_color(cx.colors().text_faint).child(div().fill().child(text.into()))
}

/// A line of a list in the column of the page. A line of a list has no automatic margin, so the box around it
/// centers it.
pub fn page_line(content: impl IntoElement) -> Div {
    div().w_full().flex().justify_center().child(page_column().child(content))
}
