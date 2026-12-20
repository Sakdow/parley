//! The threads of the workspace, grouped by who must act.

use crate::{
    client::{Ask as _, News},
    go::{self, FindAll, NewThread, OpenCode, OpenReviews, OpenSettings, OpenWorkspace, Target},
    keys, setup,
    shell::Page,
    words,
};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{
    Command, Thread, ThreadId, ThreadKind, ThreadStatus, WorkspaceId,
    replica::{ThreadGroup, Touch},
};
use ui::prelude::*;

/// The older threads. The palette finds the others.
const OLDER: usize = 12;
/// A wait longer than this one changes the text of a row without any event.
const MINUTE: std::time::Duration = std::time::Duration::from_secs(60);

pub struct Sidebar {
    workspace: Option<WorkspaceId>,
    page: Page,
    workspaces: bool,
    menu: Option<(ThreadId, Point<Pixels>)>,
    renaming: Option<(ThreadId, Entity<InputState>, Subscription)>,
    _news: Subscription,
    _clock: Task<()>,
}

impl Sidebar {
    pub fn new(workspace: Option<WorkspaceId>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            Self {
                workspace,
                page: Page::New,
                workspaces: false,
                menu: None,
                renaming: None,
                _news: cx.subscribe(&client, |_, _, news, cx| {
                    if matches!(news, News::Loaded | News::Touch(Touch::Shell | Touch::Pull(_))) {
                        cx.notify();
                    }
                }),
                _clock: cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(MINUTE).await;
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            return;
                        }
                    }
                }),
            }
        })
    }

    pub fn set_workspace(&mut self, workspace: Option<WorkspaceId>, cx: &mut Context<Self>) {
        self.workspace = workspace;
        cx.notify();
    }

    pub fn select(&mut self, page: &Page, cx: &mut Context<Self>) {
        self.page.clone_from(page);
        cx.notify();
    }

    fn nav(&self, id: &'static str, glyph: Icon, label: &'static str, on: bool, cx: &App) -> Row {
        let c = cx.colors();
        Row::new(id)
            .name(label)
            .selected(on)
            .text_color(if on { c.text } else { c.text_soft })
            .start(icon(glyph))
            .child(div().fill().child(label))
    }

    fn group(&self, title: &'static str, waits: bool, threads: &[&Thread], cx: &mut Context<Self>) -> Option<Div> {
        if threads.is_empty() {
            return None;
        }
        let c = *cx.colors();
        let count = div().when(waits, |el| el.text_color(c.signal_text)).child(threads.len().to_string());
        let threads: Vec<Thread> = threads.iter().map(|thread| (*thread).clone()).collect();
        let rows: Vec<AnyElement> = threads.iter().map(|thread| self.thread(thread, cx)).collect();
        Some(div().col().child(section_title(title, count, cx).px(px(8.)).pb(px(4.))).children(rows))
    }

    fn thread(&self, thread: &Thread, cx: &mut Context<Self>) -> AnyElement {
        if let Some((id, input, _)) = &self.renaming
            && *id == thread.id
        {
            return div().px(px(4.)).py(px(4.)).child(Field::new(input, "Titre du fil")).into_any_element();
        }
        let c = *cx.colors();
        let replica = cx.replica();
        let (on, target) = match &thread.kind {
            ThreadKind::Review { pull } => (self.page == Page::Review(pull.clone()), Target::Review(pull.clone())),
            _ => (self.page == Page::Thread(thread.id.clone()), Target::Thread(thread.id.clone())),
        };
        let dot = |tone| div().pt(px(6.5)).child(Dot::new(tone)).into_any_element();
        let mark = match replica.group_of(thread) {
            _ if matches!(thread.status, ThreadStatus::Failed { .. }) => dot(Tone::Bad),
            ThreadGroup::Yours => dot(Tone::Signal),
            ThreadGroup::Working => div().pt(px(3.)).child(Waves::new().size(size::ICON_SMALL)).into_any_element(),
            ThreadGroup::Recent => dot(Tone::Faint),
        };
        let repo = thread.repos().find_map(|repo| replica.repos.get(repo)).map(|repo| repo.name.clone());
        let pull = thread.pulls().find_map(|pull| replica.pulls.get(pull)).map(|pull| format!("PR #{}", pull.number));
        let subject = pull.or(repo).unwrap_or_default();
        let failing = replica.failing_delivery(thread).filter(|_| thread.status == ThreadStatus::Idle);
        let state = match (failing, replica.group_of(thread)) {
            (Some(pull), _) => format!("PR #{}, CI en échec", pull.number),
            (None, ThreadGroup::Recent) => words::ago(cx.now(), thread.updated_at, cx.zone()),
            (None, _) => words::activity(thread),
        };
        // The message that waits in a thread that is not open, so the user finds it again.
        let draft = thread.draft.as_ref().filter(|_| !on).map(|draft| {
            let first = draft.text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
            format!("Brouillon : {first}")
        });
        let name = format!("{}, {}", words::thread_title(thread), draft.as_deref().unwrap_or(&state));
        let second = draft.unwrap_or_else(|| words::join([subject, state]));
        let menu = {
            let id = thread.id.clone();
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.menu = Some((id.clone(), event.position));
                cx.notify();
            })
        };
        div()
            .id(SharedString::from(format!("menu-{}", thread.id)))
            .on_mouse_down(MouseButton::Right, menu)
            .child(
                Row::new(SharedString::from(format!("thread-{}", thread.id)))
                    .name(name)
                    .selected(on)
                    .items_start()
                    .py(px(5.))
                    .start(div().w(px(size::ICON_SMALL)).flex().justify_center().child(mark))
                    .child(
                        two_lines(words::thread_title(thread), second, cx)
                            .when(!on && thread.status == ThreadStatus::Idle, |el| el.text_color(c.text)),
                    )
                    .on_click(go::go(target)),
            )
            .into_any_element()
    }

    fn rename(&mut self, thread: ThreadId, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let title = cx.replica().threads.get(&thread).map(|thread| thread.title.clone()).unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(title));
        input.update(cx, |input, cx| input.focus(window, cx));
        let subscription = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                return;
            }
            let Some((thread, ..)) = this.renaming.take() else { return };
            let title = input.read(cx).value().trim().to_string();
            let old = cx.replica().threads.get(&thread).map(|thread| thread.title.clone());
            if !title.is_empty() && old.as_ref() != Some(&title) {
                cx.command(Command::Rename { thread, title });
            }
            cx.notify();
        });
        self.renaming = Some((thread, input, subscription));
        cx.notify();
    }

    fn thread_menu(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (thread, at) = self.menu.clone()?;
        let this = cx.weak_entity();
        let close = {
            let this = this.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.menu = None;
                    cx.notify();
                });
            }
        };
        let rename = {
            let thread = thread.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.rename(thread.clone(), window, cx));
            }
        };
        let archive = {
            let close = close.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                close(window, cx);
                cx.command(Command::Archive { thread: thread.clone() });
            }
        };
        let menu = Menu::new("thread-menu").width(180.).item("Renommer", rename).icon(Icon::Edit);
        let menu = menu.item("Archiver", archive).icon(Icon::Trash);
        Some(ui::floating_at(at, menu, close))
    }

    fn workspace_row(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let replica = cx.replica();
        let name = self.workspace.as_ref().and_then(|id| replica.workspaces.get(id)).map(|w| w.name.clone());
        let name = name.unwrap_or_else(|| "Aucun espace de travail".into());
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.workspaces = !this.workspaces;
            cx.notify();
        });
        let row = Row::new("workspace")
            .name(format!("Espace de travail : {name}"))
            .selected(self.workspaces)
            .text_color(c.text_soft)
            .start(icon(Icon::Layers))
            .child(div().fill().truncate().child(name))
            .end(icon(Icon::ChevronUp).size(px(12.)).text_color(c.text_faint))
            .on_click(toggle);
        let menu = self.workspaces.then(|| self.workspace_menu(cx));
        div().relative().child(row).children(menu)
    }

    fn workspace_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.workspaces = false;
                cx.notify();
            });
        };
        let act = |action: Box<dyn Action>| {
            let close = close.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                close(window, cx);
                window.dispatch_action(action.boxed_clone(), cx);
            }
        };
        let replica = cx.replica();
        let mut workspaces: Vec<_> = replica.workspaces.values().collect();
        workspaces.sort_by(|a, b| a.name.cmp(&b.name));
        let mut menu = Menu::new("workspaces").width(260.).title("Dans cette fenêtre");
        for workspace in &workspaces {
            let target = Target::Workspace(Some(workspace.id.clone()));
            menu = menu
                .item(workspace.name.clone(), act(Box::new(go::Go(target))))
                .detail(words::count(workspace.repos.len(), "repo"))
                .checked(Some(&workspace.id) == self.workspace.as_ref());
        }
        let others: Vec<_> = workspaces.iter().filter(|w| Some(&w.id) != self.workspace.as_ref()).collect();
        let mut more = div().col();
        for (index, workspace) in others.iter().enumerate() {
            more = more.child(
                Row::new(("window", index))
                    .start(icon(Icon::Window).text_color(cx.colors().text_faint))
                    .child(div().fill().truncate().child(format!("{} dans une autre fenêtre", workspace.name)))
                    .on_click(act(Box::new(OpenWorkspace(workspace.id.clone())))),
            );
        }
        more = more.child(
            Row::new("new-workspace")
                .start(icon(Icon::Plus).text_color(cx.colors().text_faint))
                .child("Nouvel espace de travail")
                .on_click(act(Box::new(go::Go(Target::Workspace(None))))),
        );
        floating(Place::Above, menu.footer(more), close)
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.sidebar").entered();
        let c = *cx.colors();
        let client = cx.client();
        let replica = &client.read(cx).replica;
        let pulls = replica.pulls_waiting();
        let (cures, watched) = (replica.cures_waiting(), replica.settings.maintainer.as_ref().is_some_and(|m| m.on));
        let faults = replica.faults.values().filter(|fault| fault.state.is_open()).count();
        let (unset, asked) = (setup::not_ready(replica), setup::to_ask(replica).len());
        let list = |group| -> Vec<Thread> {
            let Some(workspace) = &self.workspace else { return Vec::new() };
            replica.threads_in(workspace, group).into_iter().cloned().collect()
        };
        let (yours, working, recent) =
            (list(ThreadGroup::Yours), list(ThreadGroup::Working), list(ThreadGroup::Recent));
        let (now, zone) = (cx.now(), cx.zone().clone());
        let (today, older): (Vec<_>, Vec<_>) =
            recent.iter().partition(|thread| words::same_day(now, thread.updated_at, &zone));
        let hidden = older.len().saturating_sub(OLDER);
        let groups = [
            self.group("À toi", true, &yours.iter().collect::<Vec<_>>(), cx),
            self.group("Claude travaille", false, &working.iter().collect::<Vec<_>>(), cx),
            self.group("Aujourd’hui", false, &today, cx),
            self.group("Plus ancien", false, &older[..older.len() - hidden], cx),
        ];
        let count = |count: usize, waits: bool| {
            div().strong().text_color(if waits { c.signal_text } else { c.text_faint }).child(count.to_string())
        };
        div()
            .id("sidebar")
            .col()
            .size_full()
            .child(
                div()
                    .px(px(8.))
                    .pt(px(4.))
                    .pb(px(12.))
                    .child(
                        self.nav(
                            "reviews",
                            Icon::Pull,
                            "Reviews",
                            matches!(self.page, Page::Reviews | Page::Review(_)),
                            cx,
                        )
                        .when(pulls > 0, |row| row.end(count(pulls, true)))
                        .on_click(go::run(OpenReviews)),
                    )
                    .child(
                        self.nav("code", Icon::Folder, "Code", self.page == Page::Files, cx)
                            .end(key_hint(keys::of::<OpenCode>(cx), cx))
                            .on_click(go::run(OpenCode)),
                    )
                    .child(
                        self.nav("new", Icon::Plus, "Nouveau fil", self.page == Page::New, cx)
                            .end(key_hint(keys::of::<NewThread>(cx), cx))
                            .on_click(go::run(NewThread)),
                    )
                    .child(
                        self.nav("find", Icon::Search, "Chercher", false, cx)
                            .end(key_hint(keys::of::<FindAll>(cx), cx))
                            .on_click(go::run(FindAll)),
                    ),
            )
            .child(
                div()
                    .id("threads")
                    .col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(16.))
                    .px(px(8.))
                    .pb(px(12.))
                    .overflow_y_scroll()
                    .children(groups.into_iter().flatten())
                    .when(hidden > 0, |el| {
                        el.child(
                            Row::new("older")
                                .text_color(c.text_faint)
                                .child(format!("Chercher dans {}", words::count(hidden, "autre fil")))
                                .on_click(go::run(FindAll)),
                        )
                    }),
            )
            .child(
                div()
                    .px(px(8.))
                    .pb(px(8.))
                    .when(watched, |el| {
                        el.child(
                            self.nav("faults", Icon::Bug, "Erreurs de l’app", self.page == Page::Faults, cx)
                                .when(faults > 0, |row| {
                                    row.end(count(if cures > 0 { cures } else { faults }, cures > 0))
                                })
                                .on_click(go::go(Target::Faults(None))),
                        )
                    })
                    .when(unset > 0, |el| {
                        el.child(
                            self.nav("setup", Icon::Setup, "Mise en route", self.page == Page::Setup, cx)
                                .end(count(if asked > 0 { asked } else { unset }, asked > 0))
                                .on_click(go::go(Target::Setup)),
                        )
                    })
                    .child(self.workspace_row(cx))
                    .child(
                        self.nav("settings", Icon::Settings, "Réglages", matches!(self.page, Page::Settings(_)), cx)
                            .end(key_hint(keys::of::<OpenSettings>(cx), cx))
                            .on_click(go::run(OpenSettings)),
                    ),
            )
            .children(self.thread_menu(cx))
    }
}
