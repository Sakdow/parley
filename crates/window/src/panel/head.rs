//! The header of the panel, and the subjects of the thread that open it.

use super::{Adding, Key, Owner, Panel};
use crate::{
    client::Ask as _,
    go::{TogglePanel, ToggleThread, run},
    keys,
};
use protocol::Subject;
use ui::prelude::*;

impl Panel {
    /// The subjects of the thread for the head of its page, then the button that adds one. `shown` says if the panel
    /// is on the screen.
    pub fn chips(&mut self, shown: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let current = shown.then(|| self.open.clone()).flatten();
        let mut chips: Vec<AnyElement> = Vec::new();
        for (index, key) in self.keys(cx).into_iter().enumerate() {
            let on = current.as_ref() == Some(&key);
            let (glyph, label, detail) = self.short(&key, cx);
            let (_, added, removed) = if key == Key::Code { self.size(cx) } else { Default::default() };
            let shut = key.clone();
            let chip = SubjectChip::new(("subject", index), glyph, label)
                .detail(detail)
                .lines(added, removed)
                .lit(on)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.pick(key.clone(), shown, window, cx);
                }))
                .on_close(
                    ("close-subject", index),
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.close_subject(shut.clone(), shown, window, cx)
                    }),
                );
            chips.push(chip.into_any_element());
        }
        chips.push(self.add_button(chips.is_empty(), shown, cx));
        chips
    }

    fn add_button(&self, alone: bool, shown: bool, cx: &mut Context<Self>) -> AnyElement {
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.adding = this.adding.is_none().then_some(Adding::What);
            cx.notify();
        });
        let this = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.adding = None;
                cx.notify();
            });
        };
        let menu = self.adding.map(|adding| floating(Place::BelowRight, self.add_menu(adding, shown, cx), close));
        let button = match alone {
            true => Button::new("add-subject", "Add code").small().quiet().before(Icon::Plus),
            false => Button::icon("add-subject", Icon::Plus, "Add to thread"),
        };
        with_menu(button.on_click(toggle), menu).into_any_element()
    }

    /// The thread is a talk: nothing goes beside it.
    pub fn is_plain(&self, cx: &App) -> bool {
        let thread = self.thread().and_then(|thread| cx.replica().threads.get(&thread));
        self.closed.is_empty()
            && self.keys(cx).iter().all(|key| *key == Key::Questions)
            && thread.is_none_or(|thread| thread.subjects.is_empty())
    }

    /// The repositories of the thread, then the branch where Claude works.
    pub fn place(&self, cx: &App) -> (String, Option<String>) {
        let replica = cx.replica();
        let thread = self.thread().and_then(|thread| replica.threads.get(&thread));
        let repos = thread.iter().flat_map(|thread| thread.repos()).filter_map(|repo| replica.repos.get(repo));
        let branch = self.code.as_ref().and_then(|code| code.read(cx).changes().read(cx).branch().map(str::to_string));
        (crate::words::join(repos.map(|repo| repo.name.clone())), branch)
    }

    /// The files of the change, then its lines.
    fn size(&self, cx: &App) -> (usize, u32, u32) {
        self.code.as_ref().map(|code| code.read(cx).changes().read(cx).size()).unwrap_or_default()
    }

    /// A subject in the head of the page: its icon, its name and what it holds.
    fn short(&self, key: &Key, cx: &App) -> (Icon, String, Option<String>) {
        let (glyph, label) = self.name(key, cx);
        match key {
            Key::Code => {
                let (files, ..) = self.size(cx);
                (glyph, label, (files > 0).then(|| crate::words::count(files, "file")))
            }
            Key::Pull(pull) => {
                let number = cx.replica().pulls.get(pull).map(|pull| format!("#{}", pull.number));
                (glyph, "PR".into(), number)
            }
            Key::Team => (glyph, label, Some(self.agent_count(cx).to_string())),
            Key::Questions => (glyph, label, self.thread().and_then(|thread| crate::questions::asked(&thread, cx))),
            Key::Diagram(_) => (glyph, label, None),
        }
    }

    fn name(&self, key: &Key, cx: &App) -> (Icon, String) {
        match key {
            Key::Code => (Icon::Code, "Code".into()),
            Key::Pull(pull) => {
                let number = cx.replica().pulls.get(pull).map_or(0, |pull| pull.number);
                (Icon::Pull, format!("PR #{number}"))
            }
            Key::Diagram(_) => (Icon::Diagram, "Diagram".into()),
            Key::Team => (Icon::Agents, "Agents".into()),
            Key::Questions => (Icon::Ask, "Questions".into()),
        }
    }

    fn agent_count(&self, cx: &App) -> usize {
        let open = self.thread().and_then(|thread| cx.replica().open.get(&thread));
        open.map_or(0, |open| crate::team::of(open).len())
    }

    /// Back and forward, what the panel shows, its actions, then the buttons that give the width and hide it. The
    /// files of the workspace are a page of their own, without the last two.
    pub(super) fn head(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let page = matches!(self.owner, Owner::Workspace(_));
        let back = Button::icon("lens-back", Icon::ArrowLeft, "Back")
            .small()
            .key(keys::of::<crate::go::Back>(cx))
            .disabled(!self.can_walk(true, cx))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.walk(true, window, cx);
            }));
        let forward = Button::icon("lens-forward", Icon::ArrowRight, "Forward")
            .small()
            .disabled(!self.can_walk(false, cx))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.walk(false, window, cx);
            }));
        let (glyph, label, detail) = self.title(cx);
        let actions = self.actions(window, cx);
        let (fold, width) = if self.folded { (Icon::Shrink, "Show thread") } else { (Icon::Expand, "Full width") };
        let end = (!page).then(|| {
            [
                Button::icon("toggle-thread", fold, width)
                    .small()
                    .key(keys::of::<ToggleThread>(cx))
                    .on_click(run(ToggleThread)),
                Button::icon("close-panel", Icon::Close, "Close panel")
                    .small()
                    .key(keys::of::<TogglePanel>(cx))
                    .on_click(run(TogglePanel)),
            ]
        });
        LensHead::new(back, forward, glyph, label)
            .detail(detail)
            .actions(actions)
            .end(end.into_iter().flatten())
            .into_any_element()
    }

    /// What the panel shows. A pull request adds its title.
    fn title(&self, cx: &App) -> (Icon, String, Option<String>) {
        match &self.open {
            Some(key @ Key::Pull(pull)) => {
                let (glyph, label) = self.name(key, cx);
                (glyph, label, cx.replica().pulls.get(pull).map(|pull| pull.title.clone()))
            }
            Some(key) => {
                let (glyph, label) = self.name(key, cx);
                (glyph, label, None)
            }
            None => (Icon::Layers, "Panel".into(), None),
        }
    }

    fn add_menu(&self, adding: Adding, shown: bool, cx: &mut Context<Self>) -> Menu {
        let this = cx.weak_entity();
        let step = |next: Adding| {
            let this = this.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.adding = Some(next);
                    cx.notify();
                });
            }
        };
        let add = |subject: Subject| {
            let this = this.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.add(subject.clone(), shown, window, cx));
            }
        };
        let replica = cx.replica();
        let thread = self.thread().and_then(|thread| replica.threads.get(&thread));
        let has = |subject: &Subject| thread.is_some_and(|thread| thread.subjects.contains(subject));
        match adding {
            Adding::What => Menu::new("add")
                .width(232.)
                .title("Add to thread")
                .item("Repo", step(Adding::Repo))
                .icon(Icon::Repo)
                .item("PR and review", step(Adding::Pull))
                .icon(Icon::Pull),
            Adding::Repo => {
                let mut menu = Menu::new("add-repo").width(260.).title("Which repo?");
                let workspace = thread.and_then(|thread| replica.workspaces.get(&thread.workspace));
                for repo in workspace.iter().flat_map(|w| &w.repos).filter_map(|repo| replica.repos.get(repo)) {
                    let subject = Subject::Repo { repo: repo.id.clone() };
                    let on = has(&subject);
                    menu = menu.item(repo.name.clone(), add(subject)).checked(on);
                }
                menu
            }
            Adding::Pull => {
                let mut menu = Menu::new("add-pull").width(340.).title("Which PR?");
                let mut pulls: Vec<_> = replica.pulls.values().collect();
                pulls.retain(|pull| pull.state == protocol::PullState::Open);
                pulls.sort_by_key(|pull| std::cmp::Reverse(pull.updated_at));
                for pull in pulls.into_iter().take(10) {
                    let subject = Subject::Pull { pull: pull.id.clone() };
                    let on = has(&subject);
                    menu = menu
                        .item(format!("#{}, {}", pull.number, pull.title), add(subject))
                        .detail(pull.slug.clone())
                        .checked(on);
                }
                menu
            }
        }
    }
}
