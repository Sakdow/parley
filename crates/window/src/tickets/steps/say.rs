//! The words of a step: its tab, the help of the message box, and what the work waits for.

use crate::{client::Ask as _, crew, limits, words};
use protocol::{Gives, Plan, StepResult, StepState, Work, WorkStep};
use ui::prelude::*;

/// A step that the user adds has no name at first.
pub fn name(name: &str) -> String {
    if name.trim().is_empty() { "New step".into() } else { name.trim().into() }
}

/// The step that the page shows without a choice of the user: where the work is, else the last one that ran.
pub fn followed(work: &Work) -> Option<&WorkStep> {
    let last = || work.steps.iter().rfind(|step| step.runs > 0).or(work.steps.last());
    work.now().filter(|_| !work.is_done()).or_else(last)
}

/// `size` is the files, the added and the removed lines of the change.
pub fn tab(work: &Work, step: &WorkStep, size: (usize, u32, u32), cx: &App) -> SubjectTab {
    let is_held = is_held(work, step, cx);
    let goes_on = limits::back_of(Some(&work.thread), cx).is_some();
    let stands = matches!(step.state, StepState::Asks | StepState::Stopped) && !goes_on;
    let waits = is_held || stands && !work.is_done();
    let tab = SubjectTab::new(crew::sign(step.model.sign), name(&step.model.name))
        .works(step.state == StepState::Running && !is_held)
        .tint(waits.then_some(cx.colors().signal))
        .started(!matches!(step.state, StepState::Waiting | StepState::Stale))
        .now(!work.is_done() && work.now().is_some_and(|now| now.key == step.key));
    let tab = match step.state {
        StepState::Waiting => return tab,
        StepState::Stale => return tab.short("To redo"),
        StepState::Running if is_held => return tab.short("Asks you"),
        StepState::Running if step.runs > 1 => return tab.short(run_of(step)),
        StepState::Running if step.result.is_none() => return tab.short("Now"),
        _ => tab,
    };
    match (step.model.gives, step.shown()) {
        (Gives::Code, Some(_)) if size.0 > 0 => tab.short(words::count(size.0, "file")).lines(size.1, size.2),
        (_, Some(result)) => tab.short(short(step.model.gives, result, cx)),
        (_, None) => tab,
    }
}

/// The step runs, and Claude waits for an answer of the user in it.
pub fn is_held(work: &Work, step: &WorkStep, cx: &App) -> bool {
    step.state == StepState::Running && !work.is_done() && cx.replica().holds_for_answer(&work.thread)
}

/// `Run 2 of 3`. The user can ask for more runs than the limit of the step.
fn run_of(step: &WorkStep) -> String {
    match step.runs_at_most() {
        most if step.runs <= most => format!("Run {} of {most}", step.runs),
        _ => format!("Run {}", step.runs),
    }
}

/// What a result holds, in one to three words.
pub fn short(gives: Gives, result: &StepResult, cx: &App) -> String {
    match gives {
        Gives::Plan => {
            Plan::read(&result.text).map_or_else(|| "One page".into(), |plan| words::count(plan.lines.len(), "step"))
        }
        Gives::Tests => {
            let passed = result.tests.iter().filter(|test| test.passes).count();
            format!("{passed} of {}", result.tests.len())
        }
        Gives::Problems => {
            let (all, open) = (result.problems.len(), result.problems.iter().filter(|one| !one.fixed).count());
            match (all, open) {
                (0, _) => "Nothing found".into(),
                (_, 0) => format!("{all} corrected"),
                _ => format!("{open} of {all} open"),
            }
        }
        Gives::Pulls => {
            let numbers = result.pulls.iter().filter_map(|pull| cx.replica().pulls.get(pull));
            numbers.map(|pull| format!("#{}", pull.number)).collect::<Vec<_>>().join(" ")
        }
        Gives::Page if !result.text.is_empty() => "One page".into(),
        _ => "Done".into(),
    }
}

pub fn hint(work: &Work, step: Option<&WorkStep>, on_ticket: bool, cx: &App) -> SharedString {
    let is_now = |step: &WorkStep| work.now().is_some_and(|now| now.key == step.key);
    match step {
        _ if on_ticket => "Ask about the ticket, or say what to change".into(),
        _ if work.is_done() => "Ask about this work".into(),
        Some(step) if step.runs == 0 && !is_now(step) => {
            format!("Tell {} something for this step", crew::doer(&step.model, Some(&work.workspace), cx).name).into()
        }
        Some(step) if !is_now(step) => {
            let name = name(&step.model.name);
            let is_name =
                protocol::StepModel::is_of_the_app(&step.model.id) && name.chars().skip(1).all(char::is_lowercase);
            let name = if is_name { format!("the {}", name.to_lowercase()) } else { name };
            format!("Ask about {name}, or say what to change").into()
        }
        _ => "Write to Claude, / for a skill, @ for a file".into(),
    }
}
