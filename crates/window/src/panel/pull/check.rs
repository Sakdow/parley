//! The check before the send: the verdict, the general message, and each comment that leaves or stays here.

use super::{
    PullPanel, View,
    card::send_row,
    kind::{VERDICTS, verdict_mark, verdict_name},
};
use crate::{
    client::Ask as _,
    reviews::act::{name, verdict_said},
    words,
};
use protocol::{
    CheckState, Command, MessageId, MessagePlace, MessageState, Pull, ReviewMessage, ReviewPhase, ReviewStand,
    ReviewerState, SendState, Verdict,
};
use ui::prelude::*;

/// Where a comment of this round is, in the check.
#[derive(Clone, Copy, PartialEq)]
enum Group {
    Goes,
    Unread,
    Stays,
}

const GROUPS: [(Group, &str); 3] =
    [(Group::Goes, "Go to Gitea"), (Group::Unread, "Not read yet"), (Group::Stays, "Stay here")];

fn group_of(place: MessagePlace) -> Option<Group> {
    match place {
        MessagePlace::Goes => Some(Group::Goes),
        MessagePlace::Unread => Some(Group::Unread),
        MessagePlace::Out | MessagePlace::TakenBack | MessagePlace::Gone => Some(Group::Stays),
        MessagePlace::Sent => None,
    }
}

