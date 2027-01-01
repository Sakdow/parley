//! The bar at the top: the way back, the limits of Claude Code, where the user is and the buttons of the window.

use crate::{
    client::{Ask as _, Connection},
    go::{self, Back, CloseWindow, Forward, OpenWork, Target, ToggleSidebar},
    keys,
    panel::pull::OpenMenu,
    shell::{Page, Shell, Side, other_name},
    update::{self, Restart, Shown},
};
use protocol::{Command, RowOf, Thread, UpdateStep};
use ui::{pixel::FillStep, prelude::*};

/// The buttons that macOS draws itself.
const TRAFFIC_LIGHTS: f32 = 70.;

/// Where the user is. The pages above the open one are links.
fn crumbs(shell: &Shell, cx: &App) -> Crumbs {
    let place = crate::sign::here(shell.workspace(), cx).map(|(workspace, _)| workspace.name.into());
    let crumbs = Crumbs::new(shell.heading(cx)).place(place);
    match shell.page() {
        // A talk about anything is not work.
        Page::Thread(thread) if cx.replica().threads.get(thread).is_some_and(Thread::is_talk) => crumbs,
        Page::Thread(_) => crumbs.link("to-work", "Work", go::go(Target::Work)),
        Page::Review(_) => crumbs.link("to-reviews", "Reviews", go::go(Target::Reviews)),
        Page::Ticket(_) => crumbs.link("to-tickets", "Tickets", go::go(Target::Tickets)),
        _ => crumbs,
    }
}

/// Keeps what the page shows in the sidebar. A thread is already there.
fn pin(shell: &Shell, cx: &App) -> Option<Button> {
    let row = match shell.page() {
        Page::Review(pull) => RowOf::Review(pull.clone()),
        Page::Ticket(ticket) => RowOf::Ticket(ticket.clone()),
        _ => return None,
    };
    let is_pinned = cx.replica().is_pinned(&row);
    let pin = Command::Pin { what: row, on: !is_pinned };
    Some(
        Button::new("pin", if is_pinned { "Unpin" } else { "Pin" })
            .quiet()
            .small()
            .before(Icon::Tack)
            // A tooltip can be on the screen while the pin changes, so its text is true before and after.
            .tip("Pins stay in the sidebar")
            .on_click(move |_, _, cx| cx.command(pin.clone())),
    )
}

pub fn top_bar(shell: &Shell, window: &mut Window, cx: &mut Context<Shell>) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let mac = cfg!(target_os = "macos");
    let moving = window.use_state(cx, |_, _| false);
    let client = cx.client().read(cx);
    let next = client.handover.filter(|_| client.connection == Connection::Ready);
    let next = next.map(|next| SharedString::from(format!("{} takes over after this task", other_name(next, cx))));
    let update = update::entity(cx).read(cx).shown().cloned();
    let newer = update.clone().map(|shown| new_version(shown, window, cx));
    let waits = update::entity(cx).read(cx).is_waiting();
    let side = shell.side();
    let toggle = if side == Side::Hidden { "Show the sidebar" } else { "Hide the sidebar" };
    let (back, ahead) = shell.ways();
    div()
        .id("top-bar")
        .row()
        .flex_none()
        .h(px(size::TOP_BAR))
        .gap(px(8.))
        .pl(px(if mac { TRAFFIC_LIGHTS } else { 9. }))
        .pr(px(5.))
        .on_mouse_down(MouseButton::Left, {
            let moving = moving.clone();
            move |_, _, cx| moving.write(cx, true)
        })
        .on_mouse_up(MouseButton::Left, {
            let moving = moving.clone();
            move |_, _, cx| moving.write(cx, false)
        })
        .on_mouse_move(move |event, window, cx| {
            if *moving.read(cx) && event.dragging() {
                moving.write(cx, false);
                window.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |event, window, _| window.show_window_menu(event.position))
        .on_click(|event, window, _| {
            if event.click_count() == 2 {
                window.zoom_window();
            }
        })
        .child(
            div()
                .row()
                .flex_none()
                .gap(px(4.))
                .child(brand(update.as_ref(), shell.is_launching(), cx))
                .children(update_place(newer, waits, window, cx))
                .child(top_ways(
                    Button::icon("toggle-sidebar", Icon::Sidebar, toggle)
                        .key(keys::of::<ToggleSidebar>(cx))
                        .selected(side != Side::Hidden)
                        .on_click(go::run(ToggleSidebar)),
                    Button::icon("back", Icon::ChevronLeft, "Back")
                        .key(keys::of::<Back>(cx))
                        .disabled(!back)
                        .on_click(go::run(Back)),
                    Button::icon("forward", Icon::ChevronRight, "Forward")
                        .key(keys::of::<Forward>(cx))
                        .disabled(!ahead)
                        .on_click(go::run(Forward)),
                ))
                .children(crate::limits::header(window, cx)),
        )
        .child(div().row().fill().gap(px(10.)).pl(px(13.)).child(crumbs(shell, cx)))
        .when_some(next, |el, text| {
            el.child(
                div()
                    .id("engine-state")
                    .test_support()
                    .role(accesskit::Role::Status)
                    .aria_label(text.clone())
                    .row()
                    .flex_none()
                    .gap(px(6.))
                    .type_small()
                    .text_color(c.text_soft)
                    .child(Waves::new())
                    .child(text),
            )
        })
        .children(pin(shell, cx))
        .when(!mac, |el| el.child(controls(window)))
}

/// The step of a new version, or the button that it waits for.
fn new_version(shown: Shown, window: &mut Window, cx: &mut App) -> (&'static str, AnyElement) {
    match shown {
        Shown::Ready(_) if update::entity(cx).read(cx).is_waiting() => ("waits", restart_waits(window, cx)),
        Shown::Running(version, step) => {
            ("step", update_step(step_name(step), format!("Version {version}. You can go on"), cx))
        }
        Shown::Offered(version) => {
            let take = |cx: &mut App| update::entity(cx).update(cx, |update, cx| update.take(cx));
            let tip = format!("Version {version}. Automatic updates are off");
            ("offer", update_button("update-take", "Update", tip, move |_, cx| take(cx)))
        }
        Shown::Ready(version) => {
            let tip = format!("Version {version} is installed. Running tasks end first");
            let restart = |window: &mut Window, cx: &mut App| window.dispatch_action(Box::new(Restart::default()), cx);
            ("ready", update_button("update-restart", "Restart", tip, restart))
        }
    }
}

/// A restart that waits for the end of the work of Claude, with the two ways out of the wait.
fn restart_waits(window: &mut Window, cx: &mut App) -> AnyElement {
    let menu = window.use_keyed_state("restart-menu", cx, |_, cx| OpenMenu::new(cx));
    let set = |is_toggle: bool| {
        let menu = menu.clone();
        move |window: &mut Window, cx: &mut App| {
            menu.update(cx, |menu, cx| {
                match is_toggle {
                    true => menu.toggle((), window, cx),
                    false => _ = menu.close(window, cx),
                }
                cx.notify();
            });
        }
    };
    let (toggle, close) = (set(true), set(false));
    let (is_open, focus) = (menu.read(cx).is(&()), menu.read(cx).focus().clone());
    let button = Button::new("update-pending", "Restart pending")
        .small()
        .selected(is_open)
        .when(!is_open, |button| button.tip(update::WAITS))
        .on_click(move |_, window, cx| toggle(window, cx));
    let choices = is_open.then(|| {
        let (now, cancel) = (close.clone(), close.clone());
        let menu = Menu::new("restart-menu")
            .width(230.)
            .title(update::WAITS)
            .keyboard(&focus)
            .item("Restart now", move |_, window, cx| {
                now(window, cx);
                window.dispatch_action(Box::new(Restart { now: true }), cx);
            })
            .detail("Interrupts Claude")
            .item("Cancel", move |_, window, cx| {
                cancel(window, cx);
                update::entity(cx).update(cx, |update, cx| update.cancel(cx));
            });
        floating(Place::Below, menu, close)
    });
    with_menu(button, choices).into_any_element()
}

fn update_button(
    id: &'static str,
    name: &'static str,
    tip: String,
    action: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let click = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        if !update::entity(cx).read(cx).is_fresh(cx) {
            action(window, cx);
        }
    };
    Button::new(id, name).small().tip(tip).on_click(click).into_any_element()
}

