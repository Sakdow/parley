//! Starts a review: what must hold after the pull request, where Claude looks first, and which repos it reads.

mod draw;
mod say;

use crate::{
    client::{Ask as _, News},
    go::Close,
    panel::pull::other_repos,
};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use protocol::{Command, PullId, RepoId, ReviewLaunch, ReviewSettings, WorkspaceId, replica::Touch};
use std::collections::HashSet;
use ui::prelude::*;

pub struct Launch {
    pull: PullId,
    workspace: WorkspaceId,
    intent: Entity<TextareaState>,
    focus: Entity<InputState>,
    left_out: HashSet<RepoId>,
    fresh: bool,
    busy: bool,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<DismissEvent> for Launch {}

impl Launch {
    /// The words and the repos of the last pass come back, so a second pass starts with one key.
    pub fn new(pull: PullId, workspace: WorkspaceId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let review = cx.replica().pulls.get(&pull).map(|pull| pull.review.clone()).unwrap_or_default();
        cx.new(|cx: &mut Context<Self>| {
            let intent = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(2, 6)
                    .placeholder("What must hold after this PR, in your words")
                    .default_value(review.intent.clone())
            });
            let focus = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Files or one question to look at first")
                    .default_value(review.focus.clone())
            });
            let subscriptions = [
                cx.subscribe(&intent, |_, _, _: &InputEvent, cx| cx.notify()),
                cx.subscribe(&focus, |_, _, _: &InputEvent, cx| cx.notify()),
                cx.subscribe(&cx.client(), |_, _, news, cx| {
                    if matches!(news, News::Loaded | News::Touch(Touch::Shell | Touch::Pull(_))) {
                        cx.notify();
                    }
                }),
            ];
            let others = other_repos(&pull, &workspace, cx);
            let left_out = match review.repos.is_empty() {
                true => HashSet::new(),
                false => others.into_iter().map(|(repo, _)| repo).filter(|repo| !review.repos.contains(repo)).collect(),
            };
            Self { pull, workspace, intent, focus, left_out, fresh: false, busy: false, _subscriptions: subscriptions }
        })
    }

    fn others(&self, cx: &App) -> Vec<(RepoId, String)> {
        other_repos(&self.pull, &self.workspace, cx)
    }

    /// The drafts of Claude that a start from scratch drops, if a pass ran before.
    fn last_pass(&self, cx: &App) -> Option<usize> {
        let replica = cx.replica();
        let drafts = replica.messages_of(&self.pull).into_iter();
        let drafts = drafts.filter(|message| message.original.is_some() && message.state.is_editable()).count();
        let has_run = replica.pulls.get(&self.pull).is_some_and(|pull| pull.review.thread.is_some());
        (has_run || drafts > 0).then_some(drafts)
    }

    fn toggle_repo(&mut self, repo: &RepoId, cx: &mut Context<Self>) {
        if !self.left_out.remove(repo) {
            self.left_out.insert(repo.clone());
        }
        cx.notify();
    }

    fn set_style(&self, change: impl FnOnce(&mut ReviewSettings), cx: &mut Context<Self>) {
        let mut settings = cx.replica().settings.clone();
        change(&mut settings.review);
        cx.command(Command::UpdateSettings(settings.into()));
    }

    /// The dialog stays open if the engine refuses, so the user loses no word.
    fn launch(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let repos = self.others(cx).into_iter().map(|(repo, _)| repo).filter(|repo| !self.left_out.contains(repo));
        let launch = ReviewLaunch {
            pull: self.pull.clone(),
            workspace: self.workspace.clone(),
            intent: self.intent.read(cx).value().trim().to_string(),
            focus: self.focus.read(cx).value().trim().to_string(),
            repos: repos.collect(),
            fresh: self.fresh,
        };
        self.busy = true;
        let answer = cx.command_result(Command::LaunchReview(launch));
        cx.spawn(async move |this, cx| {
            let is_launched = answer.await.is_ok();
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if is_launched {
                    cx.emit(DismissEvent);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Enter in the intent writes a new line. Ctrl Enter starts from anywhere.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if event.keystroke.key != "enter" {
            return;
        }
        let in_focus = self.focus.focus_handle(cx).is_focused(window);
        if modifiers.secondary(cx) || (in_focus && !modifiers.modified()) {
            self.launch(cx);
            cx.stop_propagation();
        }
    }

    fn close(&mut self, _: &Close, _: &mut Window, cx: &mut Context<Self>) {
        cx.propagate();
    }
}

impl Focusable for Launch {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.intent.focus_handle(cx)
    }
}
