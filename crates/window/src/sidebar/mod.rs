//! The pages of the app, then the conversations that the user started, grouped by who must act.

mod side;

pub use side::waits_for;

use crate::{
    client::{Ask as _, News},
    go::{
        self, FindAll, NewThread, OpenAgents, OpenCode, OpenQuestions, OpenReviews, OpenSettings, OpenTickets,
        OpenWork, Section, Target,
    },
    keys,
    notices::Notices,
    setup,
    shell::Page,
    sign, words,
};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{
    Command, RowOf, ThreadId, Workspace, WorkspaceId,
    replica::{ThreadGroup, Touch},
};
use std::rc::Rc;
use ui::prelude::*;

/// The threads that wait for nobody. The line under them shows the older ones.
const RECENT: usize = 8;
/// With the older ones. The search finds the others.
const OLDER: usize = 60;
/// A wait longer than this one changes the text of a row without any event.
const MINUTE: std::time::Duration = std::time::Duration::from_secs(60);

/// What the list of the workspaces asks of the shell. It goes as an event: the list leaves the screen with the click.
#[derive(Clone)]
pub enum Wish {
    Go(Target),
    Window(WorkspaceId),
    /// The user drags the right edge.
    Resize,
}

/// What opens under the band of the workspace.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Switcher {
    Closed,
    List,
    Look,
}

impl EventEmitter<Wish> for Sidebar {}

pub struct Sidebar {
    workspace: Option<WorkspaceId>,
    page: Page,
    switcher: Switcher,
    draft: sign::Draft,
    menu: Option<(RowOf, Point<Pixels>)>,
    /// The user asked for the older threads.
    older: bool,
    renaming: Option<(ThreadId, Entity<InputState>, Subscription)>,
    notices: Entity<Notices>,
    _news: Subscription,
    _clock: Task<()>,
}

