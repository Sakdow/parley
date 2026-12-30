//! A turn that Claude did not answer because it was signed out. The card over the message box has the sign-in.

use super::{ThreadView, draw::quiet_line};
use crate::client::Ask as _;
use protocol::*;
use ui::prelude::*;

impl ThreadView {
    /// A sign-in from the card starts the thread again. After one from a terminal, the last turn proposes it.
    pub(super) fn signed_out(&self, at: u32, cx: &App) -> AnyElement {
        const TEXT: &str = "Claude was signed out and did not answer.";
        let replica = cx.replica();
        let is_last = replica.open.get(&self.id).and_then(|open| open.turns.keys().next_back()) == Some(&at);
        let is_at_rest = replica.threads.get(&self.id).is_some_and(|thread| thread.status.is_signed_out());
        let can_go_on = is_last && is_at_rest && replica.claude.login == Login::Fine;
        let resume = Command::Resume { thread: self.id.clone() };
        let go_on = Button::new(("go-on", at as usize), "Continue").small();
        let go_on = can_go_on.then(|| go_on.on_click(move |_, _, cx| cx.command(resume.clone())));
        let line = quiet_line(Icon::Warning, TEXT.into(), cx).id(("ended", at as usize)).test_support();
        line.aria_label(TEXT).children(go_on).into_any_element()
    }
}
