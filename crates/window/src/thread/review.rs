//! What a review adds to a conversation: its card in a work thread, and the list of its messages.

use super::ThreadView;
use crate::{
    client::Ask as _,
    go::{self, Target},
    words,
};
use protocol::*;
use ui::prelude::*;

pub fn tone(kind: MessageKind) -> Tone {
    match kind {
        MessageKind::Blocking => Tone::Signal,
        MessageKind::Issue => Tone::Plain,
        _ => Tone::Faint,
    }
}

pub fn state(message: &ReviewMessage) -> &'static str {
    match &message.state {
        MessageState::Draft => "to review",
        MessageState::Held { .. } => "sends in a few seconds",
        MessageState::Sending => "sending…",
        MessageState::Sent { .. } => "sent",
        MessageState::Discarded => "ignored",
        MessageState::Lost => "line gone",
        MessageState::Failed { .. } => "send failed",
    }
}

/// The verdict that Claude proposes, as a short label.
fn verdict(verdict: Verdict) -> String {
    match verdict {
        Verdict::Approve => "Claude proposes to approve",
        Verdict::RequestChanges => "Claude proposes to request changes",
        Verdict::Comment => "Claude proposes a comment",
    }
    .into()
}

impl ThreadView {
    pub(super) fn joined(&mut self, index: usize, pull: &PullId, cx: &mut Context<Self>) -> AnyElement {
        let replica = cx.replica();
        let Some(found) = replica.pulls.get(pull) else { return div().into_any_element() };
        let c = *cx.colors();
        let messages = replica.messages_of(pull);
        let ready = messages.iter().filter(|m| m.state == MessageState::Draft).count();
        let conclusion = found.review.conclusion.clone();
        let general = found.review.general.clone();
        let detail = words::join([
            conclusion.as_ref().map(|end| end.reason.clone()).unwrap_or_default(),
            if ready > 0 { format!("{} to review", words::count(ready, "message")) } else { String::new() },
        ]);
        let title = format!("Review of PR #{}, joined", found.number);
        let opened = self.joined_open;
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.joined_open = !this.joined_open;
            this.resize(index, cx);
        });
        div()
            .card(cx)
            .child(
                Row::new("joined")
                    .name(title.clone())
                    .rounded(px(0.))
                    .px(px(12.))
                    .py(px(8.))
                    .gap(px(10.))
                    .start(icon(Icon::Pull).text_color(c.text_faint))
                    .child(two_lines(div().strong().child(title), detail, cx))
                    .end(
                        icon(if opened { Icon::ChevronDown } else { Icon::ChevronRight })
                            .size(px(size::ICON_SMALL))
                            .text_color(c.text_faint),
                    )
                    .on_click(toggle),
            )
            .when(opened, |el| {
                let verdict = conclusion.map_or_else(|| "No verdict yet".to_string(), |end| verdict(end.verdict));
                let general = (!general.trim().is_empty()).then_some(general);
                el.child(
                    div()
                        .col()
                        .gap(px(4.))
                        .px(px(12.))
                        .py(px(10.))
                        .border_t_1()
                        .border_color(c.line)
                        .child(
                            div()
                                .row()
                                .gap(px(6.))
                                .type_small()
                                .text_color(c.text_faint)
                                .child(icon(Icon::Goal).size(px(size::ICON_SMALL)))
                                .child(verdict),
                        )
                        .children(general),
                )
            })
            .into_any_element()
    }

    pub(super) fn messages(&mut self, pull: &PullId, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let messages: Vec<ReviewMessage> = cx.replica().messages_of(pull).into_iter().cloned().collect();
        let ready = messages.iter().filter(|m| m.state == MessageState::Draft).count();
        let after = match ready {
            0 => "No messages left to review.".to_string(),
            1 => "1 message ready. Review it on the right, then send.".into(),
            count => {
                format!("{count} messages ready. Review on the right, then send one or all.")
            }
        };
        let rows = messages.into_iter().enumerate().map(|(index, message)| {
            let quiet = !matches!(message.state, MessageState::Draft);
            let target = Target::Pull {
                pull: pull.clone(),
                path: Some(message.anchor.path.clone()),
                line: Some(message.anchor.line),
            };
            Row::new(("proposed", index))
                .rounded(px(0.))
                .px(px(12.))
                .min_h(px(32.))
                .start(Dot::new(tone(message.kind)))
                .child(
                    div()
                        .fill()
                        .truncate()
                        .text_color(if quiet { c.text_faint } else { c.text })
                        .child(message.title.clone()),
                )
                .end(div().flex_none().type_small().text_color(c.text_faint).child(state(&message)))
                .on_click(go::go(target))
        });
        div().col().gap(px(16.)).child(card_rows(rows, cx)).child(div().type_message().child(after)).into_any_element()
    }
}
