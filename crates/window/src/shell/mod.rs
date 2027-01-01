//! The root of each window. It knows which page is open, and it does the actions that the views dispatch.

mod actions;
mod change;
mod draw;
mod elsewhere;
mod engine;
mod head;
mod leave;

use crate::{
    agents::AgentsPage,
    client::{Ask as _, News},
    faults::FaultsPage,
    go::*,
    notices::Notices,
    overlays::{AskView, Opened},
    panel::{Owner, Panel},
    questions::QuestionsPage,
    reviews::{ReviewPage, ReviewsPage, arrived},
    settings::SettingsPage,
    sidebar::{Sidebar, Wish},
    startup,
    thread::ThreadView,
    tickets::{StepsView, TicketView, TicketsPage},
    toasts::Toasts,
    todo::TodoPage,
    welcome::WelcomePage,
    work::WorkPage,
};
pub(crate) use change::BANNER;
pub use elsewhere::other_name;
pub use leave::leave;
use protocol::{Live, PullId, ShowTarget, ThreadId, TicketId, WorkspaceId, replica::Touch};
use std::time::{Duration, Instant};
use ui::{
    pixel::{Launch, ThemePoints},
    prelude::*,
};

/// The threads that keep their scroll and their draft when the user leaves them.
const PANES: usize = 8;
const HISTORY: usize = 50;
/// The share of the thread when the panel is open.
const SPLIT: f32 = 0.48;
/// The narrowest and the widest sidebar, with its edge.
const SIDEBAR_MIN: f32 = 236.;
const SIDEBAR_MAX: f32 = 420.;

/// The edge that the mouse drags.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Grip {
    Split,
    Sidebar,
}
const THREAD_MIN: f32 = 340.;
const PANEL_MIN: f32 = 420.;
pub const MIN_SIZE: Size<Pixels> = Size { width: px(960.), height: px(600.) };

/// Where the list of threads stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Beside,
    /// Above the page, in a window too narrow for the list, the thread and the panel.
    Over,
    Hidden,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    /// All the works of the workspace, by who acts next.
    Work,
    Thread(ThreadId),
    Tickets,
    Ticket(TicketId),
    Reviews,
    Review(PullId),
    Questions,
    Agents,
    /// The todos of all the workspaces.
    Todo,
    Settings(Section),
    Faults,
    /// The files of the workspace, without a thread.
    Files,
    /// Makes a workspace.
    Welcome,
}

/// What a page with a panel keeps.
struct Pane {
    page: Page,
    thread: Option<Entity<ThreadView>>,
    /// The panel is on the screen. It opens when the user opens a subject.
    open: bool,
    /// The left part shrinks to a rail and the panel takes the width.
    folded: bool,
    panel: Entity<Panel>,
    /// The subjects of the panel are in the top bar.
    _panel: Subscription,
}

pub struct Shell {
    workspace: Option<WorkspaceId>,
    page: Page,
    /// The page chosen before the first answer of the engine.
    asked: Option<Page>,
    back: Vec<Page>,
    /// The pages that the user left with the way back.
    ahead: Vec<Page>,
    panes: Vec<Pane>,
    sidebar: Entity<Sidebar>,
    works: Option<Entity<WorkPage>>,
    tickets: Option<Entity<TicketsPage>>,
    ticket: Option<Entity<TicketView>>,
    questions: Option<Entity<QuestionsPage>>,
    agents: Option<Entity<AgentsPage>>,
    todo: Option<Entity<TodoPage>>,
    reviews: Option<Entity<ReviewsPage>>,
    /// The pages of the pull requests. The last one is the one that the user opened last.
    pulls: Vec<Entity<ReviewPage>>,
    ask: Option<Entity<AskView>>,
    settings: Option<Entity<SettingsPage>>,
    faults: Option<Entity<FaultsPage>>,
    welcome: Option<Entity<WelcomePage>>,
    toasts: Entity<Toasts>,
    notices: Entity<Notices>,
    overlay: Option<Opened>,
    sidebar_open: bool,
    /// The window is too narrow for the list, the thread and the panel. The thread keeps its width, so the list goes.
    narrow: bool,
    /// In a narrow window, the user opened the list above the page.
    sidebar_over: bool,
    split: f32,
    /// The width of the sidebar with its edge.
    sidebar_px: f32,
    resizing: Option<Grip>,
    frames: bool,
    focus: FocusHandle,
    /// What gets the keyboard when the page opens.
    page_focus: FocusHandle,
    title: String,
    /// The owl that opens the app, until it is at its place.
    launch: Option<Entity<Launch>>,
    engine: engine::EngineNews,
    /// The last press of the mouse, until a key takes over.
    pressed: Option<(Point<Pixels>, Instant)>,
    /// The points of a new theme cover the window, and the theme changes next.
    turning: Option<(Task<()>, ThemePoints)>,
    /// The workspace that comes under the points.
    entering: Option<(WorkspaceId, Task<()>)>,
    /// The thread of the page is archived.
    archived: bool,
    _news: Subscription,
    _focus: Subscription,
}

