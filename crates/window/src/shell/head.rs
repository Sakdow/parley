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
        let known = cx.replica().threads.get(thread)?;
        let (title, is_given) = (words::thread_title(known), !known.named);
        let pane = self.pane(window, cx);
        let (shown, panel) = (pane.open, pane.panel.clone());
        let (is_plain, (repos, branch)) = (panel.read(cx).is_plain(cx), panel.read(cx).place(cx));
        let chips = panel.update(cx, |panel, cx| panel.chips(shown, cx));
        if is_plain && !shown {
            let name = format!("subject-name-{thread}");
            let title = GivenName::new(name, title, cx.colors().pane).by_claude(is_given);
            return Some(talk_title("subject-title", title, chips, cx).into_any_element());
        }
        let repos = (!repos.is_empty()).then(|| SubjectFact::new("thread-repos", repos).icon(Icon::Folder));
        let branch = branch.map(|branch| SubjectFact::new("thread-branch", branch).icon(Icon::Branch));
        Some(
            SubjectHead::new(WorkMark::thread().size(32.), title)
                .given(is_given.then(|| thread.to_string().into()))
                .facts(repos.into_iter().chain(branch))
                .children(chips)
                .into_any_element(),
        )
    }
}
