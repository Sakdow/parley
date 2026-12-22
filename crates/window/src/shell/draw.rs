//! What the shell draws: the top bar, the sidebar, the page and what is above it.

use super::{Page, Shell, Side, THREAD_MIN, open_window};
use crate::{client::Ask as _, go::*, keys, startup, top_bar, words};
use gpui_kit::TestSupportExt as _;
use protocol::ThreadStatus;
use std::time::Instant;
use ui::prelude::*;

const RAIL: f32 = 44.;

impl Shell {
    pub(super) fn sidebar_width(&self) -> f32 {
        if self.side() == Side::Beside { size::SIDEBAR + 8. } else { 0. }
    }

    /// The list of threads above the page. A click beside it closes it.
    fn sidebar_over(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.sidebar_over = false;
            cx.stop_propagation();
            cx.notify();
        });
        let width = StyleRefinement::default().w(px(size::SIDEBAR + 8.)).h_full().flex_none();
        div()
            .id("sidebar-over")
            .test_support()
            .absolute()
            .top(px(size::TOP_BAR))
            .left_0()
            .right_0()
            .bottom_0()
            .occlude()
            .bg(c.veil())
            .on_mouse_down(MouseButton::Left, close)
            .child(
                div()
                    .h_full()
                    .w(px(size::SIDEBAR + 8.))
                    .bg(c.window)
                    .border_r_1()
                    .border_color(c.line)
                    .shadow_lg()
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(AnyView::from(self.sidebar.clone()).cached(width)),
            )
    }

    fn content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let full = || StyleRefinement::default().size_full();
        let view = match &self.page {
            Page::Thread(_) | Page::Review(_) => return self.work(window, cx),
            Page::Files => Some(self.pane(window, cx).panel.clone().into()),
            Page::Reviews => self.reviews.clone().map(AnyView::from),
            Page::New => self.new.clone().map(AnyView::from),
            Page::Settings(_) => self.settings.clone().map(AnyView::from),
            Page::Faults => self.faults.clone().map(AnyView::from),
            Page::Setup => self.setup.clone().map(AnyView::from),
            Page::Welcome => self.welcome.clone().map(AnyView::from),
        };
        div().size_full().children(view.map(|view| view.cached(full()))).into_any_element()
    }

    /// The conversation on the left, its subjects on the right.
    fn work(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let split = self.split;
        let status = self.thread(cx).and_then(|thread| cx.replica().threads.get(&thread).map(|t| t.status.clone()));
        let pane = self.pane(window, cx);
        let open = pane.open;
        let left: AnyView = match (&pane.thread, &pane.overview) {
            (Some(thread), _) => thread.clone().into(),
            (None, Some(overview)) => overview.clone().into(),
            (None, None) => return div().into_any_element(),
        };
        let panel = pane.panel.clone();
        let full = || StyleRefinement::default().size_full();
        if open && pane.folded {
            let panel =
                div().fill().h_full().border_l_1().border_color(c.line).child(AnyView::from(panel).cached(full()));
            return div().flex().size_full().child(rail(status, cx)).child(panel).into_any_element();
        }
        let left = div().flex_1().min_h_0().child(left.cached(full()));
        let grip = div()
            .id("grip")
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(-3.))
            .w(px(6.))
            .cursor_col_resize()
            .hover(move |s| s.bg(c.line_strong))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.resizing = true;
                    window.prevent_default();
                    cx.stop_propagation();
                }),
            );
        div()
            .flex()
            .size_full()
            .child(
                div()
                    .col()
                    .h_full()
                    .min_w(px(THREAD_MIN))
                    .when_else(open, |el| el.flex_none().w(relative(split)), |el| el.flex_1())
                    .child(left),
            )
            .when(open, |el| {
                el.child(
                    div()
                        .relative()
                        .fill()
                        .h_full()
                        .border_l_1()
                        .border_color(c.line)
                        .child(AnyView::from(panel).cached(full()))
                        .child(grip),
                )
            })
            .into_any_element()
    }

    /// What is above the page. A click outside closes it.
    fn overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let opened = self.overlay.as_ref()?;
        let c = *cx.colors();
        let left = self.sidebar_width();
        let place = div().absolute();
        let (place, dim) = match &opened.overlay {
            Overlay::Limits => (place.left(px(8.)).top(px(size::TOP_BAR)), false),
            // The right edge bounds a dialog that is wider than a narrow window.
            Overlay::Tray | Overlay::Launch(_) => (place.left(px(left + 24.)).right(px(16.)).bottom(px(46.)), false),
            Overlay::Deliver => (place.right(px(16.)).top(px(size::TOP_BAR + size::TAB_BAR - 1.)), false),
            Overlay::Palette(_) | Overlay::Rule(_) | Overlay::Unsaved => {
                (place.left_0().right_0().top(px(120.)).flex().justify_center(), true)
            }
        };
        let close = cx.listener(|this, _: &MouseDownEvent, window, cx| {
            this.close_overlay(window, cx);
            cx.stop_propagation();
        });
        let view = div()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(opened.view.clone());
        Some(
            deferred(
                div()
                    .id("overlay")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .when(dim, |el| el.bg(c.veil()))
                    .on_mouse_down(MouseButton::Left, close)
                    .child(place.child(view)),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// The title of the page and what it is about. The subjects of a thread are in the band beside its title.
    pub(crate) fn heading(&self, cx: &App) -> (String, String) {
        let replica = cx.replica();
        match &self.page {
            Page::Thread(thread) => match replica.threads.get(thread) {
                Some(thread) => (words::thread_title(thread), String::new()),
                None => Default::default(),
            },
            Page::Review(pull) => match replica.pulls.get(pull) {
                Some(pull) => (format!("PR #{}", pull.number), pull.title.clone()),
                None => Default::default(),
            },
            Page::Reviews => ("Reviews".into(), String::new()),
            Page::New => ("New thread".into(), String::new()),
            Page::Settings(_) => ("Settings".into(), String::new()),
            Page::Faults => ("App errors".into(), String::new()),
            Page::Setup => ("Setup".into(), String::new()),
            Page::Files => ("Files".into(), String::new()),
            Page::Welcome => ("New workspace".into(), String::new()),
        }
    }

    /// The subjects of the page, in the top bar. They open the panel.
    fn band(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.has_panel() {
            return None;
        }
        let pane = self.pane(window, cx);
        let (shown, panel) = (pane.open, pane.panel.clone());
        Some(panel.update(cx, |panel, cx| panel.band(shown, cx)))
    }

    fn update_title(&mut self, window: &mut Window, cx: &App) {
        let title = self.heading(cx).0;
        if title != self.title {
            window.set_window_title(&format!("{title}, {}", Edition::of(cx).product()));
            self.title = title;
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.shell").entered();
        let start = Instant::now();
        startup::drawn(window);
        let c = *cx.colors();
        self.update_title(window, cx);
        self.place_sidebar(window);
        let side = self.side();
        let content = self.content(window, cx);
        let band = self.band(window, cx);
        let overlay = self.overlay(cx);
        let here = crate::sign::here(self.workspace.as_ref(), cx);
        let top_line = here.filter(|(workspace, _)| workspace.look.top_line).map(|(_, sign)| sign);
        let dev = Edition::of(cx) == Edition::Dev;
        div()
            .id("shell")
            .key_context("Shell")
            .track_focus(&self.focus)
            .relative()
            .col()
            .size_full()
            .bg(c.window)
            .type_body()
            .text_color(c.text)
            .on_action(cx.listener(Self::go))
            .on_action(cx.listener(Self::open))
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(Self::go_back))
            .on_action(cx.listener(Self::launch_review))
            .on_action(cx.listener(Self::next_decision))
            .on_action(cx.listener(Self::next_detail))
            .on_action(cx.listener(Self::focus_message))
            .on_action(cx.listener(Self::attach))
            .on_action(cx.listener(Self::open_path))
            .on_action(cx.listener(|this, ui::ExpandDiagram(text): &ui::ExpandDiagram, window, cx| {
                this.show_in_panel(Target::Diagram(text.clone()), true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewThread, window, cx| this.show(Page::New, window, cx)))
            .on_action(cx.listener(|this, _: &OpenReviews, window, cx| this.show(Page::Reviews, window, cx)))
            .on_action(cx.listener(|this, _: &OpenCode, window, cx| this.show(Page::Files, window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.show(Page::Settings(Section::default()), window, cx);
            }))
            .on_action(cx.listener(|this, _: &FindAll, window, cx| {
                this.open(&Open(Overlay::Palette(PaletteMode::All)), window, cx);
            }))
            .on_action(cx.listener(|this, _: &FindFile, window, cx| {
                this.open(&Open(Overlay::Palette(PaletteMode::Files)), window, cx);
            }))
            .on_action(cx.listener(|this, _: &FindText, window, cx| {
                this.open(&Open(Overlay::Palette(PaletteMode::Text)), window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTray, window, cx| this.open(&Open(Overlay::Tray), window, cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(|this, _: &TogglePanel, window, cx| this.toggle_panel(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleThread, window, cx| this.toggle_thread(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleFrames, _, cx| {
                this.frames = !this.frames;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NewWindow, _, cx| {
                open_window(this.workspace.clone(), Some(Page::New), cx);
            }))
            .on_action(|OpenWorkspace(workspace): &OpenWorkspace, _: &mut Window, cx: &mut App| {
                open_window(Some(workspace.clone()), None, cx);
            })
            .on_action(cx.listener(Self::close_window))
            .on_action(cx.listener(Self::quit))
            .on_action(cx.listener(Self::restart))
            .on_mouse_move(cx.listener(Self::resize))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    if std::mem::take(&mut this.resizing) {
                        cx.notify();
                    }
                }),
            )
            .child(top_bar::top_bar(self, band, window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(side == Side::Beside, |el| {
                        let width = StyleRefinement::default().w(px(self.sidebar_width())).h_full().flex_none();
                        el.child(AnyView::from(self.sidebar.clone()).cached(width))
                    })
                    .child(
                        div()
                            .fill()
                            .h_full()
                            .overflow_hidden()
                            .bg(c.pane)
                            .border_t_1()
                            .when(side == Side::Beside, |el| el.border_l_1().rounded_tl(px(size::RADIUS_CARD)))
                            .border_color(c.line)
                            .child(content),
                    ),
            )
            .when(side == Side::Over, |el| el.child(self.sidebar_over(cx)))
            .when_some(top_line, |el, sign| el.child(ui::top_line(&sign, if dev { 2. } else { 0. }, cx)))
            .children(super::elsewhere::cover(cx))
            .child(self.toasts.clone())
            .when(dev, |el| el.child(div().absolute().top_0().left_0().right_0().h(px(2.)).bg(c.dev_build)))
            .children(overlay)
            .when(self.frames, |el| el.child(crate::meter::meter(start, window, cx)))
            .child(crate::slow::watch(start, self.page()))
    }
}

/// What stays of a folded thread, with a mark when Claude works or waits. A click brings the thread back.
fn rail(status: Option<ThreadStatus>, cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let mark = match status {
        Some(ThreadStatus::Working) => Some((Waves::new().into_any_element(), "Claude working")),
        Some(ThreadStatus::Waiting) => Some((Dot::new(Tone::Signal).into_any_element(), "Question waiting")),
        Some(ThreadStatus::Failed { .. }) => Some((Dot::new(Tone::Bad).into_any_element(), "Turn failed")),
        _ => None,
    };
    let key = keys::of::<ToggleThread>(cx);
    let name = if key.is_empty() { "Show thread".to_string() } else { format!("Show thread  {key}") };
    div()
        .id("thread-rail")
        .test_support()
        .role(gpui_kit::accesskit::Role::Button)
        .aria_label("Show thread")
        .tab_index(0)
        .col()
        .items_center()
        .flex_none()
        .w(px(RAIL))
        .h_full()
        .pt(px(12.))
        .gap(px(12.))
        .text_color(c.text_soft)
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover).text_color(c.text))
        .focus_visible(move |s| s.bg(c.hover).text_color(c.text))
        .tooltip(tip(name))
        .on_click(run(ToggleThread))
        .child(icon(Icon::Message).size(px(size::ICON)))
        .children(mark.map(|(dot, label)| div().id("thread-mark").test_support().aria_label(label).child(dot)))
}
