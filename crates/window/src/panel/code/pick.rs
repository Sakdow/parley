//! What the user can do with the lines that he chose, in the diff and in the editor.

use crate::{go::AddSelection, keys, words};
use ui::prelude::*;

/// At the bottom of the view, always at the same place. `ask` is absent if no thread can receive the lines.
pub fn bar(
    count: usize,
    ask: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    copy: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let c = *cx.colors();
    let bar =
        div()
            .id("picked")
            .floating(cx)
            .occlude()
            .row()
            .gap(px(4.))
            .pl(px(12.))
            .pr(px(4.))
            .h(px(36.))
            .child(div().type_small().text_color(c.text_faint).pr(px(4.)).child(words::count(count, "line")))
            .child(Button::new("copy-lines", "Copy").small().quiet().on_click(copy))
            .children(ask.map(|ask| {
                Button::new("ask-lines", "Ask Claude").small().key(keys::of::<AddSelection>(cx)).on_click(ask)
            }));
    div().absolute().bottom(px(12.)).right(px(16.)).child(bar).into_any_element()
}
