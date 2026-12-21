//! The bar at the bottom: what the review takes, the way to check it, and the one button that sends it.

use super::{PullPanel, View, is_ready, review::verdict_label};
use crate::{client::Ask as _, keys, words};
use protocol::{Command, MessageId, MessageKind, MessageState, Pull, ReviewMessage, SendState, Timestamp, Verdict};
use std::collections::BTreeSet;
use ui::prelude::*;

gpui_kit::actions!(pull, [SendReview]);

/// The name that the panel gives to `key_context`.
pub const CONTEXT: &str = "Pull";

/// What the messages of the review are now.
struct Tally {
    ready: usize,
    left_out: usize,
    blocking: bool,
    /// The messages of the last send.
    last: Vec<MessageId>,
    /// How many sends the forge has.
    rounds: usize,
}

impl Tally {
    fn of(messages: &[&ReviewMessage], sent_at: Option<Timestamp>) -> Self {
        let sent_at_of = |message: &ReviewMessage| match message.state {
            MessageState::Sent { at, .. } => Some(at),
            _ => None,
        };
        let rounds: BTreeSet<Timestamp> = messages.iter().filter_map(|m| sent_at_of(m)).collect();
        Self {
            ready: messages.iter().filter(|m| is_ready(m)).count(),
            left_out: messages.iter().filter(|m| m.state == MessageState::Discarded).count(),
            blocking: messages.iter().any(|m| is_ready(m) && m.kind == MessageKind::Blocking),
            last: messages
                .iter()
                .filter(|m| sent_at.is_some() && sent_at_of(m) == sent_at)
                .map(|m| m.id.clone())
                .collect(),
            rounds: rounds.len().max(usize::from(sent_at.is_some())),
        }
    }
}

