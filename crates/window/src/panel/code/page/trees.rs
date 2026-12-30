//! The tab of the worktrees: each copy of each repository, who works there and how it stands.

use super::{CodePage, RepoCopy, RepoId, Used, menus};
use crate::{client::Ask as _, go, words};
use protocol::{Query, Reply};
use std::time::Duration;
use ui::prelude::*;

const ABOUT: &str = "One copy of a repo for each work, so the agents never write over each other.";

/// How a copy stands against the branch that a pull request goes to. A work that no commit holds hides the rest.
fn state_of(copy: &RepoCopy) -> String {
    if copy.merged.is_some() && !copy.loses() {
        return "Merged".into();
    }
    if copy.is_over() {
        return "Finished".into();
    }
    if copy.dirty > 0 {
        return "Not committed".into();
    }
    let count = |number: u32, word: &str| (number > 0).then(|| format!("{number} {word}"));
    let parts: Vec<String> = [count(copy.ahead, "ahead"), count(copy.behind, "behind")].into_iter().flatten().collect();
    if parts.is_empty() { "Up to date".into() } else { parts.join(", ") }
}

/// Why nobody works in a copy.
fn idle_of(copy: &RepoCopy, cx: &App) -> String {
    if copy.main {
        return "Your main copy".into();
    }
    if let Some(pull) = copy.merged.as_ref().and_then(|pull| cx.replica().pulls.get(pull)) {
        let day = pull.closed_at.map(|at| format!(" on {}", words::date(at, cx.zone()))).unwrap_or_default();
        return format!("Merged in #{}{day}", pull.number);
    }
    if copy.left { "Its thread is closed".into() } else { "Nobody works here".into() }
}

impl CodePage {
    /// Asks the place of each copy on the disk, one after the other: a large folder takes time.
    pub(super) fn measure(&mut self, cx: &mut Context<Self>) {
        if self.measuring.is_some() {
            return;
        }
        let missing = self.copies.iter().map(|copy| &copy.id).filter(|id| !self.disk.contains_key(id));
        let missing: Vec<RepoId> = missing.cloned().collect();
        if missing.is_empty() {
            return;
        }
        self.measuring = Some(cx.spawn(async move |this, cx| {
            for copy in missing {
                let ask = Query::CopySize { copy: copy.clone() };
                let Ok(answer) = this.update(cx, |_, cx| cx.ask(ask)) else { return };
                let bytes = match answer.await {
                    Ok(Reply::Size(bytes)) => bytes,
                    _ => 0,
                };
                let told = this.update(cx, |this, cx| {
                    this.disk.insert(copy, bytes);
                    cx.notify();
                });
                if told.is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |this, _| this.measuring = None);
        }));
    }

    fn row(&self, index: usize, copy: &RepoCopy, cx: &mut Context<Self>) -> CopyRow {
        let (browsed, reviewed) = (copy.id.clone(), copy.id.clone());
        let disk = self.disk.get(&copy.id).filter(|bytes| **bytes > 0).map(|bytes| words::bytes(*bytes));
        let row = CopyRow::new(format!("copy-{index}"), menus::name_of(copy, cx))
            .idle(idle_of(copy, cx))
            .state(state_of(copy), disk.unwrap_or_default())
            .end(self.more(index, copy, cx))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.browse(&browsed, window, cx)));
        let row = match Used::of(copy, cx) {
            Some(used) => row.used(used.mark, used.name, go::go(used.target)).works(used.works),
            None => row,
        };
        if copy.files == 0 {
            return row;
        }
        let see = cx.listener(move |this, _: &ClickEvent, window, cx| this.review(&reviewed, window, cx));
        row.change(words::count(copy.files as usize, "file"), copy.added, copy.removed, see)
    }

    pub(super) fn trees(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.loaded {
            if self.refusal.is_none() {
                let wait = file_say("Reading the worktrees…", cx).p(px(24.));
                return super::super::waiting("worktrees", wait, cx);
            }
            let again = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.refusal = None;
                this.stale = Some(Duration::ZERO);
                cx.notify();
            });
            let again = Button::new("read-again", "Try again").on_click(again);
            return code_empty("Can’t read the worktrees.", Vec::new(), Some(again), cx).into_any_element();
        }
        let over = self.copies.iter().filter(|copy| copy.is_over()).count();
        let clean = (over > 0).then(|| {
            let clean = cx.listener(|this, _: &ClickEvent, window, cx| this.remove_over(window, cx));
            Button::new("remove-finished", format!("Remove {over} finished")).quiet().on_click(clean).into_any_element()
        });
        let buttons: Vec<AnyElement> = clean.into_iter().chain([self.new_button(cx)]).collect();
        let mut groups: Vec<AnyElement> = Vec::new();
        let mut last: Option<RepoId> = None;
        for (index, copy) in self.copies.iter().enumerate() {
            let repo = copy.id.base();
            if last.as_ref() != Some(&repo) {
                let title = copies_title(self.repo_name(&repo, cx), self.hue(&repo, cx), cx);
                groups.push(title.into_any_element());
                last = Some(repo);
            }
            groups.push(self.row(index, copy, cx).into_any_element());
        }
        copies_page(ABOUT, buttons, groups, cx).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;

    #[test]
    fn a_state_says_what_the_user_can_do_with_a_copy() {
        let copy = fixtures::copy("repo", "fix/a");
        assert_eq!(state_of(&copy), "Up to date");
        let late = RepoCopy { dirty: 2, ahead: 1, behind: 3, ..copy.clone() };
        assert_eq!(state_of(&late), "Not committed");
        assert_eq!(state_of(&RepoCopy { left: true, ..copy.clone() }), "Finished");
        assert_eq!(state_of(&RepoCopy { left: true, dirty: 1, ..copy.clone() }), "Not committed");
        assert_eq!(state_of(&RepoCopy { merged: Some("p".into()), ahead: 2, ..copy }), "Merged");
    }
}
