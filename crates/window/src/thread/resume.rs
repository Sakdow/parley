//! What the message box proposes when Claude stopped before the end of its turn.

use super::ThreadView;
use crate::{client::Ask as _, words};
use protocol::*;
use ui::prelude::*;

impl ThreadView {
    /// `None` when another card has the way out: the sign-in, the limit, the next try of the app, the folder that is
    /// gone, or the step of a ticket.
    pub(super) fn resume(&self, cx: &App) -> Option<Banner> {
        let thread = self.thread(cx).filter(|_| self.part.is_none())?;
        let (text, action) = match &thread.status {
            ThreadStatus::Interrupted { at } => {
                (format!("Interrupted at {}. Engine restarted mid-turn.", words::time(*at, cx.zone())), "Resume")
            }
            ThreadStatus::Failed { .. } if thread.goes_on().is_some() => return None,
            status @ ThreadStatus::Failed { .. } if !status.is_signed_out() && !status.is_limited() => {
                let last = cx.replica().open.get(&self.id).and_then(|open| open.last_turn());
                match last.and_then(|turn| turn.failure.as_ref()) {
                    Some(TurnFailure::NotSent(refusal)) if refusal.code == RefusalCode::NotFound => return None,
                    Some(TurnFailure::NotSent(_)) => ("Claude did not get your message.".to_owned(), "Send again"),
                    _ => ("Claude stopped before the end.".to_owned(), "Resume"),
                }
            }
            _ => return None,
        };
        let resume = Command::Resume { thread: thread.id.clone() };
        let resume = Button::new("resume", action).small().on_click(move |_, _, cx| cx.command(resume.clone()));
        Some(Banner::new("interrupted", text).child(resume))
    }
}