/// Opens a window of the app. `page` is `None` for the first page of the workspace.
pub fn open_window(workspace: Option<WorkspaceId>, page: Option<Page>, cx: &mut App) {
    open_with(workspace, page, None, cx);
}

fn open_with(workspace: Option<WorkspaceId>, page: Option<Page>, overlay: Option<Overlay>, cx: &mut App) {
    let bounds = Bounds::centered(None, gpui_kit::size(px(1440.), px(900.)), cx);
    let edition = Edition::of(cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(MIN_SIZE),
        titlebar: Some(TitlebarOptions {
            title: Some(edition.product().into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(14.), px(15.))),
        }),
        window_decorations: Some(WindowDecorations::Client),
        app_owns_titlebar_drag: true,
        app_id: Some(::link::app_id(edition == Edition::Dev)),
        ..Default::default()
    };
    let window = gpui_kit::open_window(options, cx, |window, cx| {
        startup::mark(startup::Step::Surface);
        cx.client().update(cx, |client, cx| client.catch_up(cx));
        let shell = Shell::new(workspace, page, window, cx);
        if let Some(overlay) = overlay {
            shell.update(cx, |shell, cx| shell.open(&Open(overlay), window, cx));
        }
        startup::mark(startup::Step::Views);
        shell
    });
    cx.spawn(async move |_| {
        if let Err(error) = window.await {
            tracing::error!(code = "window.open", %error, "The window did not open");
        }
    })
    .detach();
}

