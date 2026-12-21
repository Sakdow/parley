//! What a review adds to a conversation: its card in a work thread, and the points that Claude writes.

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
/// What Claude proposes to send.
pub fn proposal(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Approve => "Claude proposes to approve",
        Verdict::RequestChanges => "Claude proposes to request changes",
        Verdict::Comment => "Claude proposes a comment",
    }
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
                let verdict =
                    conclusion.map_or_else(|| "No verdict yet".to_string(), |end| proposal(end.verdict).to_string());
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

    /// A point that Claude wrote, with its state now. A click opens it in the pull request.
    pub(super) fn point(&mut self, turn: u32, step: u32, cx: &mut Context<Self>) -> AnyElement {
        let replica = cx.replica();
        let body = self.step(turn, step, cx).map(|step| &step.body);
        let kind = replica.threads.get(&self.id).map(|thread| &thread.kind);
        let (Some(StepBody::Tool(tool)), Some(ThreadKind::Review { pull })) = (body, kind) else {
            return div().into_any_element();
        };
        let c = *cx.colors();
        let input = |name: &str| tool.input.get(name).cloned().unwrap_or_default();
        let field = |name: &str| input(name).as_str().unwrap_or_default().to_string();
        let (path, text) = (field("path"), field("text"));
        let id = tool.output.as_ref().and_then(|output| point_id(&output.head));
        let found = replica.messages_of(pull).into_iter().find(|message| match id {
            Some(id) => message.id.as_str() == id,
            None => message.anchor.path == path && message.original.as_deref() == Some(text.as_str()),
        });
        let kind = serde_json::from_value(input("kind")).unwrap_or(MessageKind::Issue);
        let title = found.map_or_else(|| field("title"), |message| message.title.clone());
        let line = found.map(|message| message.anchor.line).or(input("line").as_u64().map(|line| line as u32));
        let end = match found {
            _ if tool.state == ToolState::Running => "writing…",
            Some(message) => state(message),
            None => "removed",
        };
        let to_read = found.is_some_and(|message| message.state == MessageState::Draft);
        let target = Target::Pull { pull: pull.clone(), path: Some(path), line };
        Row::new(("point", step as usize))
            .name(title.clone())
            .mx(px(-8.))
            .px(px(8.))
            .min_h(px(24.))
            .start(div().w(px(size::ICON_SMALL)).flex().justify_center().child(Dot::new(tone(kind))))
            .child(div().fill().truncate().text_color(if to_read { c.text } else { c.text_faint }).child(title))
            .end(div().flex_none().type_small().text_color(c.text_faint).child(end))
            .on_click(go::go(target))
            .into_any_element()
    }
}

/// The id of the point in the reply of `add_point`: the last word between backticks.
fn point_id(reply: &str) -> Option<&str> {
    reply.rsplit('`').nth(1)
}
