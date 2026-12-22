//! A block of code: a line with its language and the button that copies it, then the code.

use crate::{CopyButton, Icon, Layout as _, Palette, Tokens as _, Type as _, parts::icon, size, style};
use gpui_kit::{
    App, AvailableSpace, Div, Overflow, SharedString, StyleRefinement, Window, base::text::CodeBlock, canvas, div,
    point, prelude::*, px, size as area,
};

/// The height of the line above the code.
const HEAD: f32 = 30.;
/// The toolkit puts the actions of a block at this distance from its top and from its right.
const ACTIONS_INSET: f32 = 8.;

pub fn block(c: &Palette) -> StyleRefinement {
    let mut style = StyleRefinement::default()
        .bg(c.raised)
        .border_1()
        .border_color(c.line)
        .rounded(px(8.))
        .px(px(12.))
        .pt(px(HEAD + 9.))
        .pb(px(10.))
        .font_family(style::mono())
        .text_size(style::text(12.5))
        .line_height(px(size::CODE_LINE));
    // The line above the code takes the width of the area that this cut gives.
    style.overflow.x = Some(Overflow::Hidden);
    style
}

/// The line above the code. The toolkit has a place for actions in the corner only, so the line finds the width of
/// the block in the area where it can draw.
pub fn head(block: &CodeBlock, _: &mut Window, _: &mut App) -> impl IntoElement + use<> {
    let (lang, code) = (block.lang().unwrap_or_default(), block.code());
    canvas(
        move |bounds, window, cx| {
            let place = window.content_mask().bounds;
            let mut line = line(lang, cx).child(CopyButton::new("copy-code", code, "Copy code")).into_any_element();
            let space = area(place.size.width, px(HEAD)).map(AvailableSpace::Definite);
            line.layout_as_root(space, window, cx);
            line.prepaint_at(point(place.left(), bounds.top() - px(ACTIONS_INSET)), window, cx);
            line
        },
        |_, mut line, window, cx| line.paint(window, cx),
    )
    .size_0()
}

/// The language on the left. The caller adds the actions, which go to the right.
pub fn line(lang: SharedString, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .row()
        .w_full()
        .h(px(HEAD))
        .pl(px(12.))
        .pr(px(4.))
        .gap(px(2.))
        .border_b_1()
        .border_color(c.line)
        .child(div().fill().font_family(style::sans()).type_small().text_color(c.text_faint).child(lang))
}

/// A code outside a text of the toolkit, without colors. `foot` says what is wrong with it.
pub fn plain(head: Div, code: SharedString, foot: Option<SharedString>, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .w_full()
        .bg(c.raised)
        .border_1()
        .border_color(c.line)
        .rounded(px(8.))
        .child(head)
        .child(div().px(px(12.)).py(px(9.)).type_code().line_height(px(size::CODE_LINE)).child(code))
        .children(foot.map(|foot| {
            div()
                .row()
                .gap(px(8.))
                .min_h(px(34.))
                .px(px(12.))
                .py(px(6.))
                .border_t_1()
                .border_color(c.line)
                .type_small()
                .text_color(c.text_soft)
                .child(icon(Icon::Warning).size(px(size::ICON_SMALL)).text_color(c.removed))
                .child(div().fill().child(foot))
        }))
}
