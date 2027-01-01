//! What goes from the message box to the conversation: a message that leaves, and the answer to a question.

use super::ThreadView;
use crate::client::Ask as _;
use protocol::{Decision, DecisionId, DecisionKind, TurnId};
use std::time::{Duration, Instant};
use ui::{
    pixel::{Cover, answer_dot, cover, spot_of},
    prelude::*,
};

/// How long a message flies.
const FLIES: f32 = 0.3;
/// After this time without its place in the conversation, the message is there without a flight.
const WAITS: Duration = Duration::from_millis(500);
/// How long a question needs to close. The option that the user took reaches the conversation in the same time.
const CLOSES: f32 = 0.36;
/// How long the options that the user did not take need to go.
const DISSOLVES: f32 = 0.22;
/// The line of the answer is hidden until the option is near, then it comes.
const HIDDEN: f32 = 0.3;
const COMES: f32 = 0.24;

pub(super) struct Flight {
    turn: TurnId,
    text: SharedString,
    from: Bounds<Pixels>,
    asked: Instant,
    since: Option<Instant>,
}

/// A question that has its answer, on its way out.
pub(super) struct Answered {
    pub(super) decision: Decision,
    /// The option that the user took. `None` for an answer in words.
    pub(super) picked: Option<u32>,
    since: Instant,
    /// Where the question and the option were.
    place: Option<Bounds<Pixels>>,
    row: Option<Bounds<Pixels>>,
}

impl Answered {
    /// How far the question is on its way out, from 0 to 1.
    fn closed(&self, cx: &App) -> f32 {
        cx.background_executor().now().duration_since(self.since).as_secs_f32() / CLOSES
    }
}

impl ThreadView {
    /// The name of the text of the message box, and the one of the place of a message.
    pub(super) fn write_spot(&self) -> SharedString {
        format!("write-{}", self.id).into()
    }

    pub(super) fn page_spot(&self) -> SharedString {
        format!("thread-{}", self.id).into()
    }

    pub(super) fn you_spot(turn: &TurnId) -> SharedString {
        format!("you-{turn}").into()
    }

    pub(super) fn asked_spot(decision: &DecisionId) -> SharedString {
        format!("asked-{decision}").into()
    }

    pub(super) fn question_spot(decision: &DecisionId) -> SharedString {
        format!("question-{decision}").into()
    }

    pub(super) fn choice_spot(decision: &DecisionId, index: u32) -> SharedString {
        format!("choice-{decision}-{index}").into()
    }

    pub(super) fn fly(&mut self, turn: TurnId, text: &str, window: &Window, cx: &App) {
        self.flight = None;
        if motion::is_still(cx) || text.is_empty() {
            return;
        }
        let Some(from) = spot_of(self.write_spot(), window, cx) else { return };
        let asked = cx.background_executor().now();
        self.flight = Some(Flight { turn, text: text.to_string().into(), from, asked, since: None });
    }

    /// The message is not at its place yet, so its place stays empty.
    pub(super) fn is_flying(&self, turn: &TurnId) -> bool {
        self.flight.as_ref().is_some_and(|flight| flight.turn == *turn)
    }

    /// The message between the box and its place. A message that waits for the end of the turn goes above the box, so it
    /// does not fly.
    pub(super) fn flying(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let flight = self.flight.as_mut()?;
        let now = cx.background_executor().now();
        let open = cx.replica().open.get(&self.id);
        let turn = open.and_then(|open| open.turns.values().rev().find(|turn| turn.id == flight.turn));
        let is_held = turn.is_none_or(super::queue::waits);
        let to = spot_of(Self::you_spot(&flight.turn), window, cx);
        let page = spot_of(format!("thread-{}", self.id), window, cx);
        let is_late = to.is_none() && now.duration_since(flight.asked) > WAITS;
        let part = match to {
            Some(_) => now.duration_since(*flight.since.get_or_insert(now)).as_secs_f32() / FLIES,
            None => 0.,
        };
        let Some(page) = page.filter(|_| part < 1. && !is_held && !is_late) else {
            self.flight = None;
            return None;
        };
        window.request_animation_frame();
        let to = to.unwrap_or(flight.from);
        Some(message_flight(flight.text.clone(), flight.from, to, page.origin, part, cx))
    }

