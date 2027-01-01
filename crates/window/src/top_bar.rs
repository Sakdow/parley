//! The bar at the top: the way back, the limits of Claude Code, where the user is and the buttons of the window.

use crate::{
    client::{Ask as _, Connection},
    go::{self, Back, CloseWindow, Forward, OpenWork, Overlay, Target, ToggleSidebar},
    keys,
    shell::{Page, Shell, Side, other_name},
};
use protocol::{Command, Gauge, RowOf, Thread};
use ui::prelude::*;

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
    let broken: Option<SharedString> = match (client.connection, client.handover) {
        (Connection::Lost, _) => Some("Engine restarting…".into()),
        (Connection::Ready, Some(next)) => Some(format!("{} takes over after this task", other_name(next, cx)).into()),
        _ => None,
    };
    let is_lost = client.connection == Connection::Lost;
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
        .pr(px(10.))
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
                .child(brand(cx))
                .child(
                    Button::icon("toggle-sidebar", Icon::Sidebar, toggle)
                        .key(keys::of::<ToggleSidebar>(cx))
                        .selected(side != Side::Hidden)
                        .on_click(go::run(ToggleSidebar)),
                )
                .child(
                    Button::icon("back", Icon::ChevronLeft, "Back")
                        .key(keys::of::<Back>(cx))
                        .disabled(!back)
                        .on_click(go::run(Back)),
                )
                .child(
                    Button::icon("forward", Icon::ChevronRight, "Forward")
                        .key(keys::of::<Forward>(cx))
                        .disabled(!ahead)
                        .on_click(go::run(Forward)),
                )
                .children(limits(cx)),
        )
        .child(div().row().fill().gap(px(10.)).pl(px(6.)).child(crumbs(shell, cx)))
        .when_some(broken, |el, text| {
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
                    .child(if is_lost { Waves::new().quiet(c.text_soft) } else { Waves::new() })
                    .child(text),
            )
        })
        .children(update_mark(cx))
        .children(pin(shell, cx))
        .when(!mac, |el| el.child(controls(window)))
}

/// A new version waits for a restart. A click shows its message again, so a restart is never one stray click.
fn update_mark(cx: &mut Context<Shell>) -> Option<Button> {
    let update = crate::update::entity(cx);
    let version = update.read(cx).ready.clone()?;
    let (name, tip) = match update.read(cx).is_waiting() {
        true => ("Restart pending", "Restarts when Claude is done".to_owned()),
        false => ("Update ready", format!("Version {version} opens next launch")),
    };
    let again = move |_: &ClickEvent, _: &mut Window, cx: &mut App| update.update(cx, |update, cx| update.again(cx));
    Some(Button::new("update-ready", name).small().quiet().before(Icon::ArrowUp).tip(tip).on_click(again))
}

/// The mark of the app opens the first page. Its name is in the title of the window.
fn brand(cx: &App) -> impl IntoElement {
    let c = *cx.colors();
    let dev = Edition::of(cx) == Edition::Dev;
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
        .child(Mark::new(22.))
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

/// The two limits that stop the work of the user. A limit that is not known shows nothing.
fn limits(cx: &App) -> Option<impl IntoElement + use<>> {
    let c = *cx.colors();
    let limits = cx.replica().limits.as_ref()?;
    let gauge = |label: &'static str, gauge: Gauge| {
        let full = gauge.percent >= cx.replica().settings.alerts.limits as f32;
        div()
            .row()
            .gap(px(6.))
            .when(full, |el| el.text_color(c.signal_text))
            .child(label)
            .child(Meter::new(gauge.percent).width(26.).tone(if full { Tone::Signal } else { Tone::Text }))
            .child(format!("{:.0}%", gauge.percent))
    };
    let parts: Vec<_> = [("5h", limits.five_hours), ("Week", limits.week)]
        .into_iter()
        .filter_map(|(label, value)| value.map(|value| gauge(label, value)))
        .collect();
    (!parts.is_empty()).then(|| {
        div()
            .id("limits")
            .test_support()
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label("Claude Code limits")
            .tab_index(0)
            .row()
            .gap(px(12.))
            .h(px(size::BUTTON))
            .px(px(8.))
            .rounded(px(size::RADIUS))
            .type_small()
            .text_color(c.text_soft)
            .cursor_pointer()
            .hover(move |s| s.bg(c.raised).text_color(c.text))
            .focus_visible(move |s| s.bg(c.raised))
            .children(parts)
            .on_click(go::open(Overlay::Limits))
    })
}