impl Sidebar {
    pub fn new(workspace: Option<WorkspaceId>, notices: Entity<Notices>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            Self {
                workspace,
                page: Page::Work,
                switcher: Switcher::Closed,
                draft: sign::Draft::default(),
                menu: None,
                older: false,
                renaming: None,
                notices,
                _news: cx.subscribe(&client, |this: &mut Self, _, news: &News, cx| {
                    if let News::Refused(_) | News::Touch(Touch::Shell) = news {
                        this.draft.settle(matches!(news, News::Refused(_)), cx);
                    }
                    let is_about = |touch: &Touch| {
                        matches!(touch, Touch::Shell | Touch::Pull(_) | Touch::Ticket(_) | Touch::Work(_))
                    };
                    match news {
                        News::Touch(touch) if is_about(touch) => cx.notify(),
                        News::Loaded => cx.notify(),
                        _ => {}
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

    /// Closes what is open over the list, and tells if something was.
    pub fn close(&mut self, cx: &mut Context<Self>) -> bool {
        // Without its field, a new title is not saved.
        let was_open = self.renaming.take().is_some() || self.switcher != Switcher::Closed || self.menu.is_some();
        (self.switcher, self.menu) = (Switcher::Closed, None);
        cx.notify();
        was_open
    }

    /// The rows of a group under its name. An empty group shows nothing.
    fn group(&self, title: &'static str, rows: &[RowOf], cx: &mut Context<Self>) -> Vec<AnyElement> {
        if rows.is_empty() {
            return Vec::new();
        }
        let rows: Vec<_> = rows.iter().filter_map(|row| self.row(row, cx)).collect();
        std::iter::once(side_title(title, cx).into_any_element()).chain(rows).collect()
    }

    fn row(&self, of: &RowOf, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let (RowOf::Thread(thread), Some((renamed, input, _))) = (of, &self.renaming)
            && thread == renamed
        {
            return Some(Field::new(input, "Thread title").id("thread-title").into_any_element());
        }
        let said = side::say(of, cx)?;
        let (id, menu) = (of.clone(), of.clone());
        let row = SideRow::new(side::id_of(of), said.title)
            .mark(said.mark)
            .selected(self.page == side::page_of(of))
            .on_click(go::go(go::page_of(&id)))
            .on_menu({
                let this = cx.weak_entity();
                move |at, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.menu = Some((menu.clone(), at));
                        cx.notify();
                    });
                }
            });
        Some(row.when_some(said.detail, SideRow::detail).when_some(said.age, SideRow::age).into_any_element())
    }

    fn rename(&mut self, thread: ThreadId, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let title = cx.replica().threads.get(&thread).map(|thread| thread.title.clone()).unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(title));
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let subscription = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            let leaves = matches!(event, InputEvent::Blur) && window.is_window_active();
            if !leaves && !matches!(event, InputEvent::PressEnter { .. }) {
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

    /// The menu of a row. Only a thread has a title and an end that the user chooses.
    fn row_menu(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (row, at) = self.menu.clone()?;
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
        let send = |command: Command| {
            let close = close.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                close(window, cx);
                cx.command(command.clone());
            }
        };
        let is_pinned = cx.replica().is_pinned(&row);
        let pin = Command::Pin { what: row.clone(), on: !is_pinned };
        let menu = Menu::new("row-menu").width(180.);
        let mut menu = menu.item(if is_pinned { "Unpin" } else { "Pin" }, send(pin)).icon(Icon::Tack);
        if let RowOf::Thread(thread) = row {
            let archive = {
                let (thread, close) = (thread.clone(), close.clone());
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    close(window, cx);
                    cx.command(Command::Archive { thread: thread.clone() });
                    let undo = go::Then::send(Command::Unarchive { thread: thread.clone() });
                    go::tell("Thread archived", Some(("Undo", undo)), window, cx);
                }
            };
            let rename = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.rename(thread.clone(), window, cx));
            };
            menu = menu.item("Rename", rename).icon(Icon::Edit).item("Archive", archive).icon(Icon::Trash);
        }
        Some(ui::floating_at(at, menu, close))
    }

    /// The workspace of the window at the top. A click lists the others.
    fn band(&self, cx: &mut Context<Self>) -> AnyElement {
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.switcher = if this.switcher == Switcher::Closed { Switcher::List } else { Switcher::Closed };
            cx.notify();
        });
        let open = self.switcher != Switcher::Closed;
        let Some((workspace, _)) = sign::here(self.workspace.as_ref(), cx) else {
            let menu = open.then(|| self.workspace_menu(cx));
            let row = Row::new("workspace")
                .name("Workspace: none")
                .selected(open)
                .text_color(cx.colors().text_soft)
                .start(icon(Icon::Layers))
                .child("No workspace")
                .on_click(toggle);
            return div().relative().px(px(8.)).pt(px(4.)).child(row).children(menu).into_any_element();
        };
        let menu = match self.switcher {
            Switcher::Closed => None,
            Switcher::List => Some(self.workspace_menu(cx).into_any_element()),
            Switcher::Look => Some(self.look_menu(&workspace, cx).into_any_element()),
        };
        let shown = sign::of(&Workspace { look: self.draft.look_of(&workspace), ..workspace.clone() });
        let band = Band::new("workspace", &shown)
            .detail(words::count(workspace.repos.len(), "repo"))
            .open(open)
            .on_click(toggle);
        div().relative().child(band).children(menu).into_any_element()
    }

    fn close_switcher(cx: &mut Context<Self>) -> impl Fn(&mut Window, &mut App) + use<> {
        let this = cx.weak_entity();
        move |_, cx| {
            let _ = this.update(cx, |this, cx| {
                this.switcher = Switcher::Closed;
                cx.notify();
            });
        }
    }

    /// Closes the switcher and asks the shell for the wish.
    fn act(wish: Wish, cx: &mut Context<Self>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        let this = cx.weak_entity();
        move |_, _, cx| {
            let _ = this.update(cx, |this, cx| {
                this.switcher = Switcher::Closed;
                cx.emit(wish.clone());
                cx.notify();
            });
        }
    }

    fn workspace_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut workspaces: Vec<Workspace> = cx.replica().workspaces.values().cloned().collect();
        workspaces.sort_by(|a, b| a.name.cmp(&b.name));
        let mut menu = Menu::new("workspaces").width(260.).title("In this window");
        for workspace in &workspaces {
            menu = menu
                .item(workspace.name.clone(), Self::act(Wish::Go(Target::Workspace(Some(workspace.id.clone()))), cx))
                .lead(Emblem::new(&sign::of(workspace)))
                .detail(words::count(workspace.repos.len(), "repo"))
                .checked(Some(&workspace.id) == self.workspace.as_ref());
        }
        let faint = cx.colors().text_faint;
        let change = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.switcher = Switcher::Look;
            cx.notify();
        });
        let mut more = div().col().when(self.workspace.is_some(), |more| {
            more.child(
                Row::new("change-look").start(icon(Icon::Edit).text_color(faint)).child("Change look").on_click(change),
            )
        });
        let others: Vec<_> = workspaces.iter().filter(|w| Some(&w.id) != self.workspace.as_ref()).collect();
        for (index, workspace) in others.iter().enumerate() {
            more = more.child(
                Row::new(("window", index))
                    .start(icon(Icon::Window).text_color(faint))
                    .child(div().fill().truncate().child(format!("{} in another window", workspace.name)))
                    .on_click(Self::act(Wish::Window(workspace.id.clone()), cx)),
            );
        }
        more = more.child(
            Row::new("new-workspace")
                .start(icon(Icon::Plus).text_color(faint))
                .child("New workspace")
                .on_click(Self::act(Wish::Go(Target::Workspace(None)), cx)),
        );
        floating(Place::Below, menu.footer(more), Self::close_switcher(cx))
    }

    /// The look of the workspace, in place of the list. The band above shows each change.
    fn look_menu(&self, workspace: &Workspace, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let back = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.switcher = Switcher::List;
            cx.notify();
        });
        let look = self.draft.look_of(workspace);
        let now = sign::of(&Workspace { look: look.clone(), ..workspace.clone() });
        let (id, this) = (workspace.id.clone(), cx.weak_entity());
        let change: sign::Change = Rc::new(move |change, cx| {
            let _ = this.update(cx, |this, cx| {
                this.draft.change(&id, change, cx);
                cx.notify();
            });
        });
        let settings = Button::new("look-settings", "Name and repos")
            .small()
            .quiet()
            .after(Icon::ChevronRight)
            .on_click(Self::act(Wish::Go(Target::Settings(Section::Workspaces)), cx));
        let panel = look_panel(back, sign::controls(&workspace.id, &look, &now, &change, cx), settings, cx);
        floating(Place::Below, panel, Self::close_switcher(cx))
    }
}

