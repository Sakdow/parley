//! A comment that the user writes on a line of the diff.

use super::{
    OpenMenu,
    kind::{kind_mark, kind_name, kinds},
};
use crate::{
    client::Ask as _,
    go::{Attach, Close},
    keys,
    panel::diff::Spot,
};
use gpui_kit::component::input::TextareaState;
use protocol::{Anchor, Attachment, Command, DiffSide, MessageId, MessageKind, PullId};
use ui::prelude::*;

pub enum Ended {
    /// The message is in the review, or the user gave it up.
    Done,
    /// The engine refused the message, and its text stays.
    Refused,
}

pub struct Writing {
    pull: PullId,
    spot: Spot,
    /// The text of the line. It finds the line again when the pull request changes.
    line: SharedString,
    kind: MessageKind,
    menu: OpenMenu<()>,
    input: Entity<TextareaState>,
    sending: bool,
}

impl EventEmitter<Ended> for Writing {}

/// A line of the pull request for a message to Claude, with the comment that the message is about.
pub fn attachment_of(pull: &PullId, anchor: &Anchor, comment: Option<MessageId>, cx: &App) -> Option<Attachment> {
    let repo = cx.replica().pulls.get(pull)?.repo.clone()?;
    let Anchor { path, side, line, text } = anchor.clone();
    Some(Attachment::Lines { repo, path, from: line, to: line, text, old: side == DiffSide::Old, comment })
}

impl Writing {
    pub fn new(pull: PullId, spot: Spot, line: SharedString, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 16).placeholder("Comment on this line"));
        input.focus_handle(cx).focus(window, cx);
        cx.new(|cx| {
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            let (kind, menu) = (MessageKind::Issue, OpenMenu::new(cx));
            Self { pull, spot, line, kind, menu, input, sending: false }
        })
    }

    pub fn is_empty(&self, cx: &App) -> bool {
        self.input.read(cx).value().trim().is_empty()
    }

    fn anchor(&self) -> Anchor {
        let Spot { path, side, line } = self.spot.clone();
        Anchor { path: path.to_string(), side, line, text: self.line.to_string() }
    }

    /// Puts the comment in the review, one time.
    pub fn add(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() || std::mem::replace(&mut self.sending, true) {
            return;
        }
        let anchor = self.anchor();
        let answer = cx.command_result(Command::AddMessage { pull: self.pull.clone(), anchor, kind: self.kind, text });
        cx.spawn(async move |this, cx| {
            let added = answer.await.is_ok();
            let _ = this.update(cx, |this, cx| {
                this.sending = false;
                cx.emit(if added { Ended::Done } else { Ended::Refused });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "enter" && event.keystroke.modifiers.secondary(cx) {
            self.add(cx);
            cx.stop_propagation();
        }
    }
}

impl Focusable for Writing {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Writing {
    fn toggle_kinds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu.toggle((), window, cx);
        cx.notify();
    }

    fn kind(&self, cx: &mut Context<Self>) -> Div {
        let this = cx.weak_entity();
        let menu = self.menu.is(&()).then(|| {
            let (picked, closed) = (this.clone(), this.clone());
            let pick = move |kind, window: &mut Window, cx: &mut App| {
                let _ = picked.update(cx, |this, cx| {
                    this.kind = kind;
                    this.toggle_kinds(window, cx);
                });
            };
            let menu = kinds("new-kinds".into(), self.kind, self.menu.focus(), pick, cx);
            floating(Place::Below, menu, move |window, cx| {
                let _ = closed.update(cx, |this, cx| {
                    this.menu.close(window, cx);
                    cx.notify();
                });
            })
        });
        let toggle = cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_kinds(window, cx));
        with_menu(remark_kind("new-kind", kind_mark(self.kind, cx), kind_name(self.kind), toggle, cx), menu)
    }

    /// Escape closes the menu, then an empty box. A text stays.
    fn close(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        if !self.menu.close(window, cx) && self.is_empty(cx) {
            cx.emit(Ended::Done);
        }
        cx.notify();
    }
}

impl Render for Writing {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let drop = Button::new("drop-message", "Discard")
            .quiet()
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(Ended::Done)));
        let add = Button::new("add-message", "Add")
            .key(keys::fixed("secondary-enter", cx))
            .disabled(self.is_empty(cx))
            .busy(self.sending)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add(cx)));
        let ask = attachment_of(&self.pull, &self.anchor(), None, cx).map(|line| {
            let ask = cx.listener(move |this, _: &ClickEvent, window, cx| {
                if this.is_empty(cx) {
                    cx.emit(Ended::Done);
                }
                window.dispatch_action(Box::new(Attach(line.clone())), cx);
            });
            Button::new("ask-line", "Ask Claude").quiet().on_click(ask).into_any_element()
        });
        let actions = ask.into_iter().chain([drop.into_any_element(), add.into_any_element()]);
        let foot = write_foot("Leaves with the review", false, actions, cx);
        let focused = self.input.focus_handle(cx).is_focused(window);
        let area = plain_rows([
            self.kind(cx).into_any_element(),
            field_area(&self.input, "Comment on this line").into_any_element(),
        ]);
        write_box(area, focused, Some(foot), cx)
            .capture_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::close))
    }
}
