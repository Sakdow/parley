//! The line over the message box while Claude works: since when, and the button that pauses Claude. The button stays at
//! its place on a pause, so a second click takes the first one back.

use super::ThreadView;
use crate::{agents::lead_face, client::Ask as _, words};
use protocol::{Command, Origin, ThreadStatus, Timestamp, TurnId, TurnState};
use ui::{pixel::placed, prelude::*};

/// What the user asked with the button, until the engine did it.
pub(super) struct Wish {
    paused: bool,
    at: Timestamp,
    /// The turn that got the last command, and whether this command pauses it.
    told: Option<(TurnId, bool)>,
}

/// The turn that the button acts on.
struct Pausable {
    turn: TurnId,
    paused: bool,
    /// The turn comes from a message of the user.
    is_asked: bool,
    started: Timestamp,
    ended: Option<Timestamp>,
}

impl ThreadView {
    /// The turn that runs, or the one that the user stopped. A review and a work have their own controls.
    fn pausable(&self, cx: &App) -> Option<Pausable> {
        let thread = self.thread(cx)?;
        let has_own = thread.work.is_some() || thread.reviewed().is_some() || self.is_beside();
        if has_own || thread.archived || !matches!(thread.status, ThreadStatus::Idle | ThreadStatus::Working) {
            return None;
        }
        let turns = || cx.replica().open.get(&self.id).into_iter().flat_map(|open| open.turns.values());
        // Between two turns, the message that left already is the work.
        let left = || turns().find(|turn| turn.state == TurnState::Queued && turn.sent);
        let running = turns().find(|turn| turn.state == TurnState::Running).or_else(left);
        let stopped = || {
            let last = turns().next_back();
            last.filter(|turn| turn.is_paused() && thread.launched == 0)
        };
        running.or_else(stopped).map(|turn| Pausable {
            turn: turn.id.clone(),
            paused: running.is_none(),
            is_asked: turn.origin == Origin::You,
            started: turn.started_at,
            ended: turn.ended_at,
        })
    }

    /// The user paused Claude, also when the engine did not do it yet.
    pub(super) fn is_held(&self) -> bool {
        self.wish.as_ref().is_some_and(|wish| wish.paused)
    }

    pub(super) fn pause_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let now = self.pausable(cx)?;
        let paused = self.wish.as_ref().map_or(now.paused, |wish| wish.paused);
        let text = match (paused, now.is_asked) {
            (true, _) => "Paused",
            (false, true) => "Works on your message",
            (false, false) => "Claude works",
        };
        // On a pause, the time is the one that Claude worked.
        let end = paused.then(|| now.ended.or(self.wish.as_ref().map(|wish| wish.at)).unwrap_or(now.started));
        let clock = Clock::new("now-clock", move |cx| words::brief(end.unwrap_or_else(|| cx.now()).since(now.started)));
        let toggle = cx.listener(move |this, event: &ClickEvent, window, cx| {
            // The button comes where the options of a question were. The second press of a double click is not for it.
            if event.click_count() > 1 {
                return;
            }
            // After a click, the user can write at once. The keyboard stays on the button, for a second press.
            if !matches!(event, ClickEvent::Keyboard(_)) {
                this.composer.focus_handle(cx).focus(window, cx);
            }
            this.ask_pause(!paused, cx);
        });
        let line = Banner::new("now", text)
            .name(text)
            .soft(paused)
            .mark(placed(lead_face(&self.id), Waves::new().size(size::ICON).held(paused)))
            .child(clock.held(paused))
            .child(PauseButton::new("pause", paused).on_click(toggle));
        Some(line.into_any_element())
    }

    fn ask_pause(&mut self, paused: bool, cx: &mut Context<Self>) {
        let told = self.wish.take().and_then(|wish| wish.told);
        self.wish = Some(Wish { paused, at: cx.now(), told });
        self.settle_pause(cx);
        cx.notify();
    }

    /// Tells the engine what the user wants, one command at a time: a click during the stop of a turn waits for its end.
    pub(super) fn settle_pause(&mut self, cx: &mut Context<Self>) {
        let now = self.pausable(cx);
        let Some(wish) = &mut self.wish else { return };
        let Some(now) = now else {
            self.wish = None;
            return;
        };
        if wish.told.as_ref().is_some_and(|(turn, paused)| *turn == now.turn && *paused != now.paused) {
            return;
        }
        // The turn after a stop comes from a message, and a message takes Claude out of the pause.
        let is_new = wish.told.as_ref().is_some_and(|(turn, paused)| *turn != now.turn && *paused);
        if wish.paused == now.paused || is_new {
            self.wish = None;
            return;
        }
        wish.told = Some((now.turn, wish.paused));
        let thread = self.id.clone();
        let command = if wish.paused { Command::Stop { thread } } else { Command::Resume { thread } };
        let done = cx.command_result(command);
        cx.spawn(async move |this, cx| {
            if done.await.is_err() {
                let _ = this.update(cx, |this, cx| {
                    this.wish = None;
                    cx.notify();
                });
            }
        })
        .detach();
    }
}
