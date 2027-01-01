//! The pages of the app, then the conversations that the user started, grouped by who must act.

mod leaves;
mod side;

pub use side::waits_for;

use crate::{
    client::{Ask as _, Connection, News},
    go::{
        self, FindAll, NewThread, OpenAgents, OpenCode, OpenQuestions, OpenReviews, OpenSettings, OpenTickets,
        OpenTodo, OpenWork, Section, Target,
    },
    keys,
    notices::Notices,
    setup,
    shell::Page,
    sign, todo, words,
};
use gpui_kit::component::input::{InputEvent, InputState};
use leaves::Leaves;
use protocol::{
    Command, RowOf, ThreadId, Workspace, WorkspaceId,
    replica::{ThreadGroup, Touch},
};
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
}

impl EventEmitter<Wish> for Sidebar {}

pub struct Sidebar {
    workspace: Option<WorkspaceId>,
    page: Page,
    switcher: Switcher,
    menu: Option<(RowOf, Point<Pixels>)>,
    /// The user asked for the older threads.
    older: bool,
    renaming: Option<(ThreadId, Entity<InputState>, Subscription)>,
    leaves: Leaves,
    scroll: ScrollHandle,
    notices: Entity<Notices>,
    _news: Subscription,
    _clock: Task<()>,
}