impl Sidebar {
    /// The pages of the app. A count says what waits, and a key opens the page.
    fn pages(&self, cx: &App) -> Vec<NavRow> {
        let count = |count: usize, tone: SideTone| (count > 0).then(|| side_count(count, tone, cx));
        let counts = self.workspace.as_ref().map(|workspace| cx.replica().counts(workspace)).unwrap_or_default();
        let is_kept = |row: RowOf| cx.replica().is_pinned(&row);
        let on_ticket = matches!(&self.page, Page::Ticket(ticket) if !is_kept(RowOf::Ticket(ticket.clone())));
        let on_review = matches!(&self.page, Page::Review(pull) if !is_kept(RowOf::Review(pull.clone())));
        let page =
            |id: &'static str, icon: Icon, name: &'static str, on: bool| NavRow::new(id, icon, name).selected(on);
        let end = |row: NavRow, end: Option<Div>| match end {
            Some(end) => row.end(end),
            None => row,
        };
        vec![
            end(page("nav-work", Icon::Rows, "Work", self.page == Page::Work), count(counts.work, SideTone::Asks))
                .on_click(go::run(OpenWork)),
            page("nav-tickets", Icon::Ticket, "Tickets", self.page == Page::Tickets || on_ticket)
                .end(key_hint(keys::of::<OpenTickets>(cx), cx))
                .on_click(go::run(OpenTickets)),
            end(
                page("nav-reviews", Icon::Pull, "Reviews", self.page == Page::Reviews || on_review),
                count(counts.reviews, SideTone::Asks),
            )
            .on_click(go::run(OpenReviews)),
            end(
                page("nav-questions", Icon::Ask, "Questions", self.page == Page::Questions),
                count(counts.questions, SideTone::Asks),
            )
            .on_click(go::run(OpenQuestions)),
            end(
                page("nav-agents", Icon::Agents, "Agents", self.page == Page::Agents),
                count(counts.agents, SideTone::Works),
            )
            .on_click(go::run(OpenAgents)),
            page("nav-code", Icon::Folder, "Code", self.page == Page::Files)
                .end(key_hint(keys::of::<OpenCode>(cx), cx))
                .on_click(go::run(OpenCode)),
        ]
    }

