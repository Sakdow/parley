use crate::*;

impl Draft<'_> {
    /// Claude gets the message now, so its place is after all that left and before the messages that wait. A message
    /// that moves goes to the end of the thread, because no other turn ever had this place.
    pub(super) fn leaves(&mut self, turn: Turn) -> Turn {
        let waits = |other: &Turn| other.id != turn.id && other.state == TurnState::Queued && !other.sent;
        let waiting: Vec<Turn> = self.open_turns(&turn.thread).into_iter().filter(waits).collect();
        let end = self.next_index(&turn.thread);
        if waiting.iter().map(|other| other.index).eq(turn.index + 1..end.max(turn.index + 1)) {
            return turn;
        }
        for (index, other) in (end + 1..).zip(waiting) {
            self.put(Change::Turn(Turn { index, ..other }));
        }
        Turn { index: end, ..turn }
    }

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
                    let turn = self.leaves(turn);
                    self.put(Change::Turn(Turn { sent: true, ..turn }));
                } else {
                    self.begin(thread, turn)?;
                }
            }
        }
        Ok(())
    }
}
