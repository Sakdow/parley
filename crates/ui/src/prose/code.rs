//! A block of code. Under the pointer, its corner has the language and the button that copies the code.

use crate::{CopyButton, Icon, Layout as _, Palette, Tokens as _, Type as _, parts::icon, size, style};
use gpui_kit::{
    App, AvailableSpace, DispatchPhase, Div, HitboxBehavior, MouseMoveEvent, Overflow, SharedString, StyleRefinement,
    Window, base::text::CodeBlock, canvas, div, point, prelude::*, px, size as area,
};

/// The height of the line above a code that has actions.
const HEAD: f32 = 30.;
/// The toolkit puts the actions of a block at this distance from its top.
const ACTIONS_INSET: f32 = 8.;
/// Around the corner of a block.
const CORNER: f32 = 6.;

pub fn block(c: &Palette) -> StyleRefinement {
    let mut style = StyleRefinement::default()
        .bg(c.window)
        .border_0()
        .rounded(px(8.))
        .px(px(14.))
        .py(px(10.))
        .font_family(style::mono())
        .text_size(style::text(12.5))
        .line_height(px(size::CODE_LINE));
    // The corner finds the width of the block in the area that this cut gives.
    style.overflow.x = Some(Overflow::Hidden);
    style
}

/// The toolkit has a place for actions, but it does not say when the pointer is over the block.
pub fn corner(block: &CodeBlock, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let (lang, code) = (block.lang().filter(|lang| !lang.is_empty()), block.code());
    let focus = window.use_keyed_state("copy-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let shows = focus.clone();
    canvas(
        move |bounds, window, cx| {
            let place = window.content_mask().bounds;
            let hitbox = window.insert_hitbox(place, HitboxBehavior::Normal);
            let c = cx.colors();
            let mut corner = div()
                .row()
                .gap(px(6.))
                .rounded(px(size::RADIUS))
                .bg(c.window)
                .track_focus(&focus)
                .children(lang.map(|lang| {
                    div().pl(px(8.)).font_family(style::sans()).type_small().text_color(c.text_faint).child(lang)
                }))
                .child(CopyButton::new("copy-code", code, "Copy code"))
                .into_any_element();
            let space = area(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
            let taken = corner.layout_as_root(space, window, cx);
            let at = point(place.right() - taken.width - px(CORNER), bounds.top() - px(ACTIONS_INSET - CORNER));
            corner.prepaint_at(at, window, cx);
            (hitbox, corner)
        },
        move |_, (hitbox, mut corner), window, cx| {
            let is_over = hitbox.is_hovered(window);
            if is_over || shows.contains_focused(window, cx) {
                corner.paint(window, cx);
            }
            let view = window.current_view();
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && hitbox.is_hovered(window) != is_over {
                    cx.notify(view);
                }
            });
        },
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
