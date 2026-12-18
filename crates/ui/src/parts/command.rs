use super::{Button, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{App, ClickEvent, ClipboardItem, Div, ElementId, SharedString, Task, Window, div, prelude::*, px};
use std::time::Duration;

/// How long the button says that the copy is done.
const COPIED: Duration = Duration::from_secs(2);

/// A button that copies a text. It says for a moment that the copy is done.
#[derive(IntoElement)]
pub struct CopyButton {
    id: ElementId,
    text: SharedString,
    name: SharedString,
    has_label: bool,
}

impl CopyButton {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self { id: id.into(), text: text.into(), name: name.into(), has_label: false }
    }

    /// Shows its name beside the icon.
    pub fn label(mut self) -> Self {
        self.has_label = true;
        self
    }
}

impl RenderOnce for CopyButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let copied = window.use_keyed_state(self.id.clone(), cx, |_, _| None::<Task<()>>);
        let (glyph, name) =
            if copied.read(cx).is_some() { (Icon::Check, "Copié".into()) } else { (Icon::Copy, self.name) };
        let text = self.text;
        let copy = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
            copied.update(cx, |copied, cx| {
                *copied = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(COPIED).await;
                    let _ = this.update(cx, |copied, cx| {
                        *copied = None;
                        cx.notify();
                    });
                }));
                cx.notify();
            });
        };
        let button =
            if self.has_label { Button::new(self.id, name).before(glyph) } else { Button::icon(self.id, glyph, name) };
        button.small().on_click(copy)
    }
}

/// A command to run in a terminal, with the button that copies it. `id` is the id of the button.
pub fn command_line(id: impl Into<ElementId>, command: impl Into<SharedString>, cx: &App) -> Div {
    let c = cx.colors();
    let command = command.into();
    div()
        .row()
        .gap(px(6.))
        .h(px(size::BUTTON_SMALL))
        .pl(px(8.))
        .rounded(px(size::RADIUS))
        .bg(c.pane)
        .border_1()
        .border_color(c.line)
        .child(icon(Icon::Terminal).size(px(size::ICON_SMALL)).text_color(c.text_faint))
        .child(div().fill().truncate().type_code().text_color(c.text).child(command.clone()))
        .child(CopyButton::new(id, command, "Copier la commande"))
}
