//! What a tool got and what it gave back, under its line.

use crate::{Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{AnyElement, App, ElementId, SharedString, TestSupportExt as _, Window, div, prelude::*, px};

/// The block starts under the words of its line, after the icon, and ends where the line ends.
const LEFT: f32 = 17.;
const RIGHT: f32 = -8.;
const HEAD: f32 = 30.;

/// One part of a [`ToolBlock`]: its name, its buttons, then what it holds.
pub struct ToolPart {
    name: SharedString,
    actions: Vec<AnyElement>,
    body: AnyElement,
}

impl ToolPart {
    pub fn new(name: impl Into<SharedString>, body: impl IntoElement) -> Self {
        Self { name: name.into(), actions: Vec::new(), body: body.into_any_element() }
    }

    pub fn actions(mut self, actions: impl IntoIterator<Item = AnyElement>) -> Self {
        self.actions.extend(actions);
        self
    }
}

#[derive(IntoElement)]
pub struct ToolBlock {
    id: ElementId,
    parts: Vec<ToolPart>,
}

impl ToolBlock {
    pub fn new(id: impl Into<ElementId>, parts: Vec<ToolPart>) -> Self {
        Self { id: id.into(), parts }
    }
}

impl RenderOnce for ToolBlock {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let parts = self.parts.into_iter().enumerate().map(|(at, part)| {
            let head = div().row().justify_between().min_h(px(HEAD)).pl(px(12.)).pr(px(6.));
            let head = head.type_small().text_color(c.text_faint).child(part.name);
            div()
                .col()
                .pb(px(8.))
                .when(at > 0, |el| el.border_t_1().border_color(c.line))
                .child(head.child(div().row().flex_none().gap(px(2.)).children(part.actions)))
                .child(part.body)
        });
        let block = div().id(self.id).test_support().col().ml(px(LEFT)).mr(px(RIGHT)).mt(px(3.)).mb(px(9.));
        block.rounded(px(size::RADIUS_FIELD)).bg(c.window).children(parts)
    }
}
