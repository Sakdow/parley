//! The root of each window. It knows which page is open, and it does the actions that the views dispatch.

mod actions;
mod draw;
mod elsewhere;
mod leave;

use crate::{
    client::{Ask as _, News},
    faults::FaultsPage,
    go::*,
    new_thread::NewThreadPage,
    overlays::Opened,
    panel::{Owner, Panel},
    reviews::{Overview, ReviewsPage},
    settings::SettingsPage,
    setup::{self, SetupPage},
    sidebar::{Sidebar, Wish},
    startup,
    thread::ThreadView,
    toasts::Toasts,
    welcome::WelcomePage,
};
pub use elsewhere::other_name;
pub use leave::leave;
use protocol::{Live, PullId, ShowTarget, ThreadId, WorkspaceId, replica::Touch};
use std::time::Duration;
use ui::prelude::*;

/// The threads that keep their scroll and their draft when the user leaves them.
const PANES: usize = 8;
const HISTORY: usize = 50;
/// The share of the thread when the panel is open.
const SPLIT: f32 = 0.351;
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
    Thread(ThreadId),
    Reviews,
    Review(PullId),
    New,
    Settings(Section),
    Faults,
    /// What the app needs on this computer.
    Setup,
    /// The files of the workspace, without a thread.
    Files,
    /// Makes a workspace.
    Welcome,
}

/// What a page with a panel keeps.
struct Pane {
    page: Page,
    thread: Option<Entity<ThreadView>>,
    /// A review that has no conversation yet shows its pull request on the left.
    overview: Option<Entity<Overview>>,
    /// The panel is on the screen. It opens when the user opens a subject, and a review opens with its pull request.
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
    panes: Vec<Pane>,
    sidebar: Entity<Sidebar>,
    reviews: Option<Entity<ReviewsPage>>,
    new: Option<Entity<NewThreadPage>>,
    settings: Option<Entity<SettingsPage>>,
    faults: Option<Entity<FaultsPage>>,
    setup: Option<Entity<SetupPage>>,
    welcome: Option<Entity<WelcomePage>>,
    toasts: Entity<Toasts>,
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
    _news: Subscription,
    _focus: Subscription,
}

