//! The messages that wait for the end of the turn, above the message box. They change until they leave.

use super::ThreadView;
use crate::{client::Ask as _, go, words};
use gpui_kit::component::input::{InputEvent, TextareaState};
use protocol::{Command, QueuedAction, Turn, TurnId, TurnState};
use ui::prelude::*;

/// The lines of the text area of a message that waits.
const ROWS: (usize, usize) = (1, 8);

/// The message that the user changes, and its text area.
pub(super) struct Editing {
    turn: TurnId,
    /// The text that leaves if the user saves nothing.
    old: String,
    input: Entity<TextareaState>,
    _input: Subscription,
}

impl ThreadView {
    pub(super) fn queue(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let turns: Vec<Turn> = cx
            .replica()
            .open
            .get(&self.id)
            .map(|open| open.turns.values().filter(|turn| waits(turn)).cloned().collect())
            .unwrap_or_default();
        if turns.is_empty() {
            return None;
        }
        let rows: Vec<AnyElement> = turns.iter().enumerate().map(|(at, turn)| self.queued(at, turn, cx)).collect();
        Some(div().col().gap(px(6.)).mb(px(8.)).children(rows))
    }

    fn queued(&self, at: usize, turn: &Turn, cx: &mut Context<Self>) -> AnyElement {
        let act = |action: QueuedAction| {
            let turn = turn.id.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                cx.command(Command::Queued { turn: turn.clone(), action: action.clone() });
            }
        };
        if let Some(editing) = self.editing.as_ref().filter(|editing| editing.turn == turn.id) {
            let caption = if at == 0 { "Sends first after this turn" } else { "Sends after this turn" };
            let save = cx.listener(|this, _: &ClickEvent, window, cx| this.save_queued(false, window, cx));
            let send = cx.listener(|this, _: &ClickEvent, window, cx| this.save_queued(true, window, cx));
            let remove = cx.listener(|this, _: &ClickEvent, _, cx| {
                let Some(editing) = this.editing.take() else { return };
                cx.command(Command::Queued { turn: editing.turn, action: QueuedAction::Remove });
                cx.notify();
            });
            return QueuedMessage::new(("queued", at), caption, "")
                .editor(text_area(&editing.input, "Queued message"))
                .hint("Enter saves")
                .actions([
                    Button::new(("queued-remove", at), "Remove").small().quiet().on_click(remove).into_any_element(),
                    Button::new(("queued-now", at), "Send now").small().on_click(send).into_any_element(),
                    Button::new(("queued-save", at), "Save").small().primary().on_click(save).into_any_element(),
                ])
                .into_any_element();
        }
        let text = turn.text.clone();
        let id = turn.id.clone();
        let edit = cx.listener(move |this, _: &ClickEvent, window, cx| this.edit_queued(id.clone(), &text, window, cx));
        let files = match turn.attachments.as_slice() {
            [] => None,
            [one] => Some(words::attached(one)),
            many => Some(words::count(many.len(), "file")),
        };
        QueuedMessage::new(("queued", at), if at == 0 { "Next:" } else { "Then:" }, turn.text.clone())
            .files(files)
            .actions([
                Button::icon(("queued-edit", at), Icon::Edit, "Edit").small().quiet().on_click(edit),
                Button::icon(("queued-now", at), Icon::ArrowUp, "Send now, Claude reads it at the next step")
                    .small()
                    .quiet()
                    .on_one_click(act(QueuedAction::SendNow)),
                Button::icon(("queued-remove", at), Icon::Close, "Remove from queue")
                    .small()
                    .quiet()
                    .on_one_click(act(QueuedAction::Remove)),
            ])
            .into_any_element()
    }

    fn edit_queued(&mut self, turn: TurnId, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        // The editor holds one message, so the change of the one before it is saved.
        self.save_queued(false, window, cx);
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(ROWS.0, ROWS.1).submit_on_enter(true));
        write_text(&input, text.to_string(), window, cx);
        input.focus_handle(cx).focus(window, cx);
        let typed = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.save_queued(false, window, cx);
            }
        });
        self.editing = Some(Editing { turn, old: text.to_string(), input, _input: typed });
        cx.notify();
    }

    /// An empty text keeps the editor open. "Remove" takes the message away.
    fn save_queued(&mut self, leaves: bool, window: &mut Window, cx: &mut Context<Self>) {
        let is_empty = |editing: &mut Editing| editing.text(cx).is_empty() && !editing.old.is_empty();
        let Some(editing) = self.editing.take_if(|editing| !is_empty(editing)) else { return };
        let (turn, text) = (editing.turn.clone(), editing.text(cx));
        if text != editing.old {
            let edit = Command::Queued { turn: turn.clone(), action: QueuedAction::Edit { text: text.clone() } };
            let saved = cx.command_result(edit);
            cx.spawn_in(window, async move |this, cx| {
                if saved.await.is_err() {
                    let _ = this.update_in(cx, |this, window, cx| this.write_again(&text, window, cx));
                }
            })
            .detach();
        }
        if leaves {
            cx.command(Command::Queued { turn, action: QueuedAction::SendNow });
        }
        self.composer.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// The turn can end while the user changes the message, so the old text leaves. The new one goes to the message box.
    pub(super) fn keep_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = cx.replica().open.get(&self.id) else { return };
        let is_gone = |editing: &mut Editing| !open.turns.values().any(|turn| turn.id == editing.turn && waits(turn));
        let Some(editing) = self.editing.take_if(is_gone) else { return };
        let text = editing.text(cx);
        if !text.is_empty() && text != editing.old {
            self.write_again(&text, window, cx);
            go::tell("The message already left. Your change is in the message box.", None, window, cx);
        }
        cx.notify();
    }

    pub(super) fn write_again(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |composer, cx| composer.quote(text, window, cx));
    }
}

impl Editing {
    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_string()
    }
}

/// Claude Code does not have it yet.
pub(super) fn waits(turn: &Turn) -> bool {
    turn.state == TurnState::Queued && !turn.sent
}