impl PullPanel {
    pub(super) fn check_body(&self, pull: &Pull, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(stand) = self.stand(cx) else { return gpui_kit::Empty.into_any_element() };
        let mut parts: Vec<AnyElement> = self.track(pull, cx).into_iter().collect();
        let is_sent = stand.phase == ReviewPhase::Sent;
        if is_sent {
            parts.push(self.done(pull, &stand, cx));
        }
        let is_empty = stand.phase == ReviewPhase::New && stand.is_over;
        let title = match stand.phase {
            ReviewPhase::Sent => String::new(),
            ReviewPhase::Leaving => "On its way to Gitea".into(),
            _ if is_empty => "Nothing to send".into(),
            _ => match stand.again() {
                Some(round) => format!("Check round {round}"),
                None => "Check before the send".into(),
            },
        };
        let facts = if stand.is_over { Vec::new() } else { gate(pull, cx) };
        parts.push(round_gate(title, facts, cx).into_any_element());
        if let SendState::Failed { reason } = &pull.review.send {
            let retry = Button::new("retry-send", "Retry")
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.send_review(window, cx)));
            let detail = format!("{reason} Your comments are still here.");
            let card = NowCard::new("send-failed", "Your review did not leave").detail(detail).fails().child(retry);
            parts.push(round_space().into_any_element());
            parts.push(card.into_any_element());
        }
        if is_empty {
            let how = words::pull_life(pull);
            parts.push(round_why(format!("You sent nothing from here. {how}."), cx).into_any_element());
            return round_page("review-check", parts);
        }
        if !is_sent {
            parts.push(self.verdicts(pull, &stand, cx));
            parts.extend(self.why(pull, &stand, cx));
        }
        parts.push(self.message(pull, &stand, window, cx));
        parts.extend(self.goes(pull, &stand, cx));
        round_page("review-check", parts)
    }

    fn verdicts(&self, pull: &Pull, stand: &ReviewStand, cx: &mut Context<Self>) -> AnyElement {
        let want = if pull.mine { Verdict::Comment } else { pull.review.verdict };
        let is_open = stand.is_open();
        let shown: Vec<Verdict> =
            VERDICTS.into_iter().filter(|verdict| *verdict == want || is_open && !pull.mine).collect();
        let proposed = pull.review.conclusion.as_ref().map(|end| end.verdict);
        let proposed = proposed.filter(|_| stand.phase == ReviewPhase::Choosing && !pull.mine);
        let cards = shown.iter().map(|verdict| {
            let (glyph, hue) = verdict_mark(*verdict, cx);
            let hue = if *verdict == Verdict::Comment { cx.colors().text_strong } else { hue };
            let card = VerdictCard::new(verdict_name(*verdict), glyph, hue);
            if Some(*verdict) == proposed { card.tag("Claude proposes") } else { card }
        });
        let cards: Vec<_> = cards.collect();
        let id = self.pull.clone();
        let picks = shown.clone();
        let pick = move |index: usize, _: &mut Window, cx: &mut App| {
            let Some(verdict) = picks.get(index).copied().filter(|_| is_open) else { return };
            cx.command(Command::EditReview { pull: id.clone(), general: None, verdict: Some(verdict) });
        };
        let selected = shown.iter().position(|verdict| *verdict == want);
        verdict_cards(selected, cards, pick, cx).into_any_element()
    }

    /// Why Claude proposes the verdict, then what does not fit with it.
    fn why(&self, pull: &Pull, stand: &ReviewStand, cx: &App) -> Vec<AnyElement> {
        let reason = pull.review.conclusion.as_ref().map(|end| end.reason.trim().to_string());
        let reason = match pull.mine {
            true => "It is your own PR, so the review is a comment.".to_string(),
            false => reason.filter(|_| stand.is_open()).unwrap_or_default(),
        };
        let mut parts = Vec::new();
        if !reason.is_empty() {
            parts.push(round_why(reason, cx).into_any_element());
        }
        let warns = stand.is_open() && !pull.mine && pull.review.verdict == Verdict::Approve;
        if warns && stand.round.blocks_going > 0 {
            let warning = "A comment that blocks the merge goes with an approval.";
            parts.push(round_warning("review-warning", warning, cx).into_any_element());
        }
        parts
    }

    fn message(&self, pull: &Pull, stand: &ReviewStand, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let name = "General message";
        if stand.is_open() {
            let focused = self.general.focus_handle(cx).is_focused(window);
            let area = write_box(self.general.clone(), focused, None::<Div>, cx).id("general").test_support();
            return round_box(name, area, cx).into_any_element();
        }
        let sent = if stand.phase == ReviewPhase::Sent { &pull.review.sent_general } else { &pull.review.general };
        let content = match sent.trim() {
            "" => round_quiet("Nothing on top of the comments", cx).into_any_element(),
            text => subject_text(markdown_message("sent-general", text.to_string(), cx), cx).into_any_element(),
        };
        round_part(name, content, cx).into_any_element()
    }

    /// The comments, by where they go.
    fn goes(&self, pull: &Pull, stand: &ReviewStand, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let messages: Vec<ReviewMessage> = self.messages(cx).into_iter().cloned().collect();
        let is_sent = stand.phase == ReviewPhase::Sent;
        if is_sent {
            let is_last = |message: &&ReviewMessage| matches!(message.state, MessageState::Sent { at, .. } if Some(at) == pull.review.sent_at);
            let rows: Vec<Div> = messages.iter().filter(is_last).map(|one| self.row(one, true, cx)).collect();
            if rows.is_empty() {
                return Vec::new();
            }
            return vec![round_rows(rows).into_any_element()];
        }
        let mut parts = Vec::new();
        for (group, name) in GROUPS {
            let of_group = |message: &&ReviewMessage| group_of(cx.replica().place_of(message)) == Some(group);
            let shown: Vec<&ReviewMessage> = messages.iter().filter(of_group).collect();
            if shown.is_empty() || group != Group::Goes && !stand.is_open() {
                continue;
            }
            let ids: Vec<MessageId> = shown.iter().map(|message| message.id.clone()).collect();
            let keep = (group == Group::Unread).then(|| {
                let keep = cx.listener(move |this, _: &ClickEvent, _, cx| this.keep_all(ids.clone(), cx));
                Button::new("keep-all", "Keep all").quiet().on_click(keep)
            });
            let rows: Vec<Div> = shown.into_iter().map(|one| self.row(one, group == Group::Goes, cx)).collect();
            parts.push(round_batch(name, keep, rows, cx).into_any_element());
        }
        if parts.is_empty() {
            let text = "No comment. Only the verdict and the general message go.";
            parts.push(round_space().into_any_element());
            parts.push(round_why(text, cx).into_any_element());
        }
        parts
    }

    fn row(&self, message: &ReviewMessage, goes: bool, cx: &mut Context<Self>) -> Div {
        let place = cx.replica().place_of(message);
        let row = send_row(message, goes, cx);
        let row = match (place, cx.replica().withdraw_of(&message.id).map(|decision| &decision.kind)) {
            (MessagePlace::TakenBack, Some(protocol::DecisionKind::Withdraw { reason, .. })) => {
                row.why(format!("Claude takes it back. {reason}"))
            }
            (MessagePlace::Gone, _) => row.why("The last push removed this line."),
            _ => row,
        };
        let is_open = self.stand(cx).is_some_and(|stand| stand.is_open());
        let can_flip = is_open && !matches!(place, MessagePlace::Gone | MessagePlace::Sent);
        let id = message.id.clone();
        let row = match can_flip {
            true => {
                let id = id.clone();
                row.on_flip(cx.listener(move |this, _: &ClickEvent, _, cx| match goes {
                    true => cx.command(Command::Discard { message: id.clone() }),
                    false => this.keep_all(vec![id.clone()], cx),
                }))
            }
            false => row,
        };
        let open = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.visit(View::Comments, window, cx);
            this.open_comment(Some(id.clone()), cx);
        });
        plain_rows([row.on_open(open)])
    }

    /// What the last review said, and what the user can still do about it.
    fn done(&self, pull: &Pull, stand: &ReviewStand, cx: &mut Context<Self>) -> AnyElement {
        let last = self.messages(cx).into_iter().filter(
            |message| matches!(message.state, MessageState::Sent { at, .. } if Some(at) == pull.review.sent_at),
        );
        let last: Vec<MessageId> = last.map(|message| message.id.clone()).collect();
        let when = pull.review.sent_at.map(|at| words::sentence(&words::ago(cx.now(), at, cx.zone())));
        let count = (!last.is_empty()).then(|| format!("with {}", words::count(last.len(), "comment")));
        let detail = words::join(when.into_iter().chain(count));
        let mut actions = Vec::new();
        if let Some(message) = last.first().cloned() {
            let back = Button::new("take-back", "Take back")
                .quiet()
                .tip("Deletes this review on Gitea. Its comments come back here.")
                .on_click(move |_, _, cx| cx.command(Command::TakeBack { message: message.clone() }));
            actions.push(back.into_any_element());
        }
        if !stand.is_over {
            let again = cx.listener(|this, _: &ClickEvent, window, cx| this.launch_again(false, window, cx));
            let again = Button::new("review-again", "Review again").quiet().on_click(again);
            actions.push(again.into_any_element());
        }
        let url = pull.url.clone();
        let see = Button::new("see-forge", "View on Gitea");
        actions.push(see.on_click(move |_, _, cx| cx.open_url(&url)).into_any_element());
        let mark = verdict_mark(pull.review.verdict, cx);
        round_done(mark, verdict_said(pull.review.verdict), detail, actions, cx).into_any_element()
    }
}

