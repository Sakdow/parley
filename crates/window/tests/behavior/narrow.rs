//! A window too narrow for the list of threads, the thread and the panel keeps the thread and the panel.
#![allow(clippy::unwrap_used, reason = "a test stops at the first error")]

use crate::common::{ANSWER, is_there};
use gpui_kit::{point, px, test::TestWindowExt as _};
use ui::Look;
use window::{MIN_SIZE, screens};

#[test]
fn the_list_of_threads_opens_above_a_narrow_page_and_a_click_beside_closes_it() {
    let screen = screens::all().into_iter().find(|screen| screen.name == "review").unwrap();
    let mut stage = screen.open_at(Look::default(), (f32::from(MIN_SIZE.width), 900.)).unwrap();
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "thread-th_spec"), "the thread and the panel take the width");

    stage.click("toggle-sidebar");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "sidebar-over") && is_there(&mut stage, "thread-th_spec"));
    let panel = stage.find("launch-review").unwrap().bounds();
    assert!(panel.right() <= MIN_SIZE.width, "the panel stays in the window under the list");

    stage.in_window(|window, cx| window.click_at("sidebar-over", point(px(700.), px(400.)), cx));
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "sidebar-over"));
}
