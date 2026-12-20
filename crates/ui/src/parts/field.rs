use super::{CopyButton, icon, key_hint};
use crate::{Design, Icon, Layout as _, Tokens as _, Type as _, size, style};
use gpui_kit::{
    App, Div, ElementId, Entity, Focusable as _, HighlightStyle, Pixels, SharedString, StyleRefinement, Window,
    base::text::CodeBlock,
    component::{
        Sizable as _, Size as ComponentSize,
        input::{Input, InputState, Textarea, TextareaState},
        text::{TextView, TextViewState, TextViewStyle},
    },
    div,
    prelude::*,
    px, rems,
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

/// A text that Claude writes. The state stays in the view, so a scroll does not parse the text again.
pub fn prose(state: &Entity<TextViewState>, cx: &App) -> TextView {
    TextView::new(state).style(text_style(cx)).selectable(true).code_block_actions(code_actions)
}

/// A short text in Markdown.
pub fn markdown(id: impl Into<ElementId>, text: impl Into<SharedString>, cx: &App) -> TextView {
    TextView::markdown(id, text).style(text_style(cx)).selectable(true).code_block_actions(code_actions)
}

/// The language of a code block and the button that copies its code, above the first line.
fn code_actions(block: &CodeBlock, _: &mut Window, cx: &mut App) -> Div {
    let c = *cx.colors();
    let lang = block.lang().filter(|lang| !lang.is_empty());
    div()
        .row()
        .gap(px(4.))
        .pl(px(8.))
        .bg(c.window)
        .children(lang.map(|lang| div().type_small().text_color(c.text_faint).child(lang)))
        .child(CopyButton::new("copy-code", block.code(), "Copier le code"))
}

/// The language and the copy button of a code block sit above its first line, 8 px from its top.
const CODE_TOP: f32 = size::BUTTON_SMALL + 14.;

fn text_style(cx: &App) -> TextViewStyle {
    let c = *cx.colors();
    let design = Design::global(cx);
    let mut style = TextViewStyle::default()
        .paragraph_gap(rems(0.7))
        .heading_font_size(|level, _: Pixels| px(if level == 1 { 16. } else { 14. }))
        .code_block(
            StyleRefinement::default()
                .bg(c.window)
                .rounded(px(8.))
                .p(px(10.))
                .pt(px(CODE_TOP))
                .font_family(style::mono())
                .text_size(style::text(12.5))
                .line_height(px(size::CODE_LINE)),
        )
        .inline_code(HighlightStyle { background_color: Some(c.raised), ..Default::default() });
    style.highlight_theme = design.syntax.clone();
    style.is_dark = design.look.dark;
    style
}