/// Opens a window of the app. `page` is `None` for the last thread of the workspace.
pub fn open_window(workspace: Option<WorkspaceId>, page: Option<Page>, cx: &mut App) {
    let bounds = Bounds::centered(None, gpui_kit::size(px(1440.), px(900.)), cx);
    let edition = Edition::of(cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(MIN_SIZE),
        titlebar: Some(TitlebarOptions {
            title: Some(edition.product().into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(14.), px(13.))),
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
            let mut this = Self {
                page: Page::New,
                asked: page.clone(),
                back: Vec::new(),
                panes: Vec::new(),
                sidebar: Sidebar::new(workspace.clone(), cx),
                reviews: None,
                new: None,
                settings: None,
                faults: None,
                setup: None,
                welcome: None,
                toasts: Toasts::new(window, cx),
                overlay: None,
                sidebar_open: true,
                narrow: false,
                sidebar_over: false,
                split: SPLIT,
                sidebar_px: size::SIDEBAR + 8.,
                resizing: None,
                frames: false,
                focus: cx.focus_handle(),
                page_focus: cx.focus_handle(),
                title: String::new(),
                _news: cx
                    .subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| this.hear(news, window, cx)),
                // A button that goes away with its click takes the keyboard with it.
                _focus: cx.on_focus_lost(window, |this: &mut Self, window, cx| {
                    if this.overlay.is_none() {
                        this.page_focus.focus(window, cx);
                    }
                }),
                workspace,
            };
            // Before the first state, the window does not know if the user has a workspace.
            if page.is_some() || cx.client().read(cx).is_loaded() {
                let page = page.unwrap_or_else(|| this.first_page(cx));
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
            let shell = cx.weak_entity();
            window.on_window_should_close(cx, move |window, cx| {
                shell.update(cx, |shell, cx| shell.may_close(window, cx)).unwrap_or(true)
            });
            this
        })
    }

    fn first_page(&self, cx: &App) -> Page {
        let Some(workspace) = &self.workspace else { return Page::Welcome };
        cx.replica().latest_thread(workspace).map_or(Page::New, |thread| Page::Thread(thread.id.clone()))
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
        let needed = size::SIDEBAR + 8. + THREAD_MIN + PANEL_MIN;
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
        matches!(self.page, Page::Thread(_) | Page::Review(_))
    }

    /// The panel of the page is open, and the left part is folded or not.
    fn panel_state(&self) -> Option<bool> {
        let pane = self.panes.iter().find(|pane| pane.page == self.page)?;
        pane.open.then_some(pane.folded)
    }

    fn thread(&self, cx: &App) -> Option<ThreadId> {
        match &self.page {
            Page::Thread(thread) => Some(thread.clone()),
            Page::Review(pull) => cx.replica().pulls.get(pull)?.review.thread.clone(),
            _ => None,
        }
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
                        let page = self.asked.take().unwrap_or_else(|| self.first_page(cx));
                        self.set_workspace(self.workspace.clone(), page, window, cx);
                    } else if self.page == Page::New && self.new.is_none() {
                        self.show(Page::Welcome, window, cx);
                    }
                }
                if let Page::Review(pull) = self.page.clone() {
                    self.start_conversation(&pull, window, cx);
                }
                self.apply_look(window, cx);
                cx.notify();
            }
            News::Touch(Touch::Shell) => {
                if let Page::Thread(thread) = &self.page
                    && cx.replica().threads.get(thread).is_none_or(|thread| thread.archived)
                    && !cx.replica().threads.is_empty()
                {
                    self.show(Page::New, window, cx);
                }
                self.apply_look(window, cx);
                cx.notify();
            }
            News::Touch(Touch::Pull(pull)) if self.page == Page::Review(pull.clone()) => {
                self.start_conversation(pull, window, cx);
                cx.notify();
            }
            News::Live(live) => {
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
            News::Connection => cx.notify(),
            _ => {}
        }
    }

    /// A review gets its conversation when its first pass starts, and a new one when a pass starts from scratch.
    fn start_conversation(&mut self, pull: &PullId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = cx.replica().pulls.get(pull).and_then(|pull| pull.review.thread.clone()) else { return };
        let page = Page::Review(pull.clone());
        if let Some(pane) = self.panes.iter_mut().find(|pane| pane.page == page)
            && pane.thread.as_ref().is_none_or(|view| view.read(cx).id() != &thread)
        {
            let view = ThreadView::new(thread, window, cx);
            view.focus_handle(cx).focus(window, cx);
            pane.thread = Some(view);
            pane.overview = None;
            pane.open = true;
        }
    }

    fn apply_look(&self, window: &mut Window, cx: &mut Context<Self>) {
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
        if look != old {
            look.apply(cx);
            cx.refresh_windows();
        }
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
        self.new = None;
        self.back.clear();
        self.panes.retain(|pane| matches!(pane.page, Page::Review(_)));
        self.show(page, window, cx);
    }

    /// Opens a page and gives it the keyboard.
    fn show(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_over = false;
        let old = std::mem::replace(&mut self.page, page.clone());
        if old != page {
            self.back.push(old);
            if self.back.len() > HISTORY {
                self.back.remove(0);
            }
        }
        self.close_overlay(window, cx);
        let focus = match &page {
            Page::Thread(_) | Page::Review(_) | Page::Files => {
                let pane = self.pane(window, cx);
                match (&pane.thread, &pane.overview) {
                    (Some(thread), _) => thread.focus_handle(cx),
                    (None, Some(overview)) => overview.focus_handle(cx),
                    (None, None) => pane.panel.focus_handle(cx),
                }
            }
            Page::Reviews => self.reviews.get_or_insert_with(|| ReviewsPage::new(window, cx)).focus_handle(cx),
            Page::New => {
                let workspace = self.workspace.clone();
                self.new.get_or_insert_with(|| NewThreadPage::new(workspace, window, cx)).focus_handle(cx)
            }
            Page::Settings(section) => {
                let settings = self.settings.get_or_insert_with(|| SettingsPage::new(window, cx));
                settings.update(cx, |settings, cx| settings.show(*section, window, cx));
                settings.focus_handle(cx)
            }
            Page::Faults => self.faults.get_or_insert_with(|| FaultsPage::new(window, cx)).focus_handle(cx),
            Page::Setup => {
                let setup = self.setup.get_or_insert_with(|| SetupPage::new(window, cx));
                setup.update(cx, SetupPage::check);
                setup.focus_handle(cx)
            }
            Page::Welcome => self.welcome.insert(WelcomePage::new(window, cx)).focus_handle(cx),
        };
        focus.focus(window, cx);
        self.page_focus = focus;
        self.sidebar.update(cx, |sidebar, cx| sidebar.select(&page, cx));
        let thread = self.thread(cx);
        self.toasts.update(cx, |toasts, cx| toasts.set_thread(thread, cx));
        if page == Page::Setup {
            setup::seen(cx);
            self.toasts.update(cx, Toasts::setup_seen);
        }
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
            Page::Review(pull) => Owner::Pull(pull.clone()),
            _ => Owner::Workspace(self.workspace.clone()),
        };
        let overview = match &self.page {
            Page::Review(pull) if thread.is_none() => Some(Overview::new(pull.clone(), window, cx)),
            _ => None,
        };
        let panel = Panel::new(owner, window, cx);
        // The overview of a review already shows the information, so its panel opens on the diff.
        if let (Some(_), Page::Review(pull)) = (&overview, &self.page) {
            let diff = Target::Pull { pull: pull.clone(), path: None, line: None };
            panel.update(cx, |panel, cx| panel.show(diff, false, window, cx));
        }
        let open = matches!(self.page, Page::Review(_)) && overview.is_none();
        let observe = cx.observe(&panel, |_, _, cx| cx.notify());
        Pane { page: self.page.clone(), thread, overview, open, folded: false, panel, _panel: observe }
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
