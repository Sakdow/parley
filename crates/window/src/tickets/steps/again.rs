//! A step that starts again after the time that the user has to take it back. The app holds the wait and not the page,
//! so the step also starts when the user opens another page.

use super::{StepsView, say};
use crate::{client::Ask as _, go, words};
use protocol::{Command, Work, WorkId};
use std::{collections::HashMap, time::Duration};
use ui::prelude::*;

struct Wait {
    step: String,
    /// The work as it is after the start.
    work: Work,
    /// The engine has the command.
    started: bool,
    _start: Task<()>,
}

/// The works where a step starts again soon.
#[derive(Default)]
pub(super) struct Soon(HashMap<WorkId, Wait>);

impl Global for Soon {}

/// The work as the page shows it from the click of the user on.
pub(super) fn soon<'a>(work: &WorkId, cx: &'a App) -> Option<&'a Work> {
    Some(&cx.try_global::<Soon>()?.0.get(work)?.work)
}

/// The work changed while a step waits to start again.
pub(super) fn follow(work: &WorkId, cx: &mut App) {
    let Some(known) = cx.replica().works.get(work).cloned().filter(|_| soon(work, cx).is_some()) else { return };
    if let Some(wait) = cx.global_mut::<Soon>().0.get_mut(work) {
        wait.work = known.redone(&wait.step);
    }
}

/// The step does not start again. False if it started already.
pub(super) fn take_back(work: &WorkId, cx: &mut App) -> bool {
    let waits = cx.try_global::<Soon>().and_then(|soon| soon.0.get(work)).is_some_and(|wait| !wait.started);
    waits && cx.global_mut::<Soon>().0.remove(work).is_some()
}

fn start_after(hold: Duration, work: Work, step: String, cx: &mut App) {
    let id = work.id.clone();
    let redone = work.redone(&step);
    let key = step.clone();
    let start = cx.spawn(async move |cx| {
        cx.background_executor().timer(hold).await;
        let started = cx.update(|cx| {
            if let Some(wait) = cx.global_mut::<Soon>().0.get_mut(&id) {
                wait.started = true;
            }
            cx.command_result(Command::RedoStep { work: id.clone(), step, note: String::new() })
        });
        // A refusal shows as a notification.
        drop(started.await);
        cx.update(|cx| {
            // The task ends with the wait that holds it, so nothing comes after this line.
            cx.global_mut::<Soon>().0.remove(&id);
        });
    });
    let wait = Wait { step: key, work: redone, started: false, _start: start };
    cx.default_global::<Soon>().0.insert(work.id, wait);
}

impl StepsView {
    /// Claude goes back to the step after the time that the user has to take it back.
    pub(super) fn redo_soon(&mut self, step: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(work) = self.shown(cx).cloned() else { return };
        let name = work.step(step).map(|step| say::name(&step.model.name)).unwrap_or_default();
        let text = match work.done_after(step) {
            0 => format!("Claude does {name} again"),
            after => format!("Claude goes back to {name}, then does {} again", words::count(after, "step")),
        };
        let hold = Duration::from_secs(cx.replica().settings.review.hold_secs.into());
        start_after(hold, work, step.into(), cx);
        // The button leaves with its click, and the message at the bottom needs a part that has the keyboard.
        self.thread.focus_handle(cx).focus(window, cx);
        if hold.is_zero() {
            return go::tell(text, None, window, cx);
        }
        let work = self.work.clone();
        let undo = go::Then::run(move |_, cx| {
            take_back(&work, cx);
        });
        go::tell_for(hold, text, Some(("Undo", undo)), window, cx);
    }
}
