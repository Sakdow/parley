//! The merge or the close of a pull request. It leaves after a delay, and a refusal of the forge stays on the pull
//! request.

use crate::*;
use std::time::Duration;

impl Draft<'_> {
    pub(super) fn set_end(&mut self, mut pull: Pull, end: Option<PullEnd>) {
        pull.review.end = end;
        self.put(Change::Pull(Box::new(pull)));
    }

    /// A merge or a close leaves after a delay, so the user can cancel. The forge knows the other reasons to refuse it.
    pub fn hold_end(&mut self, pull: &PullId, how: EndHow) -> Result<(), Refusal> {
        let mut pull = self.pull(pull)?;
        let leaves = |end: &PullEnd| matches!(end.state, SendState::Held { .. } | SendState::Sending);
        if pull.review.end.as_ref().is_some_and(leaves) {
            return Err(wrong_state("the merge or the close is leaving already"));
        }
        match (how, pull.merge_stop()) {
            (_, Some(MergeStop::Ended)) => return Err(wrong_state("the pull request is merged or closed already")),
            (EndHow::Merge, Some(MergeStop::Draft)) => {
                return Err(wrong_state("it is a draft: mark it as ready on the forge, then merge"));
            }
            (EndHow::Merge, Some(MergeStop::Conflict)) => {
                let detail =
                    format!("it has a conflict with {}: correct it on the branch, then merge", pull.base.branch);
                return Err(wrong_state(&detail));
            }
            _ => {}
        }
        let at = self.now + Duration::from_secs(self.state.settings.review.hold_secs.into());
        self.run(Effect::HoldEnd { pull: pull.id.clone(), at });
        pull.review.merge_later.clear();
        self.set_end(pull, Some(PullEnd { how, state: SendState::Held { at } }));
        Ok(())
    }

    /// The question of the merge closes for the commit of now. A merge that the forge refused goes with it.
    pub fn put_off_merge(&mut self, pull: &PullId) -> Result<(), Refusal> {
        let mut pull = self.pull(pull)?;
        let leaves = |end: &PullEnd| matches!(end.state, SendState::Held { .. } | SendState::Sending);
        if !pull.is_mergeable() || pull.review.end.as_ref().is_some_and(leaves) {
            return Err(wrong_state("no merge waits for you on this pull request"));
        }
        pull.review.merge_later.clone_from(&pull.head.sha);
        self.set_end(pull, None);
        Ok(())
    }

    pub fn cancel_end(&mut self, pull: &PullId) -> Result<(), Refusal> {
        let pull = self.pull(pull)?;
        match pull.review.end.as_ref().map(|end| &end.state) {
            Some(SendState::Held { .. } | SendState::Failed { .. }) => self.set_end(pull, None),
            _ => return Err(Refusal::new(RefusalCode::Expired, "the forge has it already")),
        }
        Ok(())
    }

    pub fn end_elapsed(&mut self, pull: &PullId) -> Result<(), Refusal> {
        let pull = self.pull(pull)?;
        let Some(PullEnd { how, state: SendState::Held { at } }) = pull.review.end else { return Ok(()) };
        if at > self.now {
            return Ok(());
        }
        self.run(Effect::EndPull { pull: pull.id.clone(), how });
        self.set_end(pull, Some(PullEnd { how, state: SendState::Sending }));
        Ok(())
    }

    pub fn pull_ended(&mut self, pull: &PullId, how: EndHow) -> Result<(), Refusal> {
        let mut pull = self.pull(pull)?;
        if pull.state == PullState::Open {
            pull.state = if how == EndHow::Merge { PullState::Merged } else { PullState::Closed };
            (pull.closed_at, pull.updated_at) = (Some(self.now), self.now);
        }
        self.close_notices(&pull.id);
        let id = pull.id.clone();
        self.set_end(pull, None);
        if how == EndHow::Merge { self.pull_merged(&id) } else { Ok(()) }
    }

    pub fn end_failed(&mut self, pull: &PullId, reason: String) -> Result<(), Refusal> {
        let pull = self.pull(pull)?;
        let Some(how) = pull.review.end.as_ref().map(|end| end.how) else { return Ok(()) };
        self.set_end(pull, Some(PullEnd { how, state: SendState::Failed { reason } }));
        Ok(())
    }
}
