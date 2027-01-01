use super::{icon, key_hint};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size, style};
use gpui_kit::{
    App, Div, ElementId, Entity, Focusable as _, SharedString, TestSupportExt as _, Window,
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
    id: Option<ElementId>,
    state: Entity<InputState>,
    name: SharedString,
    icon: Option<Icon>,
    key: Option<SharedString>,
    bare: bool,
    code: bool,
    large: bool,
}

impl Field {
    pub fn new(state: &Entity<InputState>, name: impl Into<SharedString>) -> Self {
        Self {
            id: None,
            state: state.clone(),
            name: name.into(),
            icon: None,
            key: None,
            bare: false,
            code: false,
            large: false,
        }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// The name of the field for a test.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// No edge, when the field is already in a framed area.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// The text has the size of `field_area`, for a field under one.
    pub fn large(mut self) -> Self {
        self.large = true;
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
        let (text, height) = match (self.large, self.bare) {
            (true, _) => (14., 20.),
            (_, true) => (13., 24.),
            _ => (14., 24.),
        };
        let field = div()
            .row()
            .w_full()
            .gap(px(8.))
            .text_color(c.text_faint)
            .when(!self.bare, |el| {
                el.h(px(34.))
                    .px(px(11.))
                    .rounded(px(size::RADIUS_FIELD))
                    .bg(c.field())
                    .border_1()
                    .border_color(if focused { c.text_faint } else { c.line_strong })
            })
            .children(self.icon.map(|i| icon(i).size(px(size::ICON_SMALL))))
            .child(
                div().fill().text_color(c.text).when(self.code, |el| el.type_code()).child(
                    Input::new(&self.state)
                        .aria_label(self.name)
                        .appearance(false)
                        .p_0()
                        .h(px(height))
                        .text_size(style::text(text)),
                ),
            )
            .children(self.key.map(|key| key_hint(key, cx)));
        match self.id {
            Some(id) => field.id(id).test_support().into_any_element(),
            None => field.into_any_element(),
        }
    }
}

/// Several lines of text to write, without an edge. The margin removes the padding that the toolkit puts
/// inside, so the text starts where the element starts.
pub fn text_area(state: &Entity<TextareaState>, name: impl Into<SharedString>) -> Div {
    area(Textarea::new(state), name, 14., 22.)
}

/// The same with the lines of a field, for a text in a `write_box`.
pub fn field_area(state: &Entity<TextareaState>, name: impl Into<SharedString>) -> Div {
    area(Textarea::new(state), name, 14., 20.)
}

/// The same with the look of the title of a row, which wraps as the row does.
pub fn title_area(state: &Entity<TextareaState>, name: impl Into<SharedString>, cx: &App) -> Div {
    area(Textarea::new(state).text_color(cx.colors().text_strong), name, 14., 20.)
}

/// The same with the size of the labels, for a text below a title.
pub fn detail_area(state: &Entity<TextareaState>, name: impl Into<SharedString>) -> Div {
    area(Textarea::new(state), name, 13., 20.)
}

/// Puts a text in the area, with the cursor at its end. The toolkit alone puts the cursor at the start.
pub fn write_text(state: &Entity<TextareaState>, text: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    let text = text.into();
    let end = text.len();
    write_text_at(state, text, end, window, cx);
}

/// The same, with the cursor at this byte.
pub fn write_text_at(
    state: &Entity<TextareaState>,
    text: impl Into<SharedString>,
    cursor: usize,
    window: &mut Window,
    cx: &mut App,
) {
    let text = text.into();
    state.update(cx, |state, cx| {
        state.set_value(text, window, cx);
        state.set_selections(vec![(cursor..cursor, false)], cx);
    });
}

fn area(area: Textarea, name: impl Into<SharedString>, text: f32, line: f32) -> Div {
    let size = ComponentSize::XSmall;
    let area =
        area.aria_label(name).appearance(false).with_size(size).text_size(style::text(text)).line_height(px(line));
    div().mx(-size.input_px()).my(-size.input_py()).child(area)
}