    /// The question has its answer. What the user did not take goes away, and its dot goes to the conversation.
    pub(super) fn leave_question(
        &mut self,
        decision: Decision,
        picked: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if motion::is_still(cx) {
            return;
        }
        if let Some(dot) = spot_of("question-dot", window, cx) {
            answer_dot(dot, Self::asked_spot(&decision.id), window, cx);
        }
        let since = cx.background_executor().now();
        let place = spot_of(Self::question_spot(&decision.id), window, cx);
        let row = picked.and_then(|index| spot_of(Self::choice_spot(&decision.id, index), window, cx));
        self.answered = Some(Answered { decision, picked, since, place, row });
        cx.notify();
    }

    /// The question that goes away now, for the message box.
    pub(super) fn leaving_question(&self, window: &Window, cx: &App) -> Option<(Decision, Option<u32>)> {
        let answered = self.answered.as_ref().filter(|answered| answered.closed(cx) < 1.)?;
        window.request_animation_frame();
        Some((answered.decision.clone(), answered.picked))
    }

    /// Points over the text of the question, or over an option that the user did not take.
    pub(super) fn dissolve(
        part: impl Into<ElementId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        cover(part, Cover::Hides, DISSOLVES, cx.colors().raised, window, cx)
    }

    /// The question closes from its top, down to the height of the lines that come after it. Nothing in it takes a
    /// click. With `next`, another question waits for the place.
    pub(super) fn closes(
        &self,
        question: AnyElement,
        after: Vec<AnyElement>,
        next: bool,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let Some((answered, place)) = self.answered.as_ref().and_then(|answered| Some((answered, answered.place?)))
        else {
            return question;
        };
        let full = place.size.height;
        let after_spot = SharedString::from(format!("after-{}", answered.decision.id));
        let end = match after.is_empty() {
            _ if next => full,
            true => px(0.),
            false => spot_of(after_spot.clone(), window, cx).map_or(full, |after| after.size.height),
        };
        let part = answered.closed(cx);
        let comes = ((part * CLOSES - DISSOLVES) / (CLOSES - DISSOLVES)).clamp(0., 1.);
        Closing { full, end, part, comes }.draw(question, after, after_spot)
    }

    /// The option that the user took, between the question and its line in the conversation.
    pub(super) fn flying_choice(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let answered = self.answered.as_ref()?;
        let (index, from) = (answered.picked?, answered.row?);
        let part = answered.closed(cx);
        let DecisionKind::Question { choices, many, .. } = &answered.decision.kind else { return None };
        let choice = choices.get(index as usize).filter(|_| part < 1.)?;
        let page = spot_of(self.page_spot(), window, cx)?;
        let to = spot_of(Self::asked_spot(&answered.decision.id), window, cx);
        let row = Self::choice_row("choice-goes", index, choice, *many, true, false);
        Some(choice_flight(row, from, to, page, part, cx))
    }

    /// The option is between the two, so its place in the question is empty.
    pub(super) fn is_choice_flying(&self) -> bool {
        self.answered.as_ref().is_some_and(|answered| answered.row.is_some())
    }

    /// The answer comes in the conversation when its option arrives.
    pub(super) fn answer_comes(
        &self,
        decision: &DecisionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let answered = self.answered.as_ref().filter(|answered| answered.decision.id == *decision)?;
        let age = cx.background_executor().now().duration_since(answered.since).as_secs_f32();
        if age < HIDDEN {
            return Some(page_lid(cx).into_any_element());
        }
        if age > (HIDDEN + COMES) * 2. {
            return None;
        }
        cover("answer-comes", Cover::Shows, COMES, cx.colors().pane, window, cx)
    }
}
