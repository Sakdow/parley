//! What the panel puts beside the tabs: the thread that the review is joined to, and a new review.

use super::{PullPanel, View};
use crate::{
    client::Ask as _,
    go::{self, Go, Overlay, Target},
    words,
};
use protocol::{Command, PullId, Refusal, RepoId, Thread, ThreadId, ThreadKind, WorkspaceId};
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
    let mut threads: Vec<_> = threads
        .filter(|thread| thread.workspace == *workspace && thread.kind == ThreadKind::Work && !thread.archived)
        .collect();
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
    let menu = menu.item("Un nouveau fil", item(Picked::New(workspace.clone()))).icon(Icon::Plus);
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

/// Opens the thread when the engine accepts the command.
pub fn follow(answer: Task<Result<(), Refusal>>, thread: ThreadId, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            if answer.await.is_ok() {
                let _ = cx.update(|window, cx| window.dispatch_action(Box::new(Go(Target::Thread(thread))), cx));
            }
        })
        .detach();
}

impl PullPanel {
    pub(super) fn tab_actions(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(pull) = cx.replica().pulls.get(&self.pull) else { return Vec::new() };
        let joined = pull.review.joined.clone();
        if self.host.is_some() && self.host == joined {
            let detach = {
                let pull = self.pull.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    cx.command(Command::DetachReview { pull: pull.clone() })
                }
            };
            return vec![
                Button::new("detach", "Détacher")
                    .quiet()
                    .tip("La review quitte ce fil. Elle reste dans Reviews.")
                    .on_click(detach)
                    .into_any_element(),
                Button::new("open-review", "Ouvrir dans Reviews")
                    .on_click(go::go(Target::Review(self.pull.clone())))
                    .into_any_element(),
            ];
        }
        vec![
            self.join_button(joined, pull.number, cx).into_any_element(),
            Button::new("launch-review", "Lancer une review")
                .before(Icon::Goal)
                .on_click(go::open(Overlay::Launch(self.pull.clone())))
                .into_any_element(),
        ]
    }

    fn join_button(&self, joined: Option<ThreadId>, number: u32, cx: &mut Context<Self>) -> Div {
        let thread = joined.as_ref().and_then(|thread| cx.replica().threads.get(thread));
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.joining = !this.joining;
            cx.notify();
        });
        let button = match thread {
            Some(thread) => Button::new("join", shortened(&thread.title))
                .before(Icon::Message)
                .after(Icon::ChevronDown)
                .tip(format!("Jointe à « {} »", thread.title)),
            None => Button::new("join", "Joindre à un fil"),
        };
        let menu = self.joining.then(|| {
            let this = cx.weak_entity();
            let close = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.joining = false;
                    cx.notify();
                });
            };
            floating(Place::BelowRight, self.join_menu(joined, number, close.clone(), cx), close)
        });
        div().relative().child(button.selected(self.joining).on_click(toggle)).children(menu)
    }

    fn join_menu(
        &self,
        joined: Option<ThreadId>,
        number: u32,
        close: impl Fn(&mut Window, &mut App) + Clone + 'static,
        cx: &App,
    ) -> Menu {
        let pull = self.pull.clone();
        let done = close.clone();
        let menu = threads_menu("join-menu".into(), format!("Joindre la review de la PR #{number} à"), &pull, cx, {
            let pull = pull.clone();
            move |picked, window, cx| {
                done(window, cx);
                let pull = pull.clone();
                match picked {
                    Picked::Thread(thread) => cx.command(Command::JoinReview { pull, thread }),
                    Picked::New(workspace) => treat(pull, workspace, window, cx),
                }
            }
        });
        let c = *cx.colors();
        let note = "Claude y lit les objectifs, les réponses et les messages. La review reste aussi dans Reviews.";
        let note = div().px(px(8.)).py(px(4.)).type_small().text_color(c.text_faint).child(note);
        let Some(thread) = joined else { return menu.footer(note) };
        let detach = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            close(window, cx);
            cx.command(Command::DetachReview { pull: pull.clone() });
        };
        menu.footer(
            div().col().child(note).child(
                div()
                    .row()
                    .gap(px(4.))
                    .px(px(2.))
                    .pb(px(2.))
                    .child(
                        Button::new("open-thread", "Ouvrir le fil")
                            .small()
                            .quiet()
                            .on_click(go::go(Target::Thread(thread))),
                    )
                    .child(Button::new("detach", "Détacher").small().quiet().on_click(detach)),
            ),
        )
    }

    /// The files and the comments share one diff: the comments show only the parts around them.
    pub(super) fn set_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        match view {
            View::Map => self.open_map(window, cx),
            // The forge does not move the date of a pull request for a check, so the poll can skip it.
            View::Info if self.view != View::Info => {
                if let Some(url) = cx.replica().pulls.get(&self.pull).map(|pull| pull.url.clone()) {
                    cx.command(Command::WatchPull { url });
                }
            }
            View::Files if self.view != View::Files => self.diff.update(cx, |diff, cx| diff.set_short(None, cx)),
            View::Comments => {
                let items = self.comment_items(cx);
                self.diff.update(cx, |diff, cx| diff.set_short(Some(items), cx));
            }
            View::Info | View::Files => {}
        }
        self.view = view;
        cx.notify();
    }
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

fn shortened(title: &str) -> String {
    const LONGEST: usize = 24;
    match title.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", title[..end].trim_end()),
        None => title.to_string(),
    }
}
