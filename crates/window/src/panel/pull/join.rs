//! The works that can take the review of a pull request.

use super::{PullPanel, Shown};
use crate::{
    client::Ask as _,
    go::{self, Go, Target},
    words,
};
use protocol::{Command, PullId, RepoId, Thread, ThreadId, WorkspaceId};
use ui::prelude::*;

const WIDTH: f32 = 340.;
const THREADS: usize = 8;

/// Where the user wants the work on the review.
#[derive(Debug, Clone)]
pub enum Picked {
    Thread(ThreadId),
    New(WorkspaceId),
}

/// The workspace that has the repository of the pull request, or the last one that the user opened.
pub fn workspace_of(pull: &PullId, cx: &App) -> Option<WorkspaceId> {
    let replica = cx.replica();
    let repo = replica.pulls.get(pull).and_then(|pull| pull.repo.as_ref());
    let has_repo = |workspace: &&protocol::Workspace| repo.is_some_and(|repo| workspace.repos.contains(repo));
    let last = || replica.workspaces.values().max_by_key(|workspace| workspace.opened_at);
    replica.workspaces.values().find(has_repo).or_else(last).map(|workspace| workspace.id.clone())
}

/// The repositories of the workspace except the one of the pull request. Claude can read them in a review.
pub fn other_repos(pull: &PullId, workspace: &WorkspaceId, cx: &App) -> Vec<(RepoId, String)> {
    let replica = cx.replica();
    let own = replica.pulls.get(pull).and_then(|pull| pull.repo.as_ref());
    let repos = replica.workspaces.get(workspace).map(|workspace| workspace.repos.as_slice()).unwrap_or_default();
    let repos = repos.iter().filter(|repo| Some(*repo) != own).filter_map(|repo| replica.repos.get(repo));
    repos.map(|repo| (repo.id.clone(), repo.name.clone())).collect()
}

fn threads<'a>(workspace: &WorkspaceId, cx: &'a App) -> Vec<&'a Thread> {
    let threads = cx.replica().threads.values();
    let mut threads: Vec<_> =
        threads.filter(|thread| thread.workspace == *workspace && thread.has_own_row() && !thread.archived).collect();
    threads.sort_by_key(|thread| std::cmp::Reverse(thread.updated_at));
    threads.truncate(THREADS);
    threads
}

/// The work threads where a review can go.
pub fn threads_menu(
    id: SharedString,
    title: impl Into<SharedString>,
    pull: &PullId,
    cx: &App,
    pick: impl Fn(Picked, &mut Window, &mut App) + Clone + 'static,
) -> Menu {
    let menu = Menu::new(id).width(WIDTH).title(title);
    let Some(workspace) = workspace_of(pull, cx) else { return menu };
    let replica = cx.replica();
    let joined = replica.pulls.get(pull).and_then(|pull| pull.review.joined.as_ref());
    let item = |picked: Picked| {
        let pick = pick.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| pick(picked.clone(), window, cx)
    };
    let menu = menu.item("New thread", item(Picked::New(workspace.clone()))).icon(Icon::Plus);
    threads(&workspace, cx).into_iter().fold(menu, |menu, thread| {
        let repos = thread.repos().filter_map(|repo| replica.repos.get(repo)).map(|repo| repo.name.clone());
        let repos = words::join(repos);
        let menu = menu
            .item(thread.title.clone(), item(Picked::Thread(thread.id.clone())))
            .icon(Icon::Message)
            .checked(joined == Some(&thread.id));
        if repos.is_empty() { menu } else { menu.detail(repos) }
    })
}

impl PullPanel {
    /// The buttons of the panel of a work thread. The page of the pull request has its own.
    pub(super) fn head_actions(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(pull) = self.shown(cx) else { return Vec::new() };
        let joined = pull.review.joined.clone();
        let id = self.pull.clone();
        let link = match self.host.is_some() && self.host == joined {
            true => {
                let detach = Command::DetachReview { pull: id.clone() };
                Button::new("detach", "Detach")
                    .quiet()
                    .tip("Removes the review from this thread. It stays in Reviews.")
                    .on_click(move |_, _, cx| cx.command(detach.clone()))
                    .into_any_element()
            }
            false => {
                let toggle = cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_menu(Shown::Join, window, cx));
                let button = Button::new("join", "Add to a work").quiet().on_click(toggle);
                with_menu(button.selected(self.menu.is(&Shown::Join)), self.join_menu(cx)).into_any_element()
            }
        };
        let open = Button::new("open-review", "Open in Reviews").on_click(go::go(Target::Review(id)));
        vec![link, open.into_any_element()]
    }

    /// The works that can take the review. The page of the pull request opens it too.
    pub(super) fn join_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.menu.is(&Shown::Join) {
            return None;
        }
        let number = self.shown(cx)?.number;
        let this = cx.weak_entity();
        let close = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.menu.close(window, cx);
                cx.notify();
            });
        };
        let menu = join_menu(&self.pull, number, close, cx).keyboard(self.menu.focus());
        self.floating(&Shown::Join, Place::BelowRight, menu, cx)
    }
}

/// The works that can take the review of a pull request. `done` closes the menu.
pub fn join_menu(pull: &PullId, number: u32, done: impl Fn(&mut Window, &mut App) + Clone + 'static, cx: &App) -> Menu {
    let id = pull.clone();
    let menu = threads_menu("join-menu".into(), format!("Add PR #{number} to"), pull, cx, move |picked, window, cx| {
        done(window, cx);
        let pull = id.clone();
        match picked {
            Picked::Thread(thread) => cx.command(Command::JoinReview { pull, thread }),
            Picked::New(workspace) => treat(pull, workspace, window, cx),
        }
    });
    let note = "Claude reads its goals, answers and messages there. The review stays in Reviews too.";
    menu.footer(menu_note(note, cx))
}

/// Makes a work thread for the pull request, joins its review, then opens the thread.
pub fn treat(pull: PullId, workspace: WorkspaceId, window: &mut Window, cx: &mut App) {
    let answer = cx.command_result(Command::TreatPull { pull: pull.clone(), workspace });
    window
        .spawn(cx, async move |cx| {
            if answer.await.is_err() {
                return;
            }
            let _ = cx.update(|window, cx| {
                let joined = cx.replica().pulls.get(&pull).and_then(|pull| pull.review.joined.clone());
                if let Some(thread) = joined {
                    window.dispatch_action(Box::new(Go(Target::Thread(thread))), cx);
                }
            });
        })
        .detach();
}
