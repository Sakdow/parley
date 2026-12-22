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
    /// The subjects of the thread, then the button that adds one. `shown` says if the panel is on the screen.
    /// On a review, the panel shows the pull request of the page: only the other subjects are here.
    pub fn band(&mut self, shown: bool, cx: &mut Context<Self>) -> AnyElement {
        let page_pull = match &self.owner {
            Owner::Pull(pull) => Some(Key::Pull(pull.clone())),
            _ => None,
        };
        let keys: Vec<Key> = self.keys(cx).into_iter().filter(|key| Some(key) != page_pull.as_ref()).collect();
        let current = shown.then(|| self.open.clone()).flatten();
        let closable = matches!(self.owner, Owner::Thread(_));
        let chips = keys.into_iter().enumerate().map(|(index, key)| {
            let (glyph, label) = self.name(&key, cx);
            let count = match (&key, &self.code) {
                (Key::Code, Some(code)) => code.read(cx).changed(cx),
                (Key::Team, _) => self.agent_count(cx),
                _ => 0,
            };
            let on = current.as_ref() == Some(&key) || key == Key::Team && matches!(current, Some(Key::Agent(_)));
            let shut = key.clone();
            let pick = cx.listener(move |this, _: &ClickEvent, window, cx| this.pick(key.clone(), shown, window, cx));
            let chip = Chip::new(("subject", index), glyph, label, pick).count(count).selected(on);
            match closable {
                true => chip.on_close(
                    ("close-subject", index),
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.close_subject(shut.clone(), shown, window, cx)
                    }),
                ),
                false => chip,
            }
        });
        let chips: Vec<_> = chips.collect();
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.adding = this.adding.is_none().then_some(Adding::What);
            cx.notify();
        });
        let close = {
            let this = cx.weak_entity();
            move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.adding = None;
                    cx.notify();
                });
            }
        };
        let menu = self.adding.map(|adding| floating(Place::Below, self.add_menu(adding, shown, cx), close));
        let add = self.thread().map(|_| match chips.is_empty() {
            true => Button::new("add-subject", "Add subject").small().quiet().before(Icon::Plus),
            false => Button::icon("add-subject", Icon::Plus, "Add to thread").small(),
        });
        let band = ChipBand::new(chips);
        match add {
            Some(add) => band.add(add.on_click(toggle), menu.map(IntoElement::into_any_element)).into_any_element(),
            None => band.into_any_element(),
        }
    }

    fn name(&self, key: &Key, cx: &App) -> (Icon, String) {
        match key {
            Key::Code => (Icon::Folder, "Code".into()),
            Key::Pull(pull) => {
                let number = cx.replica().pulls.get(pull).map_or(0, |pull| pull.number);
                (Icon::Pull, format!("PR #{number}"))
            }
            Key::Diagram(_) => (Icon::Diagram, "Diagram".into()),
            Key::Team => (Icon::Team, "Swarm".into()),
            Key::Agent(call) => {
                let name = self.with_agent(call, cx, |agent| agent.name());
                (Icon::Team, name.unwrap_or_else(|| "Agent".into()))
            }
        }
    }

    fn agent_count(&self, cx: &App) -> usize {
        let open = self.thread().and_then(|thread| cx.replica().open.get(&thread));
        open.map_or(0, |open| crate::team::of(open).len())
    }

    /// `4 agents, 9 posts`.
    fn swarm_size(&self, cx: &App) -> String {
        let open = self.thread().and_then(|thread| cx.replica().open.get(&thread));
        let posts = open.map_or(0, |open| open.posts.len());
        let posts = (posts > 0).then(|| crate::words::count(posts, "post"));
        crate::words::join([crate::words::count(self.agent_count(cx), "agent"), posts.unwrap_or_default()])
    }

    fn with_agent<T>(&self, call: &str, cx: &App, read: impl FnOnce(&crate::team::Agent) -> T) -> Option<T> {
        let open = cx.replica().open.get(&self.thread()?)?;
        crate::team::of(open).iter().find(|agent| agent.call() == call).map(read)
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
            Some(key @ Key::Team) => {
                let (glyph, label) = self.name(key, cx);
                (glyph, label, Some(self.swarm_size(cx)))
            }
            Some(key @ Key::Agent(call)) => {
                let (glyph, label) = self.name(key, cx);
                let kind = self.with_agent(call, cx, |agent| agent.kind().map(str::to_string)).flatten();
                (glyph, label, Some(kind.map_or_else(|| "Swarm".into(), |kind| format!("Swarm, {kind}"))))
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
