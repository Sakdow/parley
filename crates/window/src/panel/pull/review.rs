//! The check before the send: the verdict, the general message, and each comment that goes to the forge or stays here.

use super::{PullPanel, card::kind_label, is_ready};
use crate::{
    client::Ask as _,
    thread::{message_tone, verdict_proposal},
    words,
};
use protocol::{Command, MessageState, Pull, ReviewMessage, Verdict};
use ui::prelude::*;

const VERDICTS: [Verdict; 3] = [Verdict::Comment, Verdict::Approve, Verdict::RequestChanges];

pub(super) fn verdict_label(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Comment => "Comment",
        Verdict::Approve => "Approve",
        Verdict::RequestChanges => "Request changes",
    }
}

/// A message of this round: one that can go, one that the user left out, or one whose line left the pull request.
fn is_of_round(message: &ReviewMessage) -> bool {
    is_ready(message) || matches!(message.state, MessageState::Discarded | MessageState::Lost)
}

impl PullPanel {
    pub(super) fn review_body(&self, pull: &Pull, cx: &mut Context<Self>) -> AnyElement {
        page_column()
            .id("review-check")
            .h_full()
            .overflow_y_scroll()
            .col()
            .gap(px(32.))
            .pt(px(18.))
            .pb(px(28.))
            .child(self.verdict_part(pull, cx))
            .child(self.general_card(cx).w_full())
            .child(self.comments_part(cx))
            .into_any_element()
    }

    fn verdict_part(&self, pull: &Pull, cx: &mut Context<Self>) -> Div {
        let help = match &pull.review.conclusion {
            Some(end) if end.reason.is_empty() => verdict_proposal(end.verdict).to_string(),
            Some(end) => format!("{}. {}", verdict_proposal(end.verdict), end.reason),
            None => "What Gitea shows on top of the review".to_string(),
        };
        form_part("Verdict", help, cx).child(self.verdicts(pull))
    }

    fn verdicts(&self, pull: &Pull) -> Segmented {
        let current = VERDICTS.iter().position(|verdict| *verdict == pull.review.verdict).unwrap_or(0);
        let id = self.pull.clone();
        let choice = VERDICTS.iter().fold(Segmented::new("verdict", current), |choice, verdict| {
            let choice = choice.option(verdict_label(*verdict));
            if pull.mine && *verdict != Verdict::Comment { choice.off("Your own PR") } else { choice }
        });
        choice.on_pick(move |index, _, cx| {
            let verdict = VERDICTS.get(index).copied();
            cx.command(Command::EditReview { pull: id.clone(), general: None, verdict });
        })
    }

    fn comments_part(&self, cx: &mut Context<Self>) -> Div {
        let messages: Vec<ReviewMessage> = self.messages(cx).into_iter().filter(|m| is_of_round(m)).cloned().collect();
        let goes = messages.iter().filter(|message| is_ready(message)).count();
        let help = match messages.len() {
            0 => "No comment in this round. The verdict and the general message can leave alone.".to_string(),
            all => format!("{goes} of {all} go to Gitea. The others stay here."),
        };
        let part = form_part("Comments", help, cx);
        if messages.is_empty() {
            return part;
        }
        part.child(card_rows(messages.iter().map(check_row), cx).w_full())
    }
}

/// A comment of the round. A click leaves it out of the review, or puts it back.
fn check_row(message: &ReviewMessage) -> CheckRow {
    let goes = is_ready(message);
    let row = CheckRow::new(SharedString::from(format!("check-{}", message.id)), message.title.clone(), goes)
        .mark(Dot::new(message_tone(message.kind)))
        .name(kind_label(message.kind));
    if message.state == MessageState::Lost {
        return row.end("Line gone from the PR");
    }
    let id = message.id.clone();
    row.end(format!("{}:{}", words::file_name(&message.anchor.path), message.anchor.line)).on_toggle(
        move |on, _, cx| {
            let message = id.clone();
            cx.command(if on { Command::Recover { message } } else { Command::Discard { message } });
        },
    )
}
