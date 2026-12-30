//! The head of the page of a thread: its name, where Claude works, and the chips that open a part beside the talk.

use super::Shell;
use crate::{client::Ask as _, words};
use protocol::ThreadId;
use ui::prelude::*;

impl Shell {
    /// A thread without code has only its name, over its column.
    pub(super) fn thread_head(
        &mut self,
        thread: &ThreadId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let title = words::thread_title(cx.replica().threads.get(thread)?);
        let pane = self.pane(window, cx);
        let (shown, panel) = (pane.open, pane.panel.clone());
        let (is_plain, (repos, branch)) = (panel.read(cx).is_plain(cx), panel.read(cx).place(cx));
        let chips = panel.update(cx, |panel, cx| panel.chips(shown, cx));
        if is_plain && !shown {
            return Some(talk_title("subject-title", title, chips, cx).into_any_element());
        }
        let repos = (!repos.is_empty()).then(|| SubjectFact::new("thread-repos", repos).icon(Icon::Folder));
        let branch = branch.map(|branch| SubjectFact::new("thread-branch", branch).icon(Icon::Branch));
        Some(
            SubjectHead::new(WorkMark::thread().size(32.), title)
                .facts(repos.into_iter().chain(branch))
                .children(chips)
                .into_any_element(),
        )
    }
}
