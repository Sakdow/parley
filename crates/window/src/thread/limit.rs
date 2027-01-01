//! A turn that a limit of the plan stopped, or that the app starts again alone after a failure. It says when Claude goes
//! on, and how to go on before or never.

use super::ThreadView;
use crate::{client::Ask as _, limits, words};
use protocol::{replica::OpenThread, *};
use ui::prelude::*;

impl ThreadView {
    /// The app starts this thread again alone after this turn, which is the last one.
    pub(super) fn goes_on_after(&self, at: u32, cx: &App) -> bool {
        let replica = cx.replica();
        let last = replica.open.get(&self.id).and_then(OpenThread::last_turn);
        last.is_some_and(|turn| turn.index == at) && replica.threads.get(&self.id).and_then(Thread::goes_on).is_some()
    }

    pub(super) fn limited(&self, at: u32, cx: &App) -> AnyElement {
        let replica = cx.replica();
        let last = replica.open.get(&self.id).and_then(OpenThread::last_turn).filter(|turn| turn.index == at);
        let stands = |thread: &&Thread, turn: &Turn| {
            !thread.archived && (matches!(thread.status, ThreadStatus::Failed { .. }) || thread.is_paused(turn))
        };
        let thread = replica.threads.get(&self.id).filter(|thread| last.is_some_and(|turn| stands(thread, turn)));
        let goes_on = thread.and_then(Thread::goes_on);
        let holds = match limits::state(cx) {
            LimitState::Waits(reached) if thread.is_some() => Some(reached),
            _ => None,
        };
        let failure = last.and_then(|turn| match &turn.state {
            TurnState::Failed { reason } if !turn.state.is_limited() => Some(reason.trim_end_matches('.')),
            _ => None,
        });
        let text = match (goes_on, holds.and_then(|reached| reached.ends_at)) {
            (Some(time), _) => {
                let goes_on = format!("{}.", limits::goes_on(time, cx));
                failure.map_or(goes_on.clone(), |failure| format!("{failure}. {goes_on}"))
            }
            (None, Some(time)) => {
                format!("{LIMIT_REACHED}. It starts again {}.", words::comes(cx.now(), time, cx.zone()))
            }
            (None, None) => format!("{LIMIT_REACHED}."),
        };
        let press = |id: &'static str, label: &'static str, command: Command| {
            let button = Button::new((id, at as usize), label).small();
            button.on_click(move |_, _, cx| cx.command(command.clone()))
        };
        let stop = goes_on.map(|_| press("stop-waiting", "Stop waiting", Command::Stop { thread: self.id.clone() }));
        // Before the end of the limit, a turn only hits it again.
        let can_go_on = thread.is_some() && (goes_on.is_none() || holds.is_none());
        let go_on = can_go_on.then(|| press("go-on", "Continue", Command::Resume { thread: self.id.clone() }));
        let acts = [stop.map(Button::quiet), go_on].into_iter().flatten().map(IntoElement::into_any_element).collect();
        limit_note(("ended", at as usize), text, goes_on.is_some(), acts, cx).into_any_element()
    }
}