impl Shell {
    pub fn new(workspace: Option<WorkspaceId>, page: Option<Page>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let workspace = workspace.or_else(|| last_workspace(cx));
            let notices = Notices::new(window, cx);
            let mut this = Self {
                page: Page::Work,
                asked: page.clone(),
                back: Vec::new(),
                ahead: Vec::new(),
                panes: Vec::new(),
                sidebar: Sidebar::new(workspace.clone(), notices.clone(), cx),
                works: None,
                tickets: None,
                ticket: None,
                questions: None,
                agents: None,
                todo: None,
                reviews: None,
                pulls: Vec::new(),
                ask: None,
                settings: None,
                faults: None,
                welcome: None,
                toasts: Toasts::new(window, cx),
                notices,
                overlay: None,
                sidebar_open: true,
                narrow: false,
                sidebar_over: false,
                split: SPLIT,
                sidebar_px: size::SIDEBAR,
                resizing: None,
                frames: false,
                focus: cx.focus_handle(),
                page_focus: cx.focus_handle(),
                title: String::new(),
                launch: change::launch(cx),
                engine: engine::EngineNews::default(),
                pressed: None,
                turning: None,
                entering: None,
                archived: false,
                _news: cx
                    .subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| this.hear(news, window, cx)),
                // A button that goes away with its click takes the keyboard with it.
                _focus: cx.on_focus_lost(window, Self::catch_focus),
                workspace,
            };
            // Before the first state, the window does not know if the user has a workspace.
            if page.is_some() || cx.client().read(cx).is_loaded() {
                let page = page.unwrap_or_else(|| this.first_page());
                this.show(page, window, cx);
                this.note_start(window, cx);
            }
            cx.client().update(cx, |client, _| client.count_window(true));
            cx.on_release(|_, cx| cx.client().update(cx, |client, _| client.count_window(false))).detach();
            let update = crate::update::entity(cx);
            cx.observe(&update, |_, _, cx| cx.notify()).detach();
            let sidebar = this.sidebar.clone();
            cx.subscribe_in(&sidebar, window, |this: &mut Self, _, wish: &Wish, window, cx| match wish {
                Wish::Go(target) => this.go(&Go(target.clone()), window, cx),
                Wish::Window(workspace) => open_window(Some(workspace.clone()), None, cx),
                Wish::Resize => this.resizing = Some(Grip::Sidebar),
            })
            .detach();
            cx.observe_window_activation(window, |_, _, cx| {
                let active = cx.active_window().is_some();
                cx.client().update(cx, |client, _| client.focus(active));
            })
            .detach();
            cx.observe_window_appearance(window, |this, window, cx| this.apply_look(true, window, cx)).detach();
            this.hear_engine(window, cx);
            let shell = cx.weak_entity();
            window.on_window_should_close(cx, move |window, cx| {
                shell.update(cx, |shell, cx| shell.may_close(window, cx)).unwrap_or(true)
            });
            this
        })
    }

    fn first_page(&self) -> Page {
        if self.workspace.is_some() { Page::Work } else { Page::Welcome }
    }

    /// Whether the user can go back, and forward.
    pub(crate) fn ways(&self) -> (bool, bool) {
        (!self.back.is_empty(), !self.ahead.is_empty())
    }

    pub(crate) fn workspace(&self) -> Option<&WorkspaceId> {
        self.workspace.as_ref()
    }

    pub(crate) fn page(&self) -> &Page {
        &self.page
    }

    pub(crate) fn side(&self) -> Side {
        match (self.narrow, self.sidebar_over, self.sidebar_open) {
            (true, true, _) => Side::Over,
            (false, _, true) => Side::Beside,
            _ => Side::Hidden,
        }
    }

    /// The list of threads, the thread and the panel need this width side by side.
    fn place_sidebar(&mut self, window: &Window) {
        let needed = size::SIDEBAR + THREAD_MIN + PANEL_MIN;
        self.narrow = self.panel_state() == Some(false) && f32::from(window.viewport_size().width) < needed;
        self.sidebar_over &= self.narrow;
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        if self.narrow {
            self.sidebar_over = !self.sidebar_over;
        } else {
            self.sidebar_open = !self.sidebar_open;
        }
        cx.notify();
    }

    pub(crate) fn has_panel(&self) -> bool {
        matches!(self.page, Page::Thread(_))
    }

    /// The panel of the page is open, and the left part is folded or not.
    fn panel_state(&self) -> Option<bool> {
        let pane = self.panes.iter().find(|pane| pane.page == self.page)?;
        pane.open.then_some(pane.folded)
    }

    fn is_archived(&self, cx: &App) -> bool {
        let Page::Thread(thread) = &self.page else { return false };
        cx.replica().threads.get(thread).is_some_and(|thread| thread.archived)
    }

    fn thread(&self, cx: &App) -> Option<ThreadId> {
        match &self.page {
            Page::Thread(thread) => Some(thread.clone()),
            Page::Review(pull) => cx.replica().pulls.get(pull)?.review.thread.clone(),
            Page::Ticket(_) => Some(self.steps(cx)?.read(cx).thread().read(cx).id().clone()),
            _ => None,
        }
    }

    /// The thread whose conversation is on the page of the agents.
    fn led(&self, cx: &App) -> Option<ThreadId> {
        self.agents.as_ref().filter(|_| self.page == Page::Agents)?.read(cx).thread(cx)
    }

    /// The steps of the open ticket, when Claude works on it.
    fn steps(&self, cx: &App) -> Option<Entity<StepsView>> {
        match &self.page {
            Page::Ticket(_) => self.ticket.as_ref()?.read(cx).steps().cloned(),
            _ => None,
        }
    }

    /// The page of the pull request on the screen.
    fn review(&self) -> Option<Entity<ReviewPage>> {
        matches!(self.page, Page::Review(_)).then(|| self.pulls.last().cloned())?
    }

    /// Opens the page of a pull request. It keeps its tab, its scroll and its draft while the user is elsewhere. A page
    /// with a draft never makes room for another one.
    fn open_review(&mut self, pull: &PullId, window: &mut Window, cx: &mut Context<Self>) -> Entity<ReviewPage> {
        let page = match self.pulls.iter().position(|page| page.read(cx).id() == pull) {
            Some(at) => self.pulls.remove(at),
            None => ReviewPage::new(pull.clone(), window, cx),
        };
        if self.pulls.len() >= PANES
            && let Some(at) = self.pulls.iter().position(|page| !page.read(cx).is_written(cx))
        {
            self.pulls.remove(at);
        }
        self.pulls.push(page.clone());
        page
    }

    fn pull(&self, cx: &App) -> Option<PullId> {
        match &self.page {
            Page::Review(pull) => Some(pull.clone()),
            Page::Thread(thread) => cx.replica().threads.get(thread)?.pulls().next().cloned(),
            _ => None,
        }
    }

    /// The first page has its content when the state is here, and a thread when its messages are here too.
    fn note_start(&self, window: &Window, cx: &App) {
        let is_here = match &self.page {
            Page::Thread(thread) => cx.replica().open.contains_key(thread),
            _ => true,
        };
        if is_here {
            startup::content(window);
        }
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(news, News::Loaded | News::Touch(Touch::Thread(_))) {
            self.hear_state(news, window, cx);
            return self.note_start(window, cx);
        }
        self.hear_state(news, window, cx);
    }

    fn hear_state(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Loaded => {
                if self.workspace.is_none() {
                    self.workspace = last_workspace(cx);
                    if self.workspace.is_some() {
                        let page = self.asked.take().unwrap_or_else(|| self.first_page());
                        self.set_workspace(self.workspace.clone(), page, window, cx);
                    } else if self.page == Page::Work && self.works.is_none() {
                        self.show(Page::Welcome, window, cx);
                    }
                }
                self.apply_look(false, window, cx);
                self.count_cut_tasks(window, cx);
                cx.notify();
            }
            News::Touch(Touch::Shell) => {
                self.leave_gone_workspace(window, cx);
                // The user can open an archived thread and read it. Only a thread that leaves now closes its page.
                let is_archived = self.is_archived(cx);
                let was_archived = std::mem::replace(&mut self.archived, is_archived);
                let is_gone = matches!(&self.page, Page::Thread(thread) if !cx.replica().threads.contains_key(thread));
                if is_gone && !cx.replica().threads.is_empty() || is_archived && !was_archived {
                    self.show(Page::Work, window, cx);
                }
                self.apply_look(true, window, cx);
                cx.notify();
            }
            News::Touch(Touch::Pull(pull)) if self.page == Page::Review(pull.clone()) => cx.notify(),
            News::Live(live) => {
                if matches!(**live, Live::ShowTodos) {
                    if cx.windows().first() == Some(&window.window_handle()) {
                        window.activate_window();
                        self.go(&Go(Target::Todo(None)), window, cx);
                    }
                    return;
                }
                let Live::Show { thread, target } = &**live else { return };
                let is_mine = self.thread(cx).as_ref() == Some(thread);
                let target = match target.clone() {
                    // All the windows hear the click on the notification. One of them answers.
                    ShowTarget::Fault { fault } => {
                        if cx.windows().first() == Some(&window.window_handle()) {
                            window.activate_window();
                            self.go(&Go(Target::Faults(Some(fault))), window, cx);
                        }
                        return;
                    }
                    ShowTarget::Thread => {
                        if cx.windows().first() == Some(&window.window_handle()) {
                            window.activate_window();
                            self.go(&Go(Target::Thread(thread.clone())), window, cx);
                        }
                        return;
                    }
                    ShowTarget::File { repo, path, line, .. } => Target::File { repo, path, line: Some(line) },
                    ShowTarget::Pull { pull, path, line } => Target::Pull { pull, path, line },
                };
                if is_mine {
                    self.show_in_panel(target, false, window, cx);
                }
            }
            News::Connection => {
                self.hear_engine(window, cx);
                cx.notify();
            }
            _ => {}
        }
    }

    /// With `in_view`, the user sees a new theme come.
    fn apply_look(&mut self, in_view: bool, window: &mut Window, cx: &mut Context<Self>) {
        let settings = &cx.replica().settings;
        let dark = match settings.theme {
            protocol::ThemeChoice::Dark => true,
            protocol::ThemeChoice::Light => false,
            protocol::ThemeChoice::System => {
                matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark)
            }
        };
        let old = ui::Design::global(cx).look;
        let colors = if dark { &settings.colors.dark } else { &settings.colors.light };
        let color = |text: &Option<String>| text.as_deref().and_then(ui::parse_color);
        let look = Look {
            dark,
            contrast: settings.contrast,
            text: settings.text_size,
            fonts: ui::Fonts::named(settings.fonts.text.as_deref(), settings.fonts.code.as_deref()),
            base: color(&colors.base),
            accent: color(&colors.accent),
            ..old
        };
        // The user took the other theme and came back before it changed.
        if in_view
            && look.dark == old.dark
            && let Some((_, points)) = self.turning.take()
        {
            points.take_back();
        }
        if look != old {
            if in_view && look.dark != old.dark && !motion::is_still(cx) && !self.is_launching() {
                if self.turning.is_none() {
                    self.turn_theme(&look, window, cx);
                }
                return;
            }
            look.apply(cx);
            cx.refresh_windows();
        }
    }

    /// The user deleted the workspace of this window. The last one that they opened takes its place.
    fn leave_gone_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_known = |id: &WorkspaceId| cx.replica().workspaces.contains_key(id);
        if self.workspace.as_ref().is_none_or(is_known) {
            return;
        }
        self.workspace = last_workspace(cx);
        let page = if matches!(self.page, Page::Settings(_)) { self.page.clone() } else { self.first_page() };
        self.set_workspace(self.workspace.clone(), page, window, cx);
    }

    fn set_workspace(
        &mut self,
        workspace: Option<WorkspaceId>,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.workspace.clone_from(&workspace);
        self.sidebar.update(cx, |sidebar, cx| sidebar.set_workspace(workspace, cx));
        self.ask = None;
        self.works = None;
        self.tickets = None;
        self.ticket = None;
        self.questions = None;
        self.agents = None;
        self.back.clear();
        self.ahead.clear();
        self.panes.clear();
        self.show(page, window, cx);
    }

    /// Opens a page. The way back leads to the one that it replaces.
    fn show(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != page {
            self.back.push(self.page.clone());
            if self.back.len() > HISTORY {
                self.back.remove(0);
            }
            self.ahead.clear();
        }
        self.turn_to(page, window, cx);
    }

    /// Puts a page on the screen and gives it the keyboard.
    fn turn_to(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_over = false;
        let left = std::mem::replace(&mut self.page, page.clone());
        self.archived = self.is_archived(cx);
        for page in [&left, &page] {
            if let Page::Review(pull) = page {
                arrived::seen(pull, cx);
            }
        }
        if let Some(agents) = self.agents.as_ref().filter(|_| page != Page::Agents) {
            agents.update(cx, |agents, cx| agents.rest(cx));
        }
        if let Some(faults) = self.faults.as_ref().filter(|_| page != Page::Faults) {
            faults.update(cx, |faults, cx| faults.show(false, cx));
        }
        if let Some(tickets) = self.tickets.as_ref().filter(|_| page != Page::Tickets) {
            tickets.update(cx, |tickets, _| tickets.rest());
        }
        if let Some(todo) = self.todo.clone().filter(|_| page != Page::Todo) {
            todo.update(cx, |todo, cx| todo.rest(window, cx));
        }
        self.close_overlay(window, cx);
        let talks = matches!(page, Page::Thread(_) | Page::Review(_) | Page::Ticket(_) | Page::Agents);
        self.toasts.update(cx, |toasts, _| toasts.talks = talks);
        let workspace = self.workspace.clone();
        let focus = match &page {
            Page::Work => self.works.get_or_insert_with(|| WorkPage::new(workspace, window, cx)).focus_handle(cx),
            Page::Tickets => {
                self.tickets.get_or_insert_with(|| TicketsPage::new(workspace, window, cx)).focus_handle(cx)
            }
            Page::Ticket(ticket) => match &self.ticket {
                Some(view) if view.read(cx).id() == ticket => view.focus_handle(cx),
                _ => self.ticket.insert(TicketView::new(ticket.clone(), workspace, window, cx)).focus_handle(cx),
            },
            Page::Questions => {
                self.questions.get_or_insert_with(|| QuestionsPage::new(workspace, window, cx)).focus_handle(cx)
            }
            Page::Agents => self.agents.get_or_insert_with(|| AgentsPage::new(workspace, window, cx)).focus_handle(cx),
            Page::Todo => {
                let todo = self.todo.get_or_insert_with(|| TodoPage::new(window, cx));
                todo.update(cx, |todo, cx| todo.arrive(workspace, window, cx));
                todo.focus_handle(cx)
            }
            Page::Thread(_) | Page::Files => {
                let pane = self.pane(window, cx);
                match &pane.thread {
                    Some(thread) => thread.focus_handle(cx),
                    None => pane.panel.focus_handle(cx),
                }
            }
            Page::Review(pull) => self.open_review(pull, window, cx).focus_handle(cx),
            Page::Reviews => self.reviews.get_or_insert_with(|| ReviewsPage::new(window, cx)).focus_handle(cx),
            Page::Settings(section) => {
                let settings = self.settings.get_or_insert_with(|| SettingsPage::new(window, cx));
                settings.update(cx, |settings, cx| {
                    settings.set_workspace(workspace, window, cx);
                    settings.show(*section, window, cx);
                });
                settings.focus_handle(cx)
            }
            Page::Faults => {
                let faults = self.faults.get_or_insert_with(|| FaultsPage::new(window, cx));
                faults.update(cx, |faults, cx| faults.show(true, cx));
                faults.focus_handle(cx)
            }
            Page::Welcome => self.welcome.insert(WelcomePage::new(window, cx)).focus_handle(cx),
        };
        focus.focus(window, cx);
        self.page_focus = focus;
        self.sidebar.update(cx, |sidebar, cx| sidebar.select(&page, cx));
        let thread = self.thread(cx);
        self.notices.update(cx, |notices, cx| notices.set_page(thread, page == Page::Questions, cx));
        cx.notify();
    }

    /// The pane of the open page. The one that the user did not open for the longest time goes.
    fn pane(&mut self, window: &mut Window, cx: &mut Context<Self>) -> &mut Pane {
        let at = match self.panes.iter().position(|pane| pane.page == self.page) {
            Some(at) => at,
            None => {
                let pane = self.make_pane(window, cx);
                if self.panes.len() >= PANES {
                    self.panes.remove(0);
                }
                self.panes.push(pane);
                self.panes.len() - 1
            }
        };
        let last = self.panes.len() - 1;
        self.panes[at..].rotate_left(1);
        &mut self.panes[last]
    }

    fn make_pane(&self, window: &mut Window, cx: &mut Context<Self>) -> Pane {
        let thread = self.thread(cx).map(|thread| ThreadView::new(thread, window, cx));
        let owner = match &self.page {
            Page::Thread(thread) => Owner::Thread(thread.clone()),
            _ => Owner::Workspace(self.workspace.clone()),
        };
        let panel = Panel::new(owner, window, cx);
        let observe = cx.observe(&panel, |_, _, cx| cx.notify());
        Pane { page: self.page.clone(), thread, open: false, folded: false, panel, _panel: observe }
    }
}

fn last_workspace(cx: &App) -> Option<WorkspaceId> {
    cx.replica().last_workspace().map(|workspace| workspace.id.clone())
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The time before a notification that asks nothing goes.
pub(crate) const NOTICE: Duration = Duration::from_secs(6);
