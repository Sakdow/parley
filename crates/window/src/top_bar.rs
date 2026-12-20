//! The bar at the top: the limits of Claude Code, the title of the page and the buttons of the window.

use crate::{
    client::{Ask as _, Connection},
    go::{self, CloseWindow, Overlay, Target, TogglePanel, ToggleSidebar},
    keys,
    shell::{Page, Shell, Side, other_name},
};
use protocol::Gauge;
use ui::prelude::*;

/// The least width of the left part, so that the title starts where the page starts. Wider limits push the title.
const LEFT: f32 = 252.;
/// The buttons that macOS draws itself.
const TRAFFIC_LIGHTS: f32 = 70.;

pub fn top_bar(shell: &Shell, window: &mut Window, cx: &mut Context<Shell>) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let mac = cfg!(target_os = "macos");
    let moving = window.use_state(cx, |_, _| false);
    // These pages write their own title.
    let titled = matches!(shell.page(), Page::Reviews | Page::Settings(_) | Page::Faults | Page::Setup);
    let (title, subject) = if titled { Default::default() } else { shell.heading(cx) };
    let client = cx.client().read(cx);
    let broken: Option<SharedString> = match (client.connection, client.handover) {
        (Connection::Lost, _) => Some("Engine restarting…".into()),
        (Connection::Ready, Some(next)) => Some(format!("{} takes over after this task", other_name(next, cx)).into()),
        _ => None,
    };
    let here = crate::sign::here(shell.workspace(), cx).map(|(_, sign)| sign);
    let then = !title.is_empty() || matches!(shell.page(), Page::Review(_));
    let side = shell.side();
    let toggle = if side == Side::Hidden { "Show threads" } else { "Hide threads" };
    div()
        .id("top-bar")
        .row()
        .flex_none()
        .h(px(size::TOP_BAR))
        .gap(px(8.))
        .pl(px(if mac { TRAFFIC_LIGHTS } else { 8. }))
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
                .when(side == Side::Beside, |el| el.min_w(px(if mac { LEFT - TRAFFIC_LIGHTS } else { LEFT })))
                .child(brand(cx))
                .child(
                    Button::icon("toggle-sidebar", Icon::Sidebar, toggle)
                        .key(keys::of::<ToggleSidebar>(cx))
                        .on_click(go::run(ToggleSidebar)),
                )
                .children(limits(cx)),
        )
        .child(
            div()
                .row()
                .fill()
                .gap(px(10.))
                .children(here.map(|sign| crumb(&sign, then, cx)))
                .when(matches!(shell.page(), Page::Review(_)), |el| {
                    el.child(
                        div()
                            .id("to-reviews")
                            .test_support()
                            .role(gpui_kit::accesskit::Role::Link)
                            .tab_index(0)
                            .flex_none()
                            .cursor_pointer()
                            .text_color(c.text_soft)
                            .hover(move |s| s.text_color(c.text))
                            .focus_visible(move |s| s.text_color(c.link))
                            .child("Reviews")
                            .on_click(go::go(Target::Reviews)),
                    )
                    .child(icon(Icon::ChevronRight).size(px(12.)).text_color(c.text_faint))
                })
                .child(
                    div()
                        .id("title")
                        .test_support()
                        .role(gpui_kit::accesskit::Role::Heading)
                        .aria_label(title.clone())
                        .flex_shrink_0()
                        .max_w(relative(0.6))
                        .strong()
                        .truncate()
                        .child(title),
                )
                .child(div().min_w_0().truncate().text_color(c.text_faint).child(subject)),
        )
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
                    .text_color(c.signal_text)
                    .child(Waves::new())
                    .child(text),
            )
        })
        .children(update_mark(cx))
        .when(shell.has_panel(), |el| {
            el.child(
                Button::icon("toggle-panel", Icon::Panel, "Toggle panel")
                    .key(keys::of::<TogglePanel>(cx))
                    .on_click(go::run(TogglePanel)),
            )
        })
        .when(!mac, |el| el.child(controls(window)))
}

/// A new version waits for a restart. A click shows its message again, so a restart is never one stray click.
fn update_mark(cx: &mut Context<Shell>) -> Option<Button> {
    let update = crate::update::entity(cx);
    let version = update.read(cx).ready.clone()?;
    let again = move |_: &ClickEvent, _: &mut Window, cx: &mut App| update.update(cx, |update, cx| update.again(cx));
    Some(
        Button::new("update-ready", "Update ready")
            .small()
            .quiet()
            .before(Icon::ArrowUp)
            .tip(format!("Version {version} opens next launch"))
            .on_click(again),
    )
}

/// The mark of the app. Its name is in the title of the window.
fn brand(cx: &App) -> Div {
    let dev = Edition::of(cx) == Edition::Dev;
    div().row().flex_none().gap(px(6.)).px(px(5.)).child(Mark::new(18.)).when(dev, |el| el.child(dev_badge(cx)))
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
