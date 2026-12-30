//! A ticket on the page Work: what it waits for, the button that goes on, and its steps.

use super::{act, draw::starts, steps, view::has_start};
use crate::{
    client::Ask as _,
    crew,
    go::{self, Go, Target},
    reviews::act as review,
    words,
};
use protocol::{Command, DecisionKind, Stand, StepState, Ticket, TicketId, TicketStage, Work, WorkspaceId};
use ui::prelude::*;

pub struct Row {
    /// Its key, then the repositories of its work.
    pub place: String,
    pub line: String,
    pub button: Option<Button>,
    pub steps: StepLine,
}

pub fn row(ticket: &Ticket, workspace: Option<&WorkspaceId>, cx: &App) -> Row {
    let work = cx.replica().work_on(&ticket.id);
    let waits = work.and_then(|work| waiting(work, cx));
    let (line, button) = match waits {
        Some((line, label)) => (line, Some(open(ticket, label))),
        None => (act::said(ticket, cx).line, next(ticket, work, workspace, cx)),
    };
    Row { place: place(ticket, work, cx), line, button, steps: pills(ticket, work, cx) }
}

fn place(ticket: &Ticket, work: Option<&Work>, cx: &App) -> String {
    let replica = cx.replica();
    let thread = work.and_then(|work| replica.threads.get(&work.thread));
    let repos = thread.into_iter().flat_map(|thread| thread.repos()).filter_map(|repo| replica.repos.get(repo));
    words::join([ticket.key.clone()].into_iter().chain(repos.map(|repo| repo.name.clone())))
}

/// What the work asks of the user, and the word of the button that opens it.
fn waiting(work: &Work, cx: &App) -> Option<(String, &'static str)> {
    if let Some(decision) = cx.replica().next_decision(&work.thread) {
        let label = if matches!(decision.kind, DecisionKind::Question { .. }) { "Answer" } else { "Open" };
        return Some((words::question_of(decision), label));
    }
    let now = work.now().filter(|_| !work.is_done())?;
    match now.state {
        StepState::Asks => {
            let has_pull = now.shown().is_some_and(|result| !result.pulls.is_empty());
            Some((steps::question(work, now, cx), if has_pull { "Choose" } else { "Read" }))
        }
        StepState::Stopped => Some((format!("{} did not end", steps::name(&now.model.name)), "Open")),
        _ => None,
    }
}

fn open(ticket: &Ticket, label: &'static str) -> Button {
    Button::new(name_of(ticket), label).on_click(go::go(Target::Ticket(ticket.id.clone())))
}

fn name_of(ticket: &Ticket) -> SharedString {
    format!("act-{}", ticket.id).into()
}

/// The button of a ticket that asks nothing. Claude at work needs none.
fn next(ticket: &Ticket, work: Option<&Work>, workspace: Option<&WorkspaceId>, cx: &App) -> Option<Button> {
    let Some(work) = work else {
        let (id, workspace) = (ticket.id.clone(), workspace.cloned());
        let start = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            start(&id, workspace.as_ref(), window, cx);
        };
        return starts(&ticket.id, cx).then(|| Button::new(name_of(ticket), "Start").on_click(start));
    };
    let id = work.id.clone();
    let resume = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        cx.command(Command::PauseWork { work: id.clone(), on: false });
    };
    if work.paused && !work.is_done() && work.running().is_none() {
        return Some(Button::new(name_of(ticket), "Resume").on_click(resume));
    }
    let asks = act::asking(work, cx).filter(|_| work.is_done());
    match asks {
        Some(pull) => review::button(pull, cx).or_else(|| Some(open(ticket, "Open"))),
        // The page of the ticket has the way back to a work that ended too soon.
        None => (cx.replica().stand_of_ticket(ticket) == Some(Stand::ToStart)).then(|| open(ticket, "Open")),
    }
}

/// Starts the work with the usual steps. The ticket opens first when its repository is not sure, so the user names it,
/// or when the user prepared the start on its page.
pub fn start(id: &TicketId, workspace: Option<&WorkspaceId>, window: &mut Window, cx: &mut App) {
    if has_start(id, cx) {
        return window.dispatch_action(Box::new(Go(Target::Ticket(id.clone()))), cx);
    }
    let replica = cx.replica();
    let repos = match (replica.tickets.get(id), workspace) {
        (Some(ticket), Some(workspace)) => replica.repos_of_ticket(ticket, workspace),
        _ => Vec::new(),
    };
    let crew = &replica.settings.crew;
    let steps = crew.planned(&crew.first_list());
    if let Some(workspace) = workspace.cloned().filter(|_| !repos.is_empty() && !steps.is_empty()) {
        let start = act::Start { ticket: id.clone(), workspace, repos, note: String::new(), steps };
        act::start(start, cx).detach();
    }
    window.dispatch_action(Box::new(Go(Target::Ticket(id.clone()))), cx);
}

/// The ticket, then each step. A ticket without a work shows the steps that Start would give it.
fn pills(ticket: &Ticket, work: Option<&Work>, cx: &App) -> StepLine {
    let line = StepLine::new(format!("steps-{}", ticket.id));
    let Some(work) = work else {
        let crew = &cx.replica().settings.crew;
        let steps = match ticket.status.stage {
            TicketStage::Done => Vec::new(),
            _ => crew.planned(&crew.first_list()),
        };
        return steps.iter().fold(line, |line, step| {
            line.step(crew::sign(step.model.sign), steps::name(&step.model.name), StepLook::Later)
        });
    };
    let asks = cx.replica().next_decision(&work.thread).is_some();
    work.steps.iter().fold(line.step(Icon::Ticket, "Ticket", StepLook::Done), |line, step| {
        let look = match step.state {
            StepState::Running if asks => StepLook::Waits,
            StepState::Running => StepLook::Works,
            StepState::Asks | StepState::Stopped if !work.is_done() => StepLook::Waits,
            StepState::Done => StepLook::Done,
            StepState::Stale => StepLook::Old,
            StepState::Waiting | StepState::Asks | StepState::Stopped => StepLook::Later,
        };
        line.step(crew::sign(step.model.sign), steps::name(&step.model.name), look)
    })
}
