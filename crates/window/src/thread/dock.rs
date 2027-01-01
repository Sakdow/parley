//! What is under the conversation: what waits for the user, what Claude does, and the message to write.

use super::{ThreadView, composer};
use crate::client::Ask as _;
use protocol::{Command, DecisionKind, Thread};
use ui::{pixel::spot, prelude::*};

impl ThreadView {
    pub(super) fn dock(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let leaving = self.leaving_question(window, cx);
        let is_answered = leaving.is_some();
        let is_next = is_answered && self.decision(cx).is_some();
        // The next question comes when the one before is gone.
        let decision = self.decision(cx).filter(|_| leaving.is_none()).cloned();
        if self.asked != decision.as_ref().map(|d| d.id.clone()) {
            self.asked = decision.as_ref().map(|d| d.id.clone());
            self.picked.clear();
            self.own_answer = false;
        }
        let is_asked = |(of, _): &mut (protocol::DecisionId, Vec<u32>)| self.asked.as_ref() == Some(of);
        if let Some((_, picked)) = self.returned.take_if(is_asked) {
            self.picked = picked;
        }
        let waiting = match decision.as_ref().map(|d| &d.kind) {
            Some(DecisionKind::Permission { tool, .. }) if tool == protocol::PLAN_DONE => composer::Waiting::Plan,
            Some(DecisionKind::Permission { .. }) => composer::Waiting::Permission,
            Some(DecisionKind::Question { choices, .. }) if !choices.is_empty() => match self.own_answer {
                true => composer::Waiting::OwnAnswer,
                false => composer::Waiting::Choice,
            },
            Some(DecisionKind::Question { .. } | DecisionKind::Withdraw { .. } | DecisionKind::Rewrite { .. }) => {
                composer::Waiting::Words
            }
            None if is_next => composer::Waiting::Next,
            _ => composer::Waiting::Nothing,
        };
        let is_talk = self.thread(cx).is_some_and(Thread::is_talk);
        let hint = self.part.as_ref().map(|part| part.hint.clone());
        let hint = hint.or_else(|| Some(self.review.as_ref()?.hint.into()));
        let hint = hint.or_else(|| is_talk.then(|| "Write to Claude".into()));
        self.composer.update(cx, |composer, cx| composer.set_waiting(waiting, hint, window, cx));
        let waits = decision.is_some() || is_next;
        // The card of the plan in the thread has its own buttons.
        let banner =
            decision.filter(|_| waiting != composer::Waiting::Plan).map(|decision| self.banner(&decision, window, cx));
        let team_ask = if waits { None } else { self.team_question(cx) };
        let plan = if waits { None } else { self.plan_card(cx) };
        let queue = self.queue(cx);
        let resume = self.resume(cx);
        let archived = self.thread(cx).is_some_and(|thread| thread.archived && self.part.is_none()).then(|| {
            let restore = Command::Unarchive { thread: self.id.clone() };
            let restore = move |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(restore.clone());
            Banner::new("archived", "Archived. A message brings it back.")
                .bare()
                .child(Button::new("restore", "Restore").small().on_click(restore))
        });
        let lead = if waits { None } else { self.part.as_ref().and_then(|part| (part.lead)(cx)) };
        let is_free = !waits && team_ask.is_none() && lead.is_none();
        let launched = if is_free { self.waits(cx) } else { None };
        let now = if is_free { self.summary_line(cx).or_else(|| self.pause_line(cx)) } else { None };
        self.composer.update(cx, |composer, cx| composer.set_paused_above(now.is_some() || is_answered, cx));
        let lines: Vec<AnyElement> = [team_ask, lead, launched, now].into_iter().flatten().collect();
        // A question that goes closes down to the height of the lines after it, so the page moves one time.
        let lines = match leaving {
            Some((decision, picked)) => {
                let question = self.answered_question(&decision, picked, window, cx);
                vec![self.closes(question, lines, is_next, window, cx)]
            }
            None => lines,
        };
        let focused = self.composer.focus_handle(cx).contains_focused(window, cx);
        let card = message_card(focused, cx)
            .children(archived)
            .children(resume)
            .children(banner)
            .children(lines)
            .children(self.address(cx))
            .child(self.composer.clone());
        let margin = if self.is_beside() { 14. } else { 24. };
        let mut parts = vec![spot(crate::toasts::TALK).into_any_element(), self.health.clone().into_any_element()];
        parts.extend(plan.into_iter().chain(queue).map(IntoElement::into_any_element));
        parts.extend([card.into_any_element(), self.knows(cx).into_any_element()]);
        write_dock(margin, parts)
    }
}