impl Sidebar {
    pub fn new(workspace: Option<WorkspaceId>, notices: Entity<Notices>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let mut this = Self {
                workspace,
                page: Page::Work,
                switcher: Switcher::Closed,
                menu: None,
                older: false,
                renaming: None,
                leaves: Leaves::default(),
                scroll: ScrollHandle::new(),
                notices,
                _news: cx.subscribe(&client, |this: &mut Self, _, news: &News, cx| {
                    let is_about = |touch: &Touch| {
                        matches!(touch, Touch::Shell | Touch::Pull(_) | Touch::Ticket(_) | Touch::Work(_) | Touch::Todo)
                    };
                    match news {
                        News::Loaded => this.follow_archive(true, cx),
                        News::Touch(Touch::Shell) => this.follow_archive(false, cx),
                        _ => {}
                    }
                    match news {
                        News::Touch(touch) if is_about(touch) => cx.notify(),
                        News::Loaded | News::Connection => cx.notify(),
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
            };
            this.follow_archive(true, cx);
            this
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

    /// Adds the rows of a group under its name, with the ones that leave it. An empty group shows nothing.
    fn group(
        &mut self,
        title: &'static str,
        rows: &[RowOf],
        lines: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leaves.place(title, rows);
        let mut leaving = self.leaves.leaving(title).into_iter().peekable();
        if rows.is_empty() && leaving.peek().is_none() {
            return;
        }
        lines.push(match self.leaves.alone(rows) {
            Some(way) => side_title_moves(title, way, cx),
            None => side_title(title, cx).into_any_element(),
        });
        let mut at = 0;
        for row in rows {
            while let Some((_, gone)) = leaving.next_if(|(place, _)| *place <= at) {
                lines.extend(self.leaving_row(&gone, window, cx));
                at += 1;
            }
            let (arrives, is_first) = self.leaves.arrives(row);
            if is_first {
                self.scroll.scroll_to_item(lines.len());
            }
            lines.extend(self.row(row, arrives, window, cx));
            at += 1;
        }
        lines.extend(leaving.filter_map(|(_, gone)| self.leaving_row(&gone, window, cx)));
    }

    fn row(&self, of: &RowOf, arrives: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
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
            .by_claude(matches!(of, RowOf::Thread(id) if cx.replica().threads.get(id).is_some_and(|one| !one.named)))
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
        let row = row.when_some(said.detail, SideRow::detail).when_some(said.age, SideRow::age);
        Some(if arrives { side_moves(row, SideWay::Arrives, window, cx) } else { row.into_any_element() })
    }

    fn rename(&mut self, thread: ThreadId, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let title = cx.replica().threads.get(&thread).map(|thread| thread.title.clone()).unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(title.clone()));
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let subscription = cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, window, cx| {
            let leaves = matches!(event, InputEvent::Blur) && window.is_window_active();
            if !leaves && !matches!(event, InputEvent::PressEnter { .. }) {
                return;
            }
            let Some((thread, ..)) = this.renaming.take() else { return };
            let new = input.read(cx).value().trim().to_string();
            // Claude can name the thread while the field is open, and the user typed nothing.
            if !new.is_empty() && new != title {
                cx.command(Command::Rename { thread, title: new });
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
        let Some((workspace, shown)) = sign::here(self.workspace.as_ref(), cx) else {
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
        };
        let band = Band::new("workspace", &shown)
            .detail(words::count(workspace.repos.len(), "repo"))
            .life(BannerLife {
                moves: cx.replica().works_in(&workspace.id),
                lost: cx.client().read(cx).connection == Connection::Lost,
            })
            .open(open)
            .on_click(toggle);
        let place = ui::pixel::spot(crate::shell::BANNER);
        div().relative().child(band).child(place).children(menu).into_any_element()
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
        let mut menu = Menu::new("workspaces").width(250.).title("In this window");
        for workspace in &workspaces {
            menu = menu
                .item(workspace.name.clone(), Self::act(Wish::Go(Target::Workspace(Some(workspace.id.clone()))), cx))
                .lead(Emblem::new(&sign::of(workspace)))
                .detail(words::count(workspace.repos.len(), "repo"))
                .here(Some(&workspace.id) == self.workspace.as_ref());
        }
        for (at, workspace) in workspaces.iter().filter(|w| Some(&w.id) != self.workspace.as_ref()).enumerate() {
            menu = menu
                .item(
                    format!("{} in another window", workspace.name),
                    Self::act(Wish::Window(workspace.id.clone()), cx),
                )
                .icon(Icon::Window);
            menu = if at == 0 { menu.apart() } else { menu };
        }
        let faint = cx.colors().text_faint;
        let change = Self::act(Wish::Go(Target::Settings(Section::Workspaces)), cx);
        let more = div().col().when(self.workspace.is_some(), |more| {
            more.child(
                Row::new("change-look").start(icon(Icon::Edit).text_color(faint)).child("Change look").on_click(change),
            )
        });
        let more = more.child(
            Row::new("new-workspace")
                .start(icon(Icon::Plus).text_color(faint))
                .child("New workspace")
                .on_click(Self::act(Wish::Go(Target::Workspace(None)), cx)),
        );
        floating(Place::BelowInset, menu.footer(more), Self::close_switcher(cx))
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

    /// The todos of the user, what the app says about itself, and its settings.
    fn foot(&self, cx: &App) -> Div {
        let replica = cx.replica();
        let count = |count: usize| side_count(count, SideTone::Plain, cx);
        let (cures, watched) = (replica.cures_waiting(), replica.settings.maintainer.as_ref().is_some_and(|m| m.on));
        let faults = replica.faults.values().filter(|fault| fault.state.is_open()).count();
        let (due, open) = todo::counts(cx);
        let todos = NavRow::new("nav-todo", Icon::Todo, "Todo")
            .narrow()
            .tip(format!("Todo  {}", keys::of::<OpenTodo>(cx)))
            .selected(self.page == Page::Todo)
            .when_some(side_due(due, open, cx), NavRow::end)
            .on_click(go::run(OpenTodo));
        let faults = (watched || faults > 0 || self.page == Page::Faults).then(|| {
            NavRow::new("faults", Icon::Bug, "App errors")
                .bare()
                .selected(self.page == Page::Faults)
                .when(faults > 0, |row| row.end(count(if cures > 0 { cures } else { faults })))
                .on_click(go::go(Target::Faults(None)))
        });
        let missing = setup::to_ask(replica).len();
        let settings = Button::icon("settings", Icon::Tune, "Settings")
            .key(keys::of::<OpenSettings>(cx))
            .when(missing > 0, |button| button.tip(format!("{} missing in Setup", words::count(missing, "part"))))
            .selected(matches!(self.page, Page::Settings(_)))
            .on_click(go::run(OpenSettings));
        side_foot(std::iter::once(todos).chain(faults), settings, missing > 0, cx)
    }

    /// Only the conversations that the user started, and what they keep.
    fn threads(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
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
        let mut rows = Vec::new();
        for (title, group) in [("Pinned", pinned), ("Your turn", yours), ("Working", working), ("Recent", recent)] {
            self.group(title, &group, &mut rows, window, cx);
        }
        let fold = match self.older {
            false => (hidden > 0).then(|| words::count(hidden, "older thread")),
            true => (all > RECENT).then(|| "Hide the older ones".to_string()),
        };
        if self.older && hidden > 0 {
            let text = format!("Search {}", words::count(hidden, "older thread"));
            rows.push(side_more("find-older", text, go::run(FindAll), cx).into_any_element());
        }
        rows.extend(fold.map(|text| {
            let click = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.older = !this.older;
                cx.notify();
            });
            side_more("older", text, click, cx).into_any_element()
        }));
        rows
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        let threads = self.threads(window, cx);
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
                    .track_scroll(&self.scroll)
                    .children(threads),
            )
            .child(self.notices.clone())
            .child(self.foot(cx))
            .child(edge_grip("sidebar-grip", cx).right_0().w(px(4.)).on_mouse_down(MouseButton::Left, grab))
            .children(self.row_menu(cx))
    }
}
