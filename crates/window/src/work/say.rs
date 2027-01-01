//! What a row says: what the user decides, or what happens, and the button that goes on.

use crate::{
    client::Ask as _,
    go::{self, FocusMessage, Go, Open, Overlay, Target},
    limits,
    reviews::{act as review, say::repo_name},
    tickets, words,
};
use protocol::{
    Activity, BoardRow, Command, Decision, DecisionKind, LIMIT_REACHED, PostId, Pull, ReviewStage, RowOf, SIGNED_OUT,
    Stand, Thread, ThreadStatus, WorkspaceId,
    replica::{Replica, ThreadGroup},
};
use ui::prelude::*;

pub struct Said {
    pub mark: WorkMark,
    pub title: String,
    /// The kind of the work and where it is.
    pub place: String,
    /// What the user must decide, or what happens.
    pub line: String,
    /// The steps of a ticket, or the size of a change.
    pub third: Option<AnyElement>,
    pub button: Option<Button>,
}

/// The name of the row for the tests and the scripts.
pub fn id_of(of: &RowOf) -> String {
    match of {
        RowOf::Ticket(ticket) => format!("work-ticket-{ticket}"),
        RowOf::Review(pull) => format!("work-pull-{pull}"),
        RowOf::Thread(thread) => format!("work-thread-{thread}"),
    }
}

pub fn say(row: &BoardRow, workspace: Option<&WorkspaceId>, cx: &App) -> Option<Said> {
    let replica = cx.replica();
    Some(match &row.of {
        RowOf::Thread(thread) => thread_row(replica.threads.get(thread)?, row.stand, cx),
        RowOf::Review(pull) => {
            let pull = replica.pulls.get(pull)?;
            let (line, button) = match stopped_pass(pull, row.stand, replica) {
                Some((line, label)) => (line, Some(open_talk(pull, label))),
                None => (review::reason(pull, cx), review::button(pull, cx)),
            };
            Said {
                mark: WorkMark::review(pull.author.clone()),
                title: pull.title.clone(),
                place: format!("PR #{}, {}", pull.number, repo_name(&pull.slug)),
                line,
                third: Some(size_of(pull, cx)),
                button,
            }
        }
        RowOf::Ticket(id) => {
            let shown = replica.tickets.get(id)?;
            let row = tickets::row::row(shown, workspace, cx);
            Said {
                mark: tickets::act::mark(shown),
                title: shown.title.clone(),
                place: row.place,
                line: row.line,
                third: Some(row.steps.into_any_element()),
                button: row.button,
            }
        }
    })
}

/// What a pass that cannot go on without the user asks, and the word of its button.
fn stopped_pass(pull: &Pull, stand: Stand, replica: &Replica) -> Option<(String, &'static str)> {
    let is_stopped = stand == Stand::Yours && pull.review.stage == ReviewStage::Running;
    let thread = replica.threads.get(pull.review.thread.as_ref().filter(|_| is_stopped)?)?;
    let label = replica.next_decision(&thread.id).map_or("Open", label_of);
    Some((waits_for(thread, replica).0, label))
}

/// The conversation of a review has the question.
fn open_talk(pull: &Pull, label: &'static str) -> Button {
    let id = pull.id.clone();
    Button::new(SharedString::from(format!("act-{id}")), label).on_click(move |_, window, cx| {
        window.dispatch_action(Box::new(Go(Target::Review(id.clone()))), cx);
        window.dispatch_action(Box::new(FocusMessage), cx);
    })
}

fn label_of(decision: &Decision) -> &'static str {
    if matches!(decision.kind, DecisionKind::Question { .. }) { "Answer" } else { "Open" }
}

fn size_of(pull: &Pull, cx: &App) -> AnyElement {
    change_size(words::count(pull.files as usize, "file"), pull.added, pull.removed, cx).into_any_element()
}

