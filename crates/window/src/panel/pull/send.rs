//! The bar at the bottom: where the review is, the next step, and the one button that sends it.

use super::{PullPanel, View, tabs::can_leave};
use crate::{client::Ask as _, keys, words};
use protocol::{Command, Pull, ReviewPhase, ReviewStand, SendState};
use std::time::Duration;
use ui::prelude::*;

gpui_kit::actions!(pull, [SendReview]);

/// The name that the panel gives to `key_context`.
pub const CONTEXT: &str = "Pull";

/// What the main button of the bar does.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    /// The user still chooses some comments.
    Read,
    Check,
    Send,
}

impl PullPanel {
    /// Puts the open boxes of the files in the review. True when one of them has a text.
    pub(super) fn add_written(&self, cx: &mut Context<Self>) -> bool {
        let written = self.writing.iter().map(|(_, writing)| writing).filter(|writing| !writing.read(cx).is_empty(cx));
        let written: Vec<_> = written.cloned().collect();
        for writing in &written {
            writing.update(cx, |writing, cx| writing.add(cx));
        }
        !written.is_empty()
    }

    /// Sends what the user wrote and did not leave yet, then holds the whole review. It waits for the comments of the
    /// open boxes, and stays here if the engine refuses one.
    pub(super) fn send_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sends = self.add_written(cx);
        if self.sends {
            return;
        }
        for card in self.cards.values() {
            card.update(cx, |card, cx| card.save(cx));
        }
        let pull = self.pull.clone();
        if let Some(general) = self.general.update(cx, |general, cx| general.take(cx)) {
            cx.command(Command::EditReview { pull: pull.clone(), general: Some(general), verdict: None });
        }
        cx.command(Command::SendReview { pull });
        self.open(View::Send, window, cx);
    }

    /// The key does what the main button of the bar does.
    pub(super) fn send_key(&mut self, _: &SendReview, window: &mut Window, cx: &mut Context<Self>) {
        self.check_or_send(window, cx);
    }

    pub fn check_or_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stand) = self.stand(cx).filter(ReviewStand::is_open) else { return };
        let next = if self.view == View::Send { self.next(&stand, cx) } else { Some(Next::Check) };
        if let Some(next) = next {
            self.go_next(next, window, cx);
        }
    }

    fn go_next(&mut self, next: Next, window: &mut Window, cx: &mut Context<Self>) {
        match next {
            Next::Read => self.read_comments(window, cx),
            Next::Check => self.visit(View::Send, window, cx),
            Next::Send => self.send_review(window, cx),
        }
    }

    /// The step after the one on the screen. A comment that the user did not read comes before the send.
    fn next(&self, stand: &ReviewStand, cx: &App) -> Option<Next> {
        let reads = stand.round.unread > 0 && stand.again().is_none();
        let ready = stand.phase == ReviewPhase::Choosing;
        match self.view {
            View::Pull => None,
            // The form of the next pass has its own button.
            View::Read if self.again => None,
            View::Read if ready && reads => Some(Next::Read),
            View::Read => ready.then_some(Next::Check),
            View::Comments if self.messages(cx).is_empty() => None,
            View::Comments | View::Files | View::Map => ready.then_some(Next::Check),
            View::Send => {
                let general = self.general.read(cx).value(cx);
                let verdict = self.shown(cx)?.review.verdict;
                can_leave(stand, &general, verdict).then_some(if reads { Next::Read } else { Next::Send })
            }
        }
    }

    /// The bar covers the last lines of the page. It comes only with something to do.
    pub(super) fn bar(&self, pull: &Pull, cx: &mut Context<Self>) -> Option<RoundBar> {
        let stand = self.stand(cx).filter(|_| self.view != View::Pull)?;
        match stand.phase {
            ReviewPhase::Leaving => {
                let held = matches!(pull.review.send, SendState::Held { .. });
                let hold = Duration::from_secs(cx.replica().settings.review.hold_secs.into());
                let bar = RoundBar::new("Leaves for Gitea").leaves(held.then_some(hold));
                let undo = Command::CancelSend { pull: pull.id.clone() };
                let undo = Button::new("cancel-send", "Undo")
                    .tip("The review stays here")
                    .on_click(move |_, _, cx| cx.command(undo.clone()));
                Some(bar.children(held.then_some(undo)))
            }
            ReviewPhase::Reading if matches!(self.view, View::Files | View::Map) => {
                let stop = pull.review.thread.clone().map(|thread| {
                    Button::new("stop-review", "Stop Claude")
                        .on_click(move |_, _, cx| cx.command(Command::Stop { thread: thread.clone() }))
                });
                Some(RoundBar::new("Claude reads it").children(stop))
            }
            ReviewPhase::Reading | ReviewPhase::Sent => None,
            ReviewPhase::New | ReviewPhase::Choosing => {
                let actions = match self.next(&stand, cx) {
                    Some(next) => self.actions_of(next, &stand, cx),
                    None if self.view == View::Send => vec![self.back_button(cx)],
                    None => return None,
                };
                Some(RoundBar::new(self.says(&stand)).tight(self.narrow).children(actions))
            }
        }
    }

    fn says(&self, stand: &ReviewStand) -> String {
        let round = &stand.round;
        match (stand.again(), stand.held()) {
            (Some(again), _) => format!("{}, round {again}", words::count(round.ready(), "new comment")),
            _ if round.unread > 0 && self.view.in_review() => "Nothing goes to Gitea before you send".into(),
            (None, held) if round.unread > 0 => format!("{} of {held} read", stand.chosen()),
            (None, 0) if stand.is_read => "Claude found nothing to say".into(),
            (None, 0) => "No comment yet".into(),
            _ => format!("{} to send", words::count(round.goes, "comment")),
        }
    }

    fn actions_of(&self, next: Next, stand: &ReviewStand, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let round = &stand.round;
        let key = keys::of::<SendReview>(cx);
        let go = cx.listener(move |this, _: &ClickEvent, window, cx| this.go_next(next, window, cx));
        let main = match next {
            Next::Read => {
                let count = if self.view == View::Send { round.unread } else { stand.held() };
                let read = Button::new("read-comments", format!("Read {}", words::count(count, "comment"))).primary();
                // Before the check, the key goes to it.
                if self.view == View::Send { read.key(key) } else { read }
            }
            // The comments come first while the user did not read them all.
            Next::Check if round.unread > 0 => Button::new("check-review", "Check and send").key(key),
            Next::Check => Button::new("check-review", "Check and send").primary().key(key),
            Next::Send if round.goes > 0 => {
                Button::new("send-review", format!("Send {}", words::count(round.goes, "comment"))).primary().key(key)
            }
            Next::Send => Button::new("send-review", "Send review").primary().key(key),
        };
        let main = main.on_click(go).into_any_element();
        let back = (self.view == View::Send).then(|| match next {
            Next::Read => {
                let name = if round.unread == 1 { "Send without it" } else { "Send without them" };
                let send = cx.listener(|this, _: &ClickEvent, window, cx| this.send_review(window, cx));
                Button::new("send-rest", name).quiet().on_click(send).into_any_element()
            }
            _ => self.back_button(cx),
        });
        back.into_iter().chain([main]).collect()
    }

    fn back_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = if self.messages(cx).is_empty() { View::Read } else { View::Comments };
        self.go_button("review-back", "Back", view, cx).quiet().into_any_element()
    }

    /// A button that opens a tab.
    pub(super) fn go_button(&self, id: &'static str, name: &'static str, view: View, cx: &mut Context<Self>) -> Button {
        let open = cx.listener(move |this, _: &ClickEvent, window, cx| this.visit(view, window, cx));
        Button::new(id, name).on_click(open)
    }

    pub(super) fn check_button(&self, cx: &mut Context<Self>) -> Button {
        self.go_button("check-review", "Check and send", View::Send, cx).primary()
    }
}
