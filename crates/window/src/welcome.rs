//! Makes a workspace: the first page of the app, and the page of "New workspace".

use crate::{
    client::{Ask as _, News},
    go::{self, Section, Target},
    health::{self, Health},
    words,
};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{Command, FoundRepo, Query, Reply, WorkspaceId, replica::Touch};
use std::{collections::BTreeSet, path::PathBuf};
use ui::prelude::*;

/// A longer list gets a field that filters it.
const SHORT: usize = 8;

pub struct WelcomePage {
    name: Entity<InputState>,
    filter: Entity<InputState>,
    /// `None` until the engine gives a list.
    found: Option<Vec<FoundRepo>>,
    looking: bool,
    picked: BTreeSet<PathBuf>,
    known: BTreeSet<WorkspaceId>,
    waiting: bool,
    /// The user asked for the workspace without a repo in it.
    needs_repo: bool,
    health: Entity<Health>,
    focus: FocusHandle,
    _watch: [Subscription; 3],
}

impl WelcomePage {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter repos"));
            let name = cx.new(|cx| InputState::new(window, cx).placeholder("Name, for example Support"));
            let mut this = Self {
                found: None,
                looking: false,
                picked: BTreeSet::new(),
                known: cx.replica().workspaces.keys().cloned().collect(),
                waiting: false,
                needs_repo: false,
                health: Health::new(cx),
                focus: cx.focus_handle(),
                _watch: [
                    cx.subscribe(&name, |this: &mut Self, _, event, cx| {
                        if matches!(event, InputEvent::PressEnter { .. }) {
                            this.create(cx);
                        }
                    }),
                    cx.observe(&filter, |_, _, cx| cx.notify()),
                    cx.subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| {
                        this.hear(news, window, cx)
                    }),
                ],
                name,
                filter,
            };
            this.look(Vec::new(), cx);
            this
        })
    }

    /// Without a folder, the engine looks in the usual places of the home folder.
    fn look(&mut self, roots: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.looking = true;
        let found = cx.ask(Query::Discover { roots: roots.clone() });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                this.looking = false;
                // A refusal is not an empty list. The page asks again when the engine is back.
                let Ok(Reply::Repos(repos)) = found else { return };
                let all = this.found.get_or_insert_default();
                for repo in repos {
                    if roots.contains(&repo.path) {
                        this.picked.insert(repo.path.clone());
                    }
                    if all.iter().all(|other| other.path != repo.path) {
                        all.push(repo);
                    }
                }
                all.sort_by_key(|repo| std::cmp::Reverse(repo.last_commit));
                cx.notify();
            });
        })
        .detach();
    }

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let paths =
            cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: true, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let _ = this.update(cx, |this, cx| this.look(paths, cx));
        })
        .detach();
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        self.needs_repo = self.picked.is_empty();
        if self.waiting {
            return;
        }
        if self.needs_repo {
            return cx.notify();
        }
        let typed = self.name.read(cx).value().trim().to_string();
        let first =
            self.picked.first().and_then(|path| path.file_name()).map(|name| name.to_string_lossy().into_owned());
        let Some(name) = Some(typed).filter(|name| !name.is_empty()).or(first) else { return };
        self.waiting = true;
        let made = cx.command_result(Command::CreateWorkspace { name, roots: Vec::new() });
        cx.spawn(async move |this, cx| {
            if made.await.is_err() {
                let _ = this.update(cx, |this, cx| {
                    this.waiting = false;
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// The workspace exists now: it gets its repositories, then the window shows it.
    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(news, News::Loaded | News::Touch(Touch::Shell)) {
            return;
        }
        if matches!(news, News::Loaded) && self.found.is_none() && !self.looking {
            self.look(Vec::new(), cx);
        }
        let new = cx.replica().workspaces.keys().find(|id| !self.known.contains(id)).cloned();
        let Some(workspace) = new.filter(|_| self.waiting) else { return cx.notify() };
        self.waiting = false;
        let first = cx.replica().workspaces.len() == 1;
        self.known.insert(workspace.clone());
        for path in std::mem::take(&mut self.picked) {
            cx.command(Command::AddRepo { workspace: workspace.clone(), path });
        }
        window.dispatch_action(Box::new(go::Go(Target::Workspace(Some(workspace)))), cx);
        // The first start goes on with the rest of what the app needs.
        if first {
            window.dispatch_action(Box::new(go::Go(Target::Settings(Section::Setup))), cx);
        }
    }

    fn repos(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let Some(found) = &self.found else {
            return div()
                .row()
                .gap(px(8.))
                .p(px(16.))
                .text_color(c.text_faint)
                .child(Waves::new())
                .child("Looking for repos…")
                .into_any_element();
        };
        if found.is_empty() {
            return div()
                .p(px(16.))
                .text_color(c.text_faint)
                .child("No Git repos found. Choose a folder.")
                .into_any_element();
        }
        let filter = self.filter.read(cx).value().trim().to_lowercase();
        let is_shown = |repo: &FoundRepo| repo.path.to_string_lossy().to_lowercase().contains(&filter);
        let rows = found.iter().enumerate().filter(|(_, repo)| is_shown(repo)).map(|(index, repo)| {
            let on = self.picked.contains(&repo.path);
            let path = repo.path.clone();
            let when = repo.last_commit.map(|at| words::ago(cx.now(), at, cx.zone())).unwrap_or_default();
            Row::new(("found", index))
                .name(repo.name.clone())
                .selected(on)
                .start(check(on, cx))
                .child(div().flex_none().child(repo.name.clone()))
                .child(
                    div()
                        .fill()
                        .truncate()
                        .text_ellipsis_start()
                        .text_color(c.text_faint)
                        .child(words::path(&repo.path)),
                )
                .end(div().type_small().text_color(c.text_faint).child(when))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if !this.picked.remove(&path) {
                        this.picked.insert(path.clone());
                    }
                    cx.notify();
                }))
        });
        let rows: Vec<_> = rows.collect();
        let nothing =
            rows.is_empty().then(|| div().px(px(12.)).py(px(8.)).text_color(c.text_faint).child("No matching repos"));
        let list = div().id("found").col().p(px(4.)).h(px(320.)).overflow_y_scroll().children(rows).children(nothing);
        if found.len() <= SHORT {
            return list.h_auto().into_any_element();
        }
        let filter = div().p(px(8.)).border_b_1().border_color(c.line).child(Field::new(&self.filter, "Filter"));
        div().col().child(filter).child(list).into_any_element()
    }
}

