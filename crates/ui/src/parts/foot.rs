//! The line under the message box: what Claude knows, who works, and how full its context is.

use crate::{Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{App, Div, Stateful, TestSupportExt as _, accesskit::Role, base::ObservedElement, div, prelude::*, px};

pub fn foot_line() -> Div {
    div().row().justify_between().mt(px(6.)).mx(px(-5.))
}

/// A button of the line. It has no edge until the mouse or the keyboard is on it.
pub fn foot_item(id: &'static str, cx: &App) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .row()
        .gap(px(5.))
        .h(px(26.))
        .px(px(5.))
        .rounded(px(size::RADIUS))
        .type_small()
        .text_color(c.text_faint)
        .tab_index(0)
        .cursor_pointer()
        .hover(move |s| s.bg(c.raised).text_color(c.text))
        .focus_visible(move |s| s.bg(c.raised))
}