impl PullPanel {
    /// Sends what the user wrote and did not leave yet, then holds the whole review. The check ends there.
    pub(super) fn send_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for card in self.cards.values() {
            card.update(cx, |card, cx| card.save(cx));
        }
        let pull = self.pull.clone();
        if let Some(general) = self.general.update(cx, |general, cx| general.take(cx)) {
            cx.command(Command::EditReview { pull: pull.clone(), general: Some(general), verdict: None });
        }
        cx.command(Command::SendReview { pull });
        if self.view == View::Review {
            self.set_view(self.back, window, cx);
        }
    }

    /// Shows the review as it leaves, with the way back to where the user was.
    pub(super) fn check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view != View::Review {
            self.back = self.view;
        }
        self.set_view(View::Review, window, cx);
        // The focus can be in a card that the check hides, and the key of the send needs it in the panel.
        self.focus.focus(window, cx);
    }

    /// The key checks the review first, then sends it.
    pub(super) fn send_key(&mut self, _: &SendReview, window: &mut Window, cx: &mut Context<Self>) {
        let send = cx.replica().pulls.get(&self.pull).map(|pull| pull.review.send.clone());
        if !matches!(send, Some(SendState::Idle | SendState::Failed { .. })) {
            return;
        }
        if self.view == View::Review { self.send_review(window, cx) } else { self.check(window, cx) }
    }

    pub(super) fn send_bar(&self, pull: &Pull, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let bar =
            div().row().flex_none().gap(px(8.)).h(px(48.)).pl(px(14.)).pr(px(12.)).border_t_1().border_color(c.line);
        match &pull.review.send {
            SendState::Held { .. } => bar.children(self.held(cx)),
            SendState::Sending => {
                bar.child(Waves::new()).child(div().text_color(c.text_soft).child("Sending review to Gitea…"))
            }
            SendState::Failed { reason } => {
                let reason = format!("Gitea refused the review. {reason}");
                bar.child(icon(Icon::Warning).size(px(size::ICON_SMALL)).flex_none().text_color(c.signal_text))
                    .child(
                        div()
                            .id("send-failed")
                            .fill()
                            .truncate()
                            .text_color(c.signal_text)
                            .tooltip(tip(reason.clone()))
                            .child(reason),
                    )
                    .child(self.send_button("Retry", true, cx))
            }
            SendState::Idle if self.view == View::Review => bar.children(self.checking(pull, cx)),
            SendState::Idle => bar.children(self.idle(pull, cx)),
        }
    }

    fn held(&self, cx: &mut Context<Self>) -> [AnyElement; 2] {
        let left = self.leaves.map(|at| at.saturating_duration_since(cx.background_executor().now()));
        let secs = left.map_or(0, |left| left.as_secs_f32().ceil() as u32).max(1);
        let cancel = {
            let pull = self.pull.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(Command::CancelSend { pull: pull.clone() })
        };
        [
            say("review-held", format!("Sending review in {secs} s"), false, cx).into_any_element(),
            Button::new("cancel-send", "Undo").tip("The review stays here").on_click(cancel).into_any_element(),
        ]
    }

    /// Outside the check: what the review takes, or what the last send took.
    fn idle(&self, pull: &Pull, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tally = Tally::of(&self.messages(cx), pull.review.sent_at);
        let has_general = !self.general.read(cx).value(cx).trim().is_empty();
        if let Some(at) = pull.review.sent_at.filter(|_| tally.ready == 0 && !has_general) {
            return self.sent(pull, at, &tally, cx);
        }
        let warns = pull.review.verdict == Verdict::Approve && tally.blocking;
        let mut parts = vec![match (tally.ready, pull.review.sent_at) {
            (0, _) => "No comments in the review".to_string(),
            (ready, Some(_)) => format!("{} · round {}", words::count(ready, "new comment"), tally.rounds + 1),
            (ready, None) => format!("{} in the review", words::count(ready, "comment")),
        }];
        if tally.left_out > 0 {
            parts.push(format!("{} left out", tally.left_out));
        }
        let text = if warns { "A blocking comment goes with an approval".to_string() } else { parts.join(" · ") };
        let check = Button::new("check-review", "Check and send")
            .primary()
            .key(keys::of::<SendReview>(cx))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.check(window, cx)));
        vec![say("review-tally", text, warns, cx).into_any_element(), check.into_any_element()]
    }

    /// The last send, with the way to take it back.
    fn sent(&self, pull: &Pull, at: Timestamp, tally: &Tally, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let when = format!("Sent at {}", words::time(at, cx.zone()));
        let mut parts = vec![when, verdict_label(pull.review.verdict).to_string()];
        if !tally.last.is_empty() {
            parts.push(words::count(tally.last.len(), "comment"));
        }
        let take_back = tally.last.first().map(|message| {
            let command = Command::TakeBack { message: message.clone() };
            Button::new("take-back", "Take back")
                .quiet()
                .tip("Deletes this review on Gitea. Its comments become drafts again.")
                .on_click(move |_, _, cx| cx.command(command.clone()))
        });
        let url = pull.url.clone();
        let see = Button::new("see-forge", "View on Gitea").quiet().after(Icon::External);
        let mut all = vec![say("review-sent", parts.join(" · "), false, cx).into_any_element()];
        all.extend(take_back.map(IntoElement::into_any_element));
        all.push(see.on_click(move |_, _, cx| cx.open_url(&url)).into_any_element());
        all
    }

    /// In the check: what leaves in one review, and the send.
    fn checking(&self, pull: &Pull, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tally = Tally::of(&self.messages(cx), pull.review.sent_at);
        let has_general = !self.general.read(cx).value(cx).trim().is_empty();
        let mut goes = Vec::new();
        if tally.ready > 0 {
            goes.push(words::count(tally.ready, "comment"));
        }
        if has_general {
            goes.push("the general message".to_string());
        }
        let text = match (goes.is_empty(), pull.review.verdict) {
            (true, Verdict::Comment) => "Nothing to send yet".to_string(),
            (true, verdict) => format!("{} without a comment", verdict_label(verdict)),
            (false, _) => format!("{} in one review", words::and(goes)),
        };
        let back = cx.listener(|this, _: &ClickEvent, window, cx| {
            let back = this.back;
            this.set_view(back, window, cx);
        });
        let can_send = tally.ready > 0 || has_general || pull.review.verdict != Verdict::Comment;
        vec![
            say("review-goes", text, false, cx).into_any_element(),
            Button::new("review-back", "Back").quiet().on_click(back).into_any_element(),
            self.send_button("Send review", can_send, cx).into_any_element(),
        ]
    }

    fn send_button(&self, label: &'static str, can_send: bool, cx: &mut Context<Self>) -> Button {
        let button = Button::new("send-review", label)
            .key(keys::of::<SendReview>(cx))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.send_review(window, cx)));
        if can_send { button.primary() } else { button.disabled(true) }
    }
}

/// The words of the bar, on one line that the buttons cut. A warning is in the color of the signal.
fn say(id: &'static str, text: impl Into<SharedString>, warns: bool, cx: &App) -> impl IntoElement {
    let color = if warns { cx.colors().signal_text } else { cx.colors().text };
    div().id(id).test_support().fill().truncate().text_color(color).child(text.into())
}