fn check(on: bool, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .size(px(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_color(if on { c.text } else { c.line_strong })
        .when(on, |el| el.bg(c.text).text_color(c.pane).child(icon(Icon::Check).size(px(12.)).text_color(c.pane)))
}

impl Focusable for WelcomePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for WelcomePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let needs_claude = health::need(&cx.replica().claude).is_some();
        let first = self.known.is_empty();
        let (says, tone) = match (self.picked.len(), self.needs_repo) {
            (0, true) => ("Choose a repo first".into(), c.text_strong),
            (0, false) => (String::new(), c.text_faint),
            (count, _) => (words::count(count, "repo"), c.text_faint),
        };
        let title = if first { "Choose your first repos" } else { "New workspace" };
        div()
            .id("welcome")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p(px(40.))
            .child(
                div()
                    .w_full()
                    .max_w(px(640.))
                    .col()
                    .gap(px(16.))
                    .when(first, |el| el.child(div().flex().pb(px(12.)).child(Wordmark::new(40.))))
                    .child(
                        div().col().gap(px(4.)).child(div().type_page().text_color(c.text_strong).child(title)).child(
                            div()
                                .text_color(c.text_soft)
                                .child("A workspace groups the repos of one topic. Each window shows one."),
                        ),
                    )
                    .when(needs_claude, |el| el.child(self.health.clone()))
                    .child(Field::new(&self.name, "Workspace name").id("workspace-name"))
                    .child(div().card(cx).child(self.repos(cx)))
                    .child(
                        div()
                            .row()
                            .gap(px(8.))
                            .child(
                                Button::new("folder", "Choose folder")
                                    .before(Icon::Folder)
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_folder(cx))),
                            )
                            .child(div().fill())
                            .child(div().text_color(tone).child(says))
                            .child(
                                Button::new("create", "Create workspace")
                                    .primary()
                                    .busy(self.waiting)
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.create(cx))),
                            ),
                    ),
            )
    }
}
