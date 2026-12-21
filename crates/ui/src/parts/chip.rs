use super::{OnClick, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{App, ClickEvent, ElementId, SharedString, TestSupportExt as _, Window, div, prelude::*, px};
use std::rc::Rc;

/// A subject of a thread: a repo or a PR. A click shows it beside the thread.
#[derive(IntoElement)]
pub struct Chip {
    id: ElementId,
    icon: Icon,
    label: SharedString,
    count: Option<usize>,
    selected: bool,
    on_click: OnClick,
}

impl Chip {
    pub fn new(
        id: impl Into<ElementId>,
        icon: Icon,
        label: impl Into<SharedString>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), icon, label: label.into(), count: None, selected: false, on_click: Rc::new(on_click) }
    }

    pub fn count(mut self, count: usize) -> Self {
        self.count = (count > 0).then_some(count);
        self
    }

    /// The subject that shows beside the thread now.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl RenderOnce for Chip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let on = self.selected;
        let on_click = self.on_click;
        div()
            .id(self.id)
            .test_support()
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(self.label.clone())
            .aria_selected(on)
            .tab_index(0)
            .row()
            .flex_none()
            .gap(px(6.))
            .h(px(size::BUTTON_SMALL))
            .px(px(9.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line_strong.opacity(0.))
            .whitespace_nowrap()
            .text_color(if on { c.text } else { c.text_soft })
            .when(on, |el| el.bg(c.active))
            .cursor_pointer()
            .hover(move |s| s.bg(if on { c.active } else { c.hover }).text_color(c.text))
            .active(|s| s.opacity(0.75))
            .focus_visible(move |s| s.border_color(c.link))
            .child(icon(self.icon).size(px(14.)))
            .child(self.label)
            .children(self.count.map(|n| div().type_small().text_color(c.text_faint).child(n.to_string())))
            .on_click(move |event, window, cx| {
                cx.stop_propagation();
                on_click(event, window, cx);
            })
    }
}
