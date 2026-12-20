//! The bar at the bottom: what is ready, the verdict and the only button that sends all.

use super::{PullPanel, View, comments::Filter, is_ready};
use crate::client::Ask as _;
use protocol::{Command, MessageKind, MessageState, Pull, SendState, Verdict};
use ui::prelude::*;

const VERDICTS: [(Verdict, &str); 3] =
    [(Verdict::Comment, "Comment"), (Verdict::Approve, "Approve"), (Verdict::RequestChanges, "Request changes")];

impl PullPanel {
    /// Sends each text that the user did not leave yet, then the whole review.
    fn send_all(&mut self, cx: &mut Context<Self>) {
        for card in self.cards.values() {
            card.update(cx, |card, cx| card.save(cx));
        }
        let pull = self.pull.clone();
        if let Some(general) = self.general.update(cx, |general, cx| general.take(cx)) {
            cx.command(Command::EditReview { pull: pull.clone(), general: Some(general), verdict: None });
        }
        cx.command(Command::SendMessages { pull, messages: Vec::new(), whole: true });
    }

    pub(super) fn send_bar(&self, pull: &Pull, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let bar =
            div().row().flex_none().gap(px(8.)).h(px(48.)).pl(px(14.)).pr(px(12.)).border_t_1().border_color(c.line);
        match &pull.review.send {
            SendState::Held { .. } => bar.children(self.held(cx)),
            SendState::Sending => {
                bar.child(Waves::new()).child(div().text_color(c.text_soft).child("Sending to Gitea…"))
            }
            SendState::Failed { reason } => {
                let reason = format!("Send failed. {reason}");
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
                    .child(self.send_button("Retry", false, cx))
            }
            SendState::Idle => bar.children(self.idle(pull, cx)),
        }
    }

    fn held(&self, cx: &mut Context<Self>) -> [AnyElement; 2] {
        let held = self.messages(cx).into_iter().filter(|m| matches!(m.state, MessageState::Held { .. })).count();
        let left = self.leaves.map(|at| at.saturating_duration_since(cx.background_executor().now()));
        let secs = left.map_or(0, |left| left.as_secs_f32().ceil() as u32).max(1);
        let what = match held {
            0 => "Sending review".to_string(),
            1 => "Sending 1 message".into(),
            held => format!("Sending {held} messages"),
        };
        let cancel = {
            let pull = self.pull.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(Command::CancelSend { pull: pull.clone() })
        };
        [
            div().fill().truncate().child(format!("{what} in {secs}s")).into_any_element(),
            Button::new("cancel-send", "Cancel send").on_click(cancel).into_any_element(),
        ]
    }

    fn idle(&self, pull: &Pull, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = *cx.colors();
        let messages = self.messages(cx);
        let ready = messages.iter().filter(|message| is_ready(message)).count();
        let sent = messages.iter().filter(|message| matches!(message.state, MessageState::Sent { .. })).count();
        let has_blocking = messages.iter().any(|m| is_ready(m) && m.kind == MessageKind::Blocking);
        let has_general = !self.general.read(cx).value(cx).trim().is_empty();
        let verdict = pull.review.verdict;
        let warns = verdict == Verdict::Approve && has_blocking;
        let text = match (ready, sent) {
            _ if warns => "A ready message is blocking".to_string(),
            (0, 0) => "No messages ready".into(),
            (0, 1) => "1 message on Gitea".into(),
            (0, sent) => format!("{sent} messages on Gitea"),
            (1, _) => "1 message ready".into(),
            (ready, _) => format!("{ready} messages ready"),
        };
        let write = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.general_open = true;
            this.filter = Filter::All;
            this.set_view(View::Comments, window, cx);
            this.general.focus_handle(cx).focus(window, cx);
        });
        let can_write = ready == 0 && sent == 0 && !has_general;
        let left = div()
            .fill()
            .row()
            .gap(px(8.))
            .when(!can_write, |el| {
                el.child(div().truncate().when(warns, |el| el.text_color(c.signal_text)).child(text))
            })
            .when(ready == 0 && sent > 0, |el| {
                let url = pull.url.clone();
                el.child(
                    Button::new("see-forge", "View on Gitea")
                        .quiet()
                        .after(Icon::External)
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                )
            })
            .when(can_write, |el| {
                el.ml(px(-10.)).child(Button::new("write-general", "Write general message").quiet().on_click(write))
            });
        let can_send = ready > 0 || has_general || verdict != Verdict::Comment;
        let label = if ready > 1 { "Send all" } else { "Send" };
        vec![
            left.into_any_element(),
            self.verdicts(pull, cx).into_any_element(),
            self.send_button(label, !can_send, cx).into_any_element(),
        ]
    }

    fn verdicts(&self, pull: &Pull, _: &mut Context<Self>) -> Segmented {
        let current = VERDICTS.iter().position(|(verdict, _)| *verdict == pull.review.verdict).unwrap_or(0);
        let id = self.pull.clone();
        let choice = VERDICTS.iter().fold(Segmented::new("verdict", current), |choice, (verdict, label)| {
            let choice = choice.option(*label);
            if pull.mine && *verdict != Verdict::Comment { choice.off("Your own PR") } else { choice }
        });
        choice.on_pick(move |index, _, cx| {
            let verdict = VERDICTS.get(index).map(|(verdict, _)| *verdict);
            cx.command(Command::EditReview { pull: id.clone(), general: None, verdict });
        })
    }

    fn send_button(&self, label: &'static str, disabled: bool, cx: &mut Context<Self>) -> Button {
        let button =
            Button::new("send-all", label).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send_all(cx)));
        if disabled { button.disabled(true) } else { button.primary() }
    }
}
