//! What a question says about its place, its answer and the cost of another one.

use crate::{agents::Place, client::Ask as _, words};
use protocol::{Answer, ChangeCost, Decision, ThreadId, Timestamp};
use ui::prelude::*;

/// Where Claude asked the question.
pub fn place_of(decision: &Decision, cx: &App) -> Option<Place> {
    Some(Place::of(cx.replica().threads.get(decision.thread.as_ref()?)?, cx))
}

/// The titles that the search reads.
pub fn title_of(decision: &Decision, cx: &App) -> String {
    let thread = decision.thread.as_ref().and_then(|thread| cx.replica().threads.get(thread));
    let place = place_of(decision, cx).map(|place| place.title);
    let agent = cx.replica().asked_by_agent(decision).map(|post| post.author.clone());
    words::join(thread.map(|thread| thread.title.clone()).into_iter().chain(place).chain(agent))
}

/// The answer in one line, and whether the user gave one.
pub fn answer_of(decision: &Decision) -> (String, bool) {
    let words = decision.shown_answer().map(|answer| shown(decision, answer)).unwrap_or_default();
    if words.is_empty() { ("No answer".into(), false) } else { (words, true) }
}

/// The labels without the mark of Claude, then the words of the user.
fn shown(decision: &Decision, answer: &Answer) -> String {
    let (Some((_, choices, _)), Answer::Choose { picked, text }) = (decision.question(), answer) else {
        return String::new();
    };
    let labels = picked.iter().filter_map(|at| choices.get(*at as usize)).map(|choice| choice.shown().0.to_string());
    words::join(labels.chain(text.iter().map(|text| text.trim().to_string())).filter(|words| !words.is_empty()))
}

/// The answers that the user changed, the last one first.
pub fn history(decision: &Decision, cx: &App) -> Vec<String> {
    let old = decision.next.as_ref().and(decision.answer.as_ref()).map(|answer| (answer, decision.answered_at));
    let before = decision.before.iter().rev().map(|past| (&past.answer, Some(past.at)));
    let line = |(answer, at): (&Answer, Option<Timestamp>)| {
        let words = Some(shown(decision, answer)).filter(|words| !words.is_empty());
        let at = at.map(|at| format!(" ({})", moment(at, cx))).unwrap_or_default();
        format!("Before: {}{at}", words.unwrap_or_else(|| "no answer".into()))
    };
    old.into_iter().chain(before).map(line).collect()
}

/// The hour, with the day when it is not today.
pub fn moment(at: Timestamp, cx: &App) -> String {
    let (now, zone) = (cx.now(), cx.zone());
    let hour = words::time(at, zone);
    if words::same_day(now, at, zone) { hour } else { format!("{}, {hour}", words::date(at, zone)) }
}

fn steps(name: &str, again: usize) -> String {
    match again {
        0 => format!("Claude goes back to {name}"),
        again => format!("Claude goes back to {name}, then does {} again", words::count(again, "step")),
    }
}

/// What the user reads before a change.
pub fn cost(decision: &Decision, cx: &App) -> String {
    match cx.replica().change_cost(decision) {
        ChangeCost::Step { name, again } => format!("If you change the answer, {}.", steps(&name, again)),
        ChangeCost::Message => "If you change the answer, Claude gets it as a message.".into(),
    }
}

/// What the user reads after it.
pub fn changed(decision: &Decision, answer: &Answer, cx: &App) -> String {
    match cx.replica().change_cost(decision) {
        ChangeCost::Step { name, again } => steps(&name, again),
        ChangeCost::Message => format!("Answer changed to “{}”", shown(decision, answer)),
    }
}

/// `1 waits` or `3 answered`. `None` when Claude asked nothing.
pub fn asked(thread: &ThreadId, cx: &App) -> Option<String> {
    let questions = cx.replica().decisions.values().filter(|one| one.thread.as_ref() == Some(thread));
    let (open, answered): (Vec<_>, Vec<_>) =
        questions.filter(|one| one.question().is_some()).partition(|one| one.is_open());
    let agents = cx.replica().threads.get(thread).map_or(0, |thread| thread.asks.len());
    match (open.len() + agents, answered.len()) {
        (0, 0) => None,
        (0, answered) => Some(format!("{answered} answered")),
        (1, _) => Some("1 waits".into()),
        (open, _) => Some(format!("{open} wait")),
    }
}