    /// What the app says about itself, and its settings.
    fn foot(&self, cx: &App) -> Div {
        let replica = cx.replica();
        let count = |count: usize| side_count(count, SideTone::Plain, cx);
        let (cures, watched) = (replica.cures_waiting(), replica.settings.maintainer.as_ref().is_some_and(|m| m.on));
        let faults = replica.faults.values().filter(|fault| fault.state.is_open()).count();
        let (unset, asked) = (setup::not_ready(replica), setup::to_ask(replica).len());
        let faults = (watched || faults > 0 || self.page == Page::Faults).then(|| {
            NavRow::new("faults", Icon::Bug, "App errors")
                .narrow()
                .selected(self.page == Page::Faults)
                .when(faults > 0, |row| row.end(count(if cures > 0 { cures } else { faults })))
                .on_click(go::go(Target::Faults(None)))
        });
        let setup = (unset > 0).then(|| {
            NavRow::new("setup", Icon::Setup, "Setup")
                .narrow()
                .selected(self.page == Page::Setup)
                .end(count(if asked > 0 { asked } else { unset }))
                .on_click(go::go(Target::Setup))
        });
        let settings = Button::icon("settings", Icon::Tune, "Settings")
            .key(keys::of::<OpenSettings>(cx))
            .selected(matches!(self.page, Page::Settings(_)))
            .on_click(go::run(OpenSettings));
        side_foot([faults, setup].into_iter().flatten(), settings, cx)
    }

    /// Only the conversations that the user started, and what they keep.
    fn threads(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(workspace) = self.workspace.clone() else { return Vec::new() };
        let of = |cx: &App, group: ThreadGroup| -> Vec<RowOf> {
            let threads = cx.replica().threads_in(&workspace, group).into_iter();
            threads.filter(|thread| !thread.pinned).map(|thread| RowOf::Thread(thread.id.clone())).collect()
        };
        let pinned = cx.replica().pinned(&workspace);
        let (yours, working) = (of(cx, ThreadGroup::Yours), of(cx, ThreadGroup::Working));
        let mut recent = of(cx, ThreadGroup::Recent);
        let all = recent.len();
        recent.truncate(if self.older { OLDER } else { RECENT });
        let hidden = all - recent.len();
        let mut rows = self.group("Pinned", &pinned, cx);
        rows.extend(self.group("Your turn", &yours, cx));
        rows.extend(self.group("Working", &working, cx));
        rows.extend(self.group("Recent", &recent, cx));
        let more = match (self.older, hidden) {
            (false, 0) => None,
            (false, _) => Some(words::count(hidden, "older thread")),
            (true, _) if all <= RECENT => None,
            (true, 0) => Some("Hide the older ones".to_string()),
            (true, _) => Some(format!("Search {}", words::count(hidden, "older thread"))),
        };
        let searches = self.older && hidden > 0;
        rows.extend(more.map(|text| {
            let click = cx.listener(move |this, event: &ClickEvent, window, cx| {
                if searches {
                    return go::run(FindAll)(event, window, cx);
                }
                this.older = !this.older;
                cx.notify();
            });
            side_more("older", text, click, cx).into_any_element()
        }));
        rows
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.sidebar").entered();
        let top = div()
            .flex_none()
            .px(px(8.))
            .pt(px(10.))
            .child(
                div().pb(px(6.)).child(
                    NavRow::new("new", Icon::Plus, "New thread")
                        .framed()
                        .end(key_hint(keys::of::<NewThread>(cx), cx))
                        .on_click(go::run(NewThread)),
                ),
            )
            .child(
                div().pb(px(10.)).child(
                    NavRow::new("find", Icon::Search, "Search")
                        .outlined()
                        .end(key_hint(keys::of::<FindAll>(cx), cx))
                        .on_click(go::run(FindAll)),
                ),
            )
            .children(self.pages(cx));
        let threads = self.threads(cx);
        let grab = cx.listener(|_, _: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            cx.emit(Wish::Resize);
        });
        div()
            .id("sidebar")
            .relative()
            .col()
            .size_full()
            .child(self.band(cx))
            .child(top)
            .child(
                div()
                    .id("threads")
                    .test_support()
                    .col()
                    .flex_1()
                    .min_h_0()
                    .px(px(8.))
                    .pb(px(12.))
                    .overflow_y_scroll()
                    .children(threads),
            )
            .child(self.notices.clone())
            .child(self.foot(cx))
            .child(edge_grip("sidebar-grip", cx).right_0().w(px(4.)).on_mouse_down(MouseButton::Left, grab))
            .children(self.row_menu(cx))
    }
}
