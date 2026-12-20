//! The messages that wait for the end of the turn, above the message box. They change until they leave.

use super::ThreadView;
use crate::client::Ask as _;
use gpui_kit::component::input::{InputEvent, TextareaState};
use protocol::{Command, QueuedAction, Turn, TurnId, TurnState};
use ui::prelude::*;

/// The lines of the text area of a message that waits.
const ROWS: (usize, usize) = (1, 8);

/// The message that the user changes, and its text area.
pub(super) struct Editing {
    turn: TurnId,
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
        if self.editing.as_ref().is_some_and(|editing| !turns.iter().any(|turn| turn.id == editing.turn)) {
            self.editing = None;
        }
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
            let caption = if at == 0 { "Part à la fin du tour, en premier" } else { "Part à la fin du tour" };
            let save = cx.listener(|this, _: &ClickEvent, window, cx| this.save_queued(window, cx));
            return QueuedMessage::new(("queued", at), caption, "")
                .editor(text_area(&editing.input, "Message en attente"))
                .hint("Entrée enregistre")
                .actions([
                    Button::new(("queued-remove", at), "Retirer")
                        .small()
                        .quiet()
                        .on_click(act(QueuedAction::Remove))
                        .into_any_element(),
                    Button::new(("queued-now", at), "Envoyer maintenant")
                        .small()
                        .on_click(act(QueuedAction::SendNow))
                        .into_any_element(),
                    Button::new(("queued-save", at), "Enregistrer").small().primary().on_click(save).into_any_element(),
                ])
                .into_any_element();
        }
        let text = turn.text.clone();
        let id = turn.id.clone();
        let edit = cx.listener(move |this, _: &ClickEvent, window, cx| this.edit_queued(id.clone(), &text, window, cx));
        QueuedMessage::new(("queued", at), if at == 0 { "Ensuite :" } else { "Puis :" }, turn.text.clone())
            .actions([
                Button::icon(("queued-edit", at), Icon::Edit, "Modifier").small().quiet().on_click(edit),
                Button::icon(
                    ("queued-now", at),
                    Icon::ArrowUp,
                    "Envoyer maintenant, Claude le lit à sa prochaine étape",
                )
                .small()
                .quiet()
                .on_click(act(QueuedAction::SendNow)),
                Button::icon(("queued-remove", at), Icon::Close, "Retirer de l’attente")
                    .small()
                    .quiet()
                    .on_click(act(QueuedAction::Remove)),
            ])
            .into_any_element()
    }

    fn edit_queued(&mut self, turn: TurnId, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(ROWS.0, ROWS.1).submit_on_enter(true));
        input.update(cx, |input, cx| {
            input.set_value(text.to_string(), window, cx);
            input.set_selections(vec![(text.len()..text.len(), false)], cx);
            input.focus(window, cx);
        });
        let typed = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.save_queued(window, cx);
            }
        });
        self.editing = Some(Editing { turn, input, _input: typed });
        cx.notify();
    }

    /// An empty text keeps the editor open. « Retirer » takes the message away.
    fn save_queued(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.as_ref() else { return };
        let text = editing.input.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        let turn = editing.turn.clone();
        self.editing = None;
        cx.command(Command::Queued { turn, action: QueuedAction::Edit { text } });
        self.composer.focus_handle(cx).focus(window, cx);
        cx.notify();
    }
}

/// Claude Code does not have it yet.
pub(super) fn waits(turn: &Turn) -> bool {
    turn.state == TurnState::Queued && !turn.sent
}
