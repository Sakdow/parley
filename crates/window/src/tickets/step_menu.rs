//! The steps of a ticket on one line of the page Work, and the list that their count opens.

use super::steps::{name, short};
use crate::{
    client::Ask as _,
    crew,
    go::{self, Target},
    limits, words,
};
use protocol::{StepModel, StepState, Ticket, TicketId, Work, WorkStep};
use ui::prelude::*;

/// A dot for each step of the work. Without a work, the dots are the steps that Start gives.
pub fn line(ticket: &Ticket, work: Option<&Work>, cx: &App) -> StepLine {
    let line = StepLine::new(format!("steps-{}", ticket.id));
    match work {
        Some(work) => of_work(line, ticket, work, cx),
        None => planned(line, ticket, cx),
    }
}

fn planned(line: StepLine, ticket: &Ticket, cx: &App) -> StepLine {
    let replica = cx.replica();
    let crew = &replica.settings.crew;
    if replica.is_over(ticket) {
        return line;
    }
    let steps = crew.planned(&crew.first_list());
    if steps.is_empty() {
        return line;
    }
    let count = words::count(steps.len(), "step");
    let line = steps
        .iter()
        .fold(line, |line, step| line.step(crew::sign(step.model.sign), name(&step.model.name), StepLook::Later));
    line.count(count, |menu| {
        let menu = steps.iter().enumerate().fold(menu.title("Steps after Start"), |menu, (at, step)| {
            item(menu, &ticket.id, at, &step.model).detail(crew::doer(&step.model, None, cx).name)
        });
        last(menu, &ticket.id)
    })
}

fn of_work(line: StepLine, ticket: &Ticket, work: &Work, cx: &App) -> StepLine {
    let looks: Vec<_> = work.steps.iter().map(|step| look(work, step, cx)).collect();
    let line = work
        .steps
        .iter()
        .zip(&looks)
        .fold(line, |line, (step, look)| line.step(crew::sign(step.model.sign), name(&step.model.name), *look));
    let all = work.steps.len();
    let now = work.now().filter(|_| !work.is_done());
    let at = now.and_then(|now| work.steps.iter().position(|step| step.key == now.key));
    let ended = work.steps.iter().filter(|step| step.state == StepState::Done).count();
    line.count(format!("{}/{all}", at.map_or(ended, |at| at + 1)), |menu| {
        let menu = menu.title(words::count(all, "step"));
        let menu = work.steps.iter().zip(looks).enumerate().fold(menu, |menu, (at, (step, look))| {
            let menu = item(menu, &ticket.id, at, &step.model).end(end(work, step, look, cx));
            match detail(work, step, cx) {
                Some(detail) => menu.detail(detail),
                None => menu,
            }
        });
        last(menu, &ticket.id)
    })
}

fn look(work: &Work, step: &WorkStep, cx: &App) -> StepLook {
    let is_now = !work.is_done() && work.now().is_some_and(|now| now.key == step.key);
    let asks = || cx.replica().next_decision(&work.thread).is_some();
    match step.state {
        StepState::Done => StepLook::Done,
        StepState::Stopped if is_now && limits::back_of(Some(&work.thread), cx).is_some() => StepLook::Held,
        StepState::Stopped if is_now => StepLook::Failed,
        StepState::Asks if is_now => StepLook::Waits,
        StepState::Running if is_now && asks() => StepLook::Waits,
        StepState::Running if is_now => StepLook::Works,
        _ if is_now => StepLook::Held,
        StepState::Stale => StepLook::Old,
        _ => StepLook::Later,
    }
}

fn item(menu: Menu, ticket: &TicketId, at: usize, model: &StepModel) -> Menu {
    menu.item(name(&model.name), go::go(Target::Step(ticket.clone(), at))).icon(crew::sign(model.sign))
}

fn last(menu: Menu, ticket: &TicketId) -> Menu {
    menu.item("Open the ticket", go::go(Target::Ticket(ticket.clone()))).icon(Icon::Ticket).apart()
}

/// What the step gave, or who does it.
fn detail(work: &Work, step: &WorkStep, cx: &App) -> Option<String> {
    match (step.state, step.shown()) {
        (StepState::Stale, _) => Some("A step before it ran again".into()),
        (StepState::Done | StepState::Asks, Some(result)) => {
            Some(short(step.model.gives, result, cx)).filter(|short| !short.is_empty())
        }
        (StepState::Done, None) => None,
        _ => Some(crew::doer(&step.model, Some(&work.workspace), cx).name),
    }
}

fn end(work: &Work, step: &WorkStep, look: StepLook, cx: &App) -> Div {
    let c = cx.colors();
    let back = limits::back_of(Some(&work.thread), cx).filter(|_| step.state == StepState::Stopped);
    let (state, color) = match look {
        StepLook::Works => ("Now", c.claude),
        StepLook::Waits => ("Your turn", c.signal_text),
        StepLook::Failed => ("Stopped", c.removed),
        StepLook::Held if work.paused => ("Paused", c.text_soft),
        StepLook::Held => (back.as_deref().unwrap_or("Next"), c.text_soft),
        StepLook::Done => ("Done", c.text_faint),
        StepLook::Old => ("To redo", c.text_faint),
        StepLook::Later => ("Later", c.text_faint),
    };
    let until = step.ended_at.filter(|_| look != StepLook::Works).unwrap_or(cx.now());
    let is_run = !matches!(look, StepLook::Later | StepLook::Held | StepLook::Old);
    let time = step.started_at.filter(|_| is_run).map(|since| words::brief(words::between(since, until)));
    step_end(state.to_string(), color, time.unwrap_or_default(), cx)
}