/// What the user must know of the pull request before a verdict.
fn gate(pull: &Pull, cx: &App) -> Vec<(Icon, Hsla, SharedString)> {
    let c = cx.colors();
    let mut facts = Vec::new();
    match pull.checks.as_ref().and_then(|checks| checks.state) {
        Some(CheckState::Failure) => facts.push((Icon::Halt, c.removed, "Tests failed".into())),
        Some(CheckState::Pending) => facts.push((Icon::Clock, c.text_soft, "Checks running".into())),
        Some(_) => facts.push((Icon::Check, c.added, "Checks pass".into())),
        None => {}
    }
    match pull.conflict {
        true => facts.push((Icon::Alert, c.removed, format!("Conflict with {}", pull.base.branch).into())),
        false if pull.conflict_unknown => facts.push((Icon::Clock, c.text_soft, "Conflict not known yet".into())),
        false => facts.push((Icon::Check, c.added, "No conflict".into())),
    }
    let others = pull.reviewers.iter().filter(|one| !cx.replica().is_user(&one.login)).map(|one| {
        let (glyph, hue, said) = match one.state {
            ReviewerState::Approved => (Icon::Check, c.added, "approved"),
            ReviewerState::ChangesRequested => (Icon::Halt, c.removed, "asked for changes"),
            ReviewerState::Commented => (Icon::Message, c.text_soft, "commented"),
            ReviewerState::Asked if one.at.is_some() => (Icon::Clock, c.text_soft, "was asked again"),
            ReviewerState::Asked => (Icon::Clock, c.text_soft, "has not read it"),
        };
        (glyph, hue, SharedString::from(format!("{} {said}", name(&one.login))))
    });
    facts.extend(others);
    facts
}
