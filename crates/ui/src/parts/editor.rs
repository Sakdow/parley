use crate::{Tokens as _, size, style};
use gpui_kit::{
    App, Entity, SharedString, Styled,
    component::{
        Sizable as _, Size,
        input::{Editor, EditorState, GutterStyle},
    },
    px, relative,
};

/// A file that the user can change. The font and the height of a line are those of `code::line`.
pub fn code_editor(state: &Entity<EditorState>, name: impl Into<SharedString>, cx: &App) -> Editor {
    let c = cx.colors();
    let gutter = GutterStyle::default()
        .with_gap(px(2.))
        .with_line_number_color(c.text_faint.opacity(0.8))
        .with_active_line_number_color(c.text_soft)
        .with_line_number_font_size(px(11.5));
    Editor::new(state)
        .with_size(Size::XSmall)
        .appearance(false)
        .bordered(false)
        .h(relative(1.))
        .font_family(style::mono())
        .text_size(style::text(12.5))
        .line_height(px(size::CODE_LINE))
        .gutter_style(gutter)
        .aria_label(name)
}
