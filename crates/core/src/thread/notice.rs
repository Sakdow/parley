use crate::*;

impl Draft<'_> {
    /// The user hears of the end of the work that they asked for, once the files of the turn are counted. A turn
    /// that the user stopped, or that another message follows, says nothing.
    pub fn tell_end(&mut self, id: &TurnId) -> Result<(), Refusal> {
        let turn = self.turn(id)?;
        let thread = self.thread(&turn.thread)?;
        let over = matches!(turn.state, TurnState::Done | TurnState::Failed { .. });
        if over
            && turn.origin == Origin::You
            && thread.kind == ThreadKind::Work
            && self.open_turns(&thread.id).is_empty()
        {
            self.run(Effect::NotifyEnd { turn: turn.id });
        }
        Ok(())
    }
}
