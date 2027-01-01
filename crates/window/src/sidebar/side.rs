//! What the sidebar says about a conversation, a review and a ticket.

use crate::{client::Ask as _, limits, reviews::act as review, shell::Page, tickets::act as ticket, words};
use protocol::{
    DecisionKind, PLAN_DONE, RowOf, Thread, ThreadStatus,
    replica::{Replica, ThreadGroup},
};
use ui::prelude::*;

pub struct Said {
    pub title: String,
    pub mark: SideMark,
    /// What the row waits for, or what Claude does. A row without news has only its age.
    pub detail: Option<String>,
    /// How long ago the row changed, or for how long Claude works.
    pub age: Option<String>,
}

/// The name of the row for the tests and the scripts.
pub fn id_of(of: &RowOf) -> String {
    match of {
        RowOf::Ticket(ticket) => format!("side-ticket-{ticket}"),
        RowOf::Review(pull) => format!("side-pull-{pull}"),
        RowOf::Thread(thread) => format!("thread-{thread}"),
    }
}

pub fn page_of(of: &RowOf) -> Page {
    match of {
        RowOf::Ticket(ticket) => Page::Ticket(ticket.clone()),
        RowOf::Review(pull) => Page::Review(pull.clone()),
        RowOf::Thread(thread) => Page::Thread(thread.clone()),
    }
}

pub fn say(of: &RowOf, cx: &App) -> Option<Said> {
    let replica = cx.replica();
    Some(match of {
        RowOf::Thread(thread) => thread_row(replica.threads.get(thread)?, cx),
        RowOf::Review(pull) => {
            let pull = replica.pulls.get(pull)?;
            let said = review::says(pull, cx);
            let mark = match (said.asks, said.works) {
                (true, _) => SideMark::Asks,
                (_, true) if limits::back_of_pull(pull, cx).is_some() => SideMark::Paused,
                (_, true) => SideMark::Works,
                _ => SideMark::Kind(Icon::Pull),
            };
            Said { title: pull.title.clone(), mark, detail: Some(said.text), age: None }
        }
        RowOf::Ticket(ticket) => {
            let ticket = replica.tickets.get(ticket)?;
            let said = ticket::said(ticket, cx);
            let (mark, detail) = match (said.waits, said.works) {
                (true, _) => (SideMark::Asks, said.line),
                (_, true) if limits::back_of_ticket(&ticket.id, cx).is_some() => (SideMark::Paused, said.line),
                (_, true) => (SideMark::Works, said.line),
                _ => (SideMark::Kind(Icon::Ticket), format!("{}, {}", ticket.key, ticket.status.name)),
            };
            Said { title: ticket.title.clone(), mark, detail: Some(detail), age: None }
        }
    })
}

fn thread_row(thread: &Thread, cx: &App) -> Said {
    let replica = cx.replica();
    let back = limits::back(thread, cx);
    let is_failed = matches!(thread.status, ThreadStatus::Failed { .. });
    let mark = match replica.group_of(thread) {
        ThreadGroup::Working if back.is_some() => SideMark::Paused,
        _ if is_failed && !thread.status.is_signed_out() && !thread.status.is_limited() => SideMark::Failed,
        ThreadGroup::Yours => SideMark::Asks,
        ThreadGroup::Working => SideMark::Works,
        ThreadGroup::Recent => SideMark::None,
    };
    // The message that waits in a thread, so the user finds it again.
    let draft = thread.draft.as_ref().map(|draft| {
        let first = draft.text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
        format!("Draft: {first}")
    });
    let detail = match mark {
        SideMark::None => None,
        SideMark::Works => Some(words::sentence(&words::working(thread))),
        SideMark::Paused => back,
        _ => Some(waits_for(thread, replica)),
    };
    let detail = draft.or(detail);
    let age = match (mark, thread.busy_since) {
        (SideMark::Works, since) => since.map(|since| words::lasted(since, cx.now())),
        _ if detail.is_some() => None,
        _ => Some(words::age(cx.now(), thread.updated_at)),
    };
    Said { title: words::thread_title(thread), mark, detail, age }
}

/// What the user must do in a thread, in one or two words.
pub fn waits_for(thread: &Thread, replica: &Replica) -> String {
    if let Some(pull) = replica.failing_delivery(thread).filter(|_| thread.status == ThreadStatus::Idle) {
        return format!("PR #{}, CI failing", pull.number);
    }
    match replica.next_decision(&thread.id).map(|decision| &decision.kind) {
        Some(DecisionKind::Question { .. }) => "Question".into(),
        Some(DecisionKind::Permission { tool, .. }) if tool == PLAN_DONE => "Plan to approve".into(),
        Some(DecisionKind::Permission { .. }) => "Permission".into(),
        Some(DecisionKind::Rule(_)) => "Proposed rule".into(),
        Some(DecisionKind::Conflict { .. }) => "Conflict".into(),
        _ if !thread.asks.is_empty() => "Question".into(),
        _ => words::sentence(&words::activity(thread)),
    }
}
