//! The parts that the user ticks.

use super::On;
use crate::{Icon, Layout as _, Tokens as _, Type as _, icon, size};
use gpui_kit::{
    AnyElement, App, Div, ElementId, SharedString, TestSupportExt as _, Window, accesskit::Role, div, prelude::*, px,
};
use std::rc::Rc;

/// A line that the user ticks, such as a comment that goes with a review. A click on the line ticks it or not.
#[derive(IntoElement)]
pub struct CheckRow {
    id: ElementId,
    text: SharedString,
    on: bool,
    mark: Option<AnyElement>,
    name: Option<SharedString>,
    end: Option<SharedString>,
    on_toggle: Option<On<bool>>,
}

impl CheckRow {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>, on: bool) -> Self {
        Self { id: id.into(), text: text.into(), on, mark: None, name: None, end: None, on_toggle: None }
    }

    /// Before the name, such as a dot.
    pub fn mark(mut self, mark: impl IntoElement) -> Self {
        self.mark = Some(mark.into_any_element());
        self
    }

    /// A short name before the text, such as a kind.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// At the right end, such as a place in a file.
    pub fn end(mut self, end: impl Into<SharedString>) -> Self {
        self.end = Some(end.into());
        self
    }

    /// Gets the new value. A line without it cannot change.
    pub fn on_toggle(mut self, action: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(action));
        self
    }
}

/// On is filled in the color of the main action and off is an outline, as a [`super::Switch`].
pub(super) fn check_box(on: bool, cx: &App) -> Div {
    let c = *cx.colors();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(16.))
        .rounded(px(4.))
        .border_1()
        .border_color(if on { c.inverse } else { c.line_strong })
        .when(on, |el| el.bg(c.inverse).child(icon(Icon::Check).size(px(12.)).text_color(c.on_inverse)))
}

impl RenderOnce for CheckRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let on = self.on;
        div()
            .id(self.id)
            .test_support()
            .role(Role::CheckBox)
            .aria_label(self.text.clone())
            .aria_toggled(on.into())
            .row()
            .gap(px(8.))
            .w_full()
            .min_h(px(size::NAV_ROW))
            .px(px(10.))
            .border_1()
            .border_color(c.line.opacity(0.))
            .child(check_box(on, cx))
            .children(self.mark)
            .children(self.name.map(|name| div().flex_none().text_color(c.text_soft).child(name)))
            .child(div().fill().truncate().text_color(if on { c.text } else { c.text_faint }).child(self.text))
            .children(self.end.map(|end| div().flex_none().type_small().text_color(c.text_faint).child(end)))
            .when_some(self.on_toggle, |el, action| {
                el.cursor_pointer()
                    .tab_index(0)
                    .focus_visible(move |s| s.border_color(c.text_strong))
                    .hover(move |s| s.bg(c.hover))
                    .on_click(move |_, window, cx| action(!on, window, cx))
            })
    }
}
