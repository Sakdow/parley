use super::{icon, key_hint};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size, style};
use gpui_kit::{
    App, Div, Entity, Focusable as _, SharedString, Window,
    component::{
        Sizable as _, Size as ComponentSize,
        input::{Input, InputState, Textarea, TextareaState},
    },
    div,
    prelude::*,
    px,
};

/// One line of text to write.
#[derive(IntoElement)]
pub struct Field {
    state: Entity<InputState>,
    name: SharedString,
    icon: Option<Icon>,
    key: Option<SharedString>,
    bare: bool,
    code: bool,
}

impl Field {
    pub fn new(state: &Entity<InputState>, name: impl Into<SharedString>) -> Self {
        Self { state: state.clone(), name: name.into(), icon: None, key: None, bare: false, code: false }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// No edge, when the field is already in a framed area.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    pub fn code(mut self) -> Self {
        self.code = true;
        self
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let focused = self.state.focus_handle(cx).is_focused(window);
        div()
            .row()
            .w_full()
            .gap(px(8.))
            .text_color(c.text_faint)
            .when(!self.bare, |el| {
                el.h(px(32.)).px(px(10.)).rounded(px(8.)).bg(c.raised).border_1().border_color(if focused {
                    c.text_faint
                } else {
                    c.line_strong
                })
            })
            .children(self.icon.map(|i| icon(i).size(px(size::ICON_SMALL))))
            .child(
                div().fill().text_color(c.text).when(self.code, |el| el.type_code()).child(
                    Input::new(&self.state)
                        .aria_label(self.name)
                        .appearance(false)
                        .p_0()
                        .h(px(24.))
                        .text_size(style::text(13.)),
                ),
            )
            .children(self.key.map(|key| key_hint(key, cx)))
    }
}

/// Several lines of text to write, without an edge. The margin removes the padding that the toolkit puts
/// inside, so the text starts where the element starts.
pub fn text_area(state: &Entity<TextareaState>, name: impl Into<SharedString>) -> Div {
    area(state, name, 14., 22.)
}

/// The same with the size of the labels, for a text below a title.
pub fn detail_area(state: &Entity<TextareaState>, name: impl Into<SharedString>) -> Div {
    area(state, name, 13., 20.)
}

fn area(state: &Entity<TextareaState>, name: impl Into<SharedString>, text: f32, line: f32) -> Div {
    let size = ComponentSize::XSmall;
    let area = Textarea::new(state)
        .aria_label(name)
        .appearance(false)
        .with_size(size)
        .text_size(style::text(text))
        .line_height(px(line));
    div().mx(-size.input_px()).my(-size.input_py()).child(area)
}