fn thread_row(thread: &Thread, stand: Stand, cx: &App) -> Said {
    let replica = cx.replica();
    let repo = thread.repos().find_map(|repo| replica.repos.get(repo)).map(|repo| repo.name.clone());
    let delivered = thread.delivered.as_ref().and_then(|pull| replica.pulls.get(pull));
    let open = |label: &'static str| {
        Button::new(SharedString::from(format!("act-{}", thread.id)), label)
            .on_click(go::go(Target::Thread(thread.id.clone())))
    };
    let asks = delivered.filter(|_| stand == Stand::Yours && replica.group_of(thread) != ThreadGroup::Yours);
    let (line, button) = match stand {
        Stand::Yours => match asks {
            Some(pull) => (review::reason(pull, cx), None),
            None => waits_for(thread, replica),
        },
        Stand::Later => ("Approved, the merge is for later".into(), None),
        Stand::Working => {
            let doing = || words::sentence(&words::doing(&thread.activity));
            (limits::back(thread, cx).unwrap_or_else(doing), None)
        }
        Stand::Others => match delivered {
            Some(pull) => (format!("PR #{} waits for its merge", pull.number), None),
            None => (String::new(), None),
        },
        _ => (last_word(thread, delivered), None),
    };
    Said {
        mark: WorkMark::thread(),
        title: words::thread_title(thread),
        place: words::join(["Thread".to_string(), repo.unwrap_or_default()]),
        line,
        third: delivered.map(|pull| size_of(pull, cx)),
        button: asks.and_then(|pull| review::button(pull, cx)).or(button.map(|act| match act {
            Act::Open(label) => open(label),
            Act::Answer(question) => {
                let thread = thread.id.clone();
                open("Answer").on_click(move |_, window, cx| {
                    window.dispatch_action(Box::new(Go(Target::Thread(thread.clone()))), cx);
                    window.dispatch_action(Box::new(Go(Target::Answer(question.clone()))), cx);
                })
            }
            Act::Ship => {
                let thread = thread.id.clone();
                open("Ship").on_click(move |_, window, cx| {
                    window.dispatch_action(Box::new(Go(Target::Thread(thread.clone()))), cx);
                    window.dispatch_action(Box::new(Open(Overlay::Deliver)), cx);
                })
            }
            Act::Resume => {
                let resume = Command::Resume { thread: thread.id.clone() };
                open("Resume").on_click(move |_, _, cx| cx.command(resume.clone()))
            }
        })),
    }
}

/// What the button of a thread does.
enum Act {
    Open(&'static str),
    /// Opens the agent that asks, on the box of its answer.
    Answer(PostId),
    Ship,
    Resume,
}

/// What the thread asks of the user.
fn waits_for(thread: &Thread, replica: &Replica) -> (String, Option<Act>) {
    if let Some(decision) = replica.next_decision(&thread.id) {
        return (words::question_of(decision), Some(Act::Open(label_of(decision))));
    }
    if let Some(question) = thread.asks.first() {
        return (words::first_line(&question.text), Some(Act::Answer(question.id.clone())));
    }
    if let Some(pull) = replica.failing_delivery(thread) {
        return (format!("CI failing on PR #{}", pull.number), Some(Act::Open("Open")));
    }
    match (&thread.status, &thread.activity) {
        (ThreadStatus::Interrupted { .. }, _) => ("Go on after the interruption?".into(), Some(Act::Resume)),
        (status, _) if status.is_signed_out() => (SIGNED_OUT.into(), Some(Act::Open("Open"))),
        (status, _) if status.is_limited() => (LIMIT_REACHED.into(), Some(Act::Open("Open"))),
        (ThreadStatus::Failed { reason }, _) => (format!("Failed: {reason}"), Some(Act::Open("Open"))),
        (_, Activity::ReadyToShip { files }) => {
            (format!("Ship {}?", words::count(*files as usize, "file")), Some(Act::Ship))
        }
        _ => (words::sentence(&words::activity(thread)), Some(Act::Open("Open"))),
    }
}

/// How a thread that waits for nobody ended.
fn last_word(thread: &Thread, delivered: Option<&Pull>) -> String {
    match (delivered, &thread.draft, &thread.activity) {
        (Some(pull), ..) => format!("PR #{}, {}", pull.number, words::pull_life(pull).to_lowercase()),
        (None, Some(draft), _) => format!("Draft: {}", words::first_line(&draft.text)),
        (None, None, Activity::Shipped) => "Shipped".into(),
        _ => String::new(),
    }
}