/// The step in words, for the top bar and the page About.
pub fn step_name(step: UpdateStep) -> SharedString {
    match step {
        UpdateStep::Downloading { percent: Some(percent) } => format!("Updating {percent}%").into(),
        UpdateStep::Downloading { percent: None } => "Updating".into(),
        UpdateStep::Checking => "Checking".into(),
        UpdateStep::Installing => "Installing".into(),
    }
}

/// The mark of the app opens the first page. Its name is in the title of the window. It fills while a new version comes,
/// and the owl that opens the app lands on it.
fn brand(update: Option<&Shown>, is_launching: bool, cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let dev = Edition::of(cx) == Edition::Dev;
    let mark = match update {
        Some(Shown::Running(_, step)) => {
            let step = match step {
                UpdateStep::Downloading { percent } => FillStep::Fills(f32::from(percent.unwrap_or(0)) / 100.),
                UpdateStep::Checking => FillStep::Reads,
                UpdateStep::Installing => FillStep::Colors,
            };
            update_mark("update-mark", step).into_any_element()
        }
        _ => {
            let is_alone = cx.client().read(cx).connection == Connection::Lost;
            Mark::new(24.).mood(crate::limits::mood(cx)).alone(is_alone).into_any_element()
        }
    };
    div()
        .id("home")
        .test_support()
        .role(accesskit::Role::Button)
        .aria_label("Work")
        .tab_index(0)
        .row()
        .flex_none()
        .gap(px(6.))
        .px(px(5.))
        .h(px(size::BUTTON))
        .rounded(px(size::RADIUS))
        .cursor_pointer()
        .focus_visible(move |s| s.bg(c.raised))
        .child(mark_home(mark, !is_launching))
        .when(dev, |el| el.child(dev_badge(cx)))
        .on_click(go::run(OpenWork))
}

fn controls(window: &Window) -> Div {
    let large = window.is_maximized();
    let (glyph, name) = if large { (Icon::Unmaximize, "Restore") } else { (Icon::Maximize, "Maximize") };
    div()
        .row()
        .flex_none()
        .ml(px(2.))
        .child(
            Button::icon("minimize", Icon::Minimize, "Minimize")
                .no_tab_stop()
                .on_click(|_, window, _| window.minimize_window()),
        )
        .child(Button::icon("maximize", glyph, name).no_tab_stop().on_click(|_, window, _| window.zoom_window()))
        .child(Button::icon("close-window", Icon::Close, "Close window").no_tab_stop().on_click(go::run(CloseWindow)))
}
