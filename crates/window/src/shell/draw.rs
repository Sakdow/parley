//! What the shell draws: the top bar, the sidebar, the page and what is above it.

use super::{Grip, Page, Shell, Side, THREAD_MIN, open_window, open_with};
use crate::{client::Ask as _, go::*, keys, startup, top_bar, words};
use gpui_kit::TestSupportExt as _;
use protocol::{LimitState, ThreadId, ThreadStatus};
use std::time::Instant;
use ui::prelude::*;

const RAIL: f32 = 44.;

impl Shell {
    pub(super) fn sidebar_width(&self) -> f32 {
        if self.side() == Side::Beside { self.sidebar_px } else { 0. }
    }

    /// The list of threads above the page. A click beside it closes it.
    fn sidebar_over(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.sidebar_over = false;
            cx.stop_propagation();
            cx.notify();
        });
        let width = StyleRefinement::default().w(px(self.sidebar_px)).h_full().flex_none();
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
                    .w(px(self.sidebar_px))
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
            Page::Thread(thread) => return self.work(&thread.clone(), window, cx),
            Page::Review(_) => self.review().map(AnyView::from),
            Page::Files => Some(self.pane(window, cx).panel.clone().into()),
            Page::Work => self.works.clone().map(AnyView::from),
            Page::Tickets => self.tickets.clone().map(AnyView::from),
            Page::Ticket(_) => self.ticket.clone().map(AnyView::from),
            Page::Questions => self.questions.clone().map(AnyView::from),
            Page::Agents => self.agents.clone().map(AnyView::from),
            Page::Todo => self.todo.clone().map(AnyView::from),
            Page::Reviews => self.reviews.clone().map(AnyView::from),
            Page::Settings(_) => self.settings.clone().map(AnyView::from),
            Page::Faults => self.faults.clone().map(AnyView::from),
            Page::Welcome => self.welcome.clone().map(AnyView::from),
        };
        div().size_full().children(view.map(|view| view.cached(full()))).into_any_element()
    }

    /// The head of the thread, over the conversation and what the user opened beside it.
    fn work(&mut self, thread: &ThreadId, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let head = self.thread_head(thread, window, cx);
        let split = div().flex_1().min_h_0().child(self.split(window, cx));
        div().col().size_full().children(head).child(split).into_any_element()
    }

    /// The conversation on the left, its subjects on the right.
    fn split(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let split = self.split;
        let thread = self.thread(cx).and_then(|thread| cx.replica().threads.get(&thread));
        let status = thread.map(|thread| (thread.status.clone(), thread.goes_on().is_some()));
        let pane = self.pane(window, cx);
        let open = pane.open;
        let Some(left) = pane.thread.clone().map(AnyView::from) else { return div().into_any_element() };
        let panel = pane.panel.clone();
        let full = || StyleRefinement::default().size_full();
        if open && pane.folded {
            let panel =
                div().fill().h_full().border_l_1().border_color(c.line).child(AnyView::from(panel).cached(full()));
            return div().flex().size_full().child(rail(status, cx)).child(panel).into_any_element();
        }
        let left = div().flex_1().min_h_0().child(left.cached(full()));
        let grip = edge_grip("grip", cx).left(px(-3.)).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                this.resizing = Some(Grip::Split);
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
        let stand = match &opened.overlay {
            Overlay::Limits => Stand::UnderLimits,
            Overlay::Tray => Stand::Side,
            Overlay::Palette(_) => Stand::Middle(0.11),
            Overlay::Deliver => Stand::Middle(0.13),
            Overlay::Ask => Stand::Middle(0.14),
            Overlay::Rule(_) | Overlay::Unsaved => Stand::Middle(0.2),
            Overlay::Image(_) => Stand::Whole,
        };
        let this = cx.weak_entity();
        let close = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.close_overlay(window, cx));
        };
        Some(over_page(stand, opened.view.clone(), close, cx))
    }

    /// The title of the page.
    pub(crate) fn heading(&self, cx: &App) -> String {
        let replica = cx.replica();
        match &self.page {
            Page::Thread(thread) => replica.threads.get(thread).map(words::thread_title).unwrap_or_default(),
            Page::Review(pull) => {
                replica.pulls.get(pull).map(|pull| format!("PR #{}", pull.number)).unwrap_or_default()
            }
            Page::Ticket(ticket) => replica.tickets.get(ticket).map(|ticket| ticket.key.clone()).unwrap_or_default(),
            Page::Work => "Work".into(),
            Page::Tickets => "Tickets".into(),
            Page::Reviews => "Reviews".into(),
            Page::Questions => "Questions".into(),
            Page::Agents => "Agents".into(),
            Page::Todo => "Todo".into(),
            Page::Settings(_) => "Settings".into(),
            Page::Faults => "App errors".into(),
            Page::Files => "Code".into(),
            Page::Welcome => "New workspace".into(),
        }
    }

    /// The page, under the line that says that the engine stopped.
    fn page_under_line(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let is_beside = self.side() == Side::Beside;
        let content = self.content(window, cx);
        page_place(is_beside, self.engine_line(is_beside, window, cx), content, super::change::PAGE, cx)
    }

    fn update_title(&mut self, window: &mut Window, cx: &App) {
        let title = self.heading(cx);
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
        let page = self.page_under_line(window, cx);
        let overlay = self.overlay(cx);
        let here = crate::sign::here(self.workspace.as_ref(), cx);
        let top_line = here.filter(|(workspace, _)| workspace.look.top_line).map(|(_, sign)| sign);
        let dev = Edition::of(cx) == Edition::Dev;
        div()
            .id("shell")
            .capture_any_mouse_down(cx.listener(Self::note_press))
            .capture_key_down(cx.listener(Self::note_key))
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
            .on_action(cx.listener(Self::go_forward))
            .on_action(cx.listener(Self::launch_review))
            .on_action(cx.listener(Self::next_decision))
            .on_action(cx.listener(Self::next_detail))
            .on_action(cx.listener(Self::focus_message))
            .on_action(cx.listener(Self::attach))
            .on_action(cx.listener(Self::find_reviews))
            .on_action(cx.listener(|this, tell: &Tell, _, cx| {
                this.toasts.update(cx, |toasts, cx| toasts.tell(tell.clone(), cx));
            }))
            .on_action(cx.listener(Self::open_path))
            .on_action(cx.listener(|this, ui::ExpandDiagram(text): &ui::ExpandDiagram, window, cx| {
                this.show_in_panel(Target::Diagram(text.clone()), true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewThread, window, cx| this.open(&Open(Overlay::Ask), window, cx)))
            .on_action(cx.listener(|this, _: &OpenWork, window, cx| this.show(Page::Work, window, cx)))
            .on_action(cx.listener(|this, _: &OpenTickets, window, cx| this.show(Page::Tickets, window, cx)))
            .on_action(cx.listener(|this, _: &OpenQuestions, window, cx| this.show(Page::Questions, window, cx)))
            .on_action(cx.listener(|this, _: &OpenAgents, window, cx| this.show(Page::Agents, window, cx)))
            .on_action(cx.listener(|this, _: &OpenReviews, window, cx| this.show(Page::Reviews, window, cx)))
            .on_action(cx.listener(|this, _: &OpenCode, window, cx| this.show(Page::Files, window, cx)))
            .on_action(cx.listener(|this, _: &OpenTodo, window, cx| this.go(&Go(Target::Todo(None)), window, cx)))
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
                open_with(this.workspace.clone(), None, Some(Overlay::Ask), cx);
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
                    if this.resizing.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(top_bar::top_bar(self, window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(side == Side::Beside, |el| {
                        let width = StyleRefinement::default().w(px(self.sidebar_width())).h_full().flex_none();
                        el.child(AnyView::from(self.sidebar.clone()).cached(width))
                    })
                    .child(page),
            )
            .when(side == Side::Over, |el| el.child(self.sidebar_over(cx)))
            .when_some(top_line, |el, sign| el.child(ui::top_line(&sign, if dev { 2. } else { 0. }, cx)))
            .children(super::elsewhere::cover(cx))
            .when(side == Side::Hidden, |el| el.child(side_notice_over(self.notices.clone())))
            .child(self.toasts.clone())
            .when(dev, |el| el.child(div().absolute().top_0().left_0().right_0().h(px(2.)).bg(c.dev_build)))
            .children(overlay)
            .child(ui::pixel::sky(window, cx))
            .children(self.launch.clone())
            .when(self.frames, |el| el.child(crate::meter::meter(start, window, cx)))
            .child(crate::slow::watch(start, self.page()))
    }
}

/// What stays of a folded thread, with a mark when Claude works, waits or goes on alone later. A click brings the
/// thread back.
fn rail(status: Option<(ThreadStatus, bool)>, cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let goes_on = status.as_ref().is_some_and(|(_, goes_on)| *goes_on);
    let mark = match status.map(|(status, _)| status) {
        _ if goes_on => Some((Waves::new().held(true).into_any_element(), "Claude goes on later")),
        Some(ThreadStatus::Working) => Some((Waves::new().into_any_element(), "Claude working")),
        Some(ThreadStatus::Waiting) => Some((Dot::new(Tone::Signal).into_any_element(), "Question waiting")),
        Some(status) if status.is_signed_out() => Some((Dot::new(Tone::Signal).into_any_element(), "Signed out")),
        Some(status) if status.is_limited() => Some(match crate::limits::state(cx) {
            LimitState::Waits(_) => (Waves::new().held(true).into_any_element(), "Waiting for the limit"),
            _ => (Dot::new(Tone::Signal).into_any_element(), "Stopped by the limit"),
        }),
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
