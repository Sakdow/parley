//! A message that the user writes himself on a line of the diff.

use super::card::{kind_button, kinds};
use crate::{client::Ask as _, keys, panel::diff::Spot};
use gpui_kit::component::input::TextareaState;
use protocol::{Anchor, Command, MessageKind, PullId};
use ui::prelude::*;

/// The message is in the review, or the user gave it up.
pub struct Done;

pub struct Writing {
    pull: PullId,
    spot: Spot,
    /// The text of the line. It finds the line again when the pull request changes.
    line: SharedString,
    kind: MessageKind,
    kinds: bool,
    input: Entity<TextareaState>,
    sending: bool,
}

impl EventEmitter<Done> for Writing {}

impl Writing {
    pub fn new(pull: PullId, spot: Spot, line: SharedString, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let input = cx
            .new(|cx| TextareaState::new(window, cx).auto_grow(2, 16).placeholder("Écrire un message sur cette ligne"));
        input.focus_handle(cx).focus(window, cx);
        cx.new(|cx| {
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            Self { pull, spot, line, kind: MessageKind::Issue, kinds: false, input, sending: false }
        })
    }

    pub fn is_empty(&self, cx: &App) -> bool {
        self.input.read(cx).value().trim().is_empty()
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() || std::mem::replace(&mut self.sending, true) {
            return;
        }
        let Spot { path, side, line } = self.spot.clone();
        let anchor = Anchor { path: path.to_string(), side, line, text: self.line.to_string() };
        let answer = cx.command_result(Command::AddMessage { pull: self.pull.clone(), anchor, kind: self.kind, text });
        cx.spawn(async move |this, cx| {
            let added = answer.await.is_ok();
            let _ = this.update(cx, |this, cx| {
                this.sending = false;
                if added {
                    cx.emit(Done);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "enter" if event.keystroke.modifiers.secondary(cx) => self.add(cx),
            "escape" if self.is_empty(cx) => cx.emit(Done),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Focusable for Writing {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for Writing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let close = {
            let this = cx.weak_entity();
            move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.kinds = false;
                    cx.notify();
                });
            }
        };
        let menu = self.kinds.then(|| {
            let this = cx.weak_entity();
            let menu = kinds("new-kinds".into(), self.kind, move |kind, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    (this.kind, this.kinds) = (kind, false);
                    cx.notify();
                });
            });
            floating(Place::Below, menu, close)
        });
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.kinds = !this.kinds;
            cx.notify();
        });
        div()
            .capture_key_down(cx.listener(Self::key_down))
            .col()
            .border_1()
            .border_color(c.line_strong)
            .rounded(px(size::RADIUS_CARD))
            .bg(c.raised)
            .child(
                div()
                    .col()
                    .px(px(12.))
                    .pt(px(7.))
                    .pb(px(8.))
                    .gap(px(6.))
                    .child(
                        div().row().h(px(26.)).child(
                            div()
                                .relative()
                                .child(kind_button("new-kind".into(), self.kind, cx).on_click(toggle).test_support())
                                .children(menu),
                        ),
                    )
                    .child(text_area(&self.input, "Message sur cette ligne")),
            )
            .child(
                div()
                    .row()
                    .gap(px(4.))
                    .px(px(6.))
                    .pb(px(6.))
                    .child(
                        Button::new("add-message", "Ajouter")
                            .small()
                            .disabled(self.is_empty(cx))
                            .busy(self.sending)
                            .tip(format!("Il part avec les autres messages  {}", keys::fixed("secondary-enter", cx)))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add(cx))),
                    )
                    .child(
                        Button::new("drop-message", "Abandonner")
                            .quiet()
                            .small()
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(Done))),
                    ),
            )
    }
}
