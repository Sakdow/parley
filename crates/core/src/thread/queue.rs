use crate::*;

impl Draft<'_> {
    /// Only a message that Claude Code does not have yet can change.
    pub fn change_queued(&mut self, id: &TurnId, action: QueuedAction) -> Result<(), Refusal> {
        let turn = self.turn(id)?;
        if turn.state != TurnState::Queued || turn.sent {
            return Err(wrong_state("the message already left"));
        }
        match action {
            QueuedAction::Edit { text } if text.trim().is_empty() && turn.attachments.is_empty() => {
                return Err(Refusal::new(RefusalCode::Invalid, "the message is empty"));
            }
            QueuedAction::Edit { text } => self.put(Change::Turn(Turn { text, ..turn })),
            QueuedAction::Remove => self.put(Change::TurnGone(turn.thread, turn.id)),
            QueuedAction::SendNow => {
                let thread = self.thread(&turn.thread)?;
                let open = self.open_turns(&thread.id);
                if open.iter().any(|t| t.state == TurnState::Running || t.sent) {
                    self.run(Effect::Prompt { thread: thread.id, turn: turn.id.clone() });
                    self.put(Change::Turn(Turn { sent: true, ..turn }));
                } else {
                    self.begin(thread, turn)?;
                }
            }
        }
        Ok(())
    }
}
