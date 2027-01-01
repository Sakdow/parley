//! A window too narrow for the list of threads, the thread and the panel keeps the thread and the panel.
#![allow(clippy::unwrap_used, reason = "a test stops at the first error")]

use crate::{
    common::{ANSWER, EFFECT, is_there, text},
    sidebar,
};
use demo::Demo;
use gpui_kit::{point, px, test::TestWindowExt as _};
use protocol::{Command, Settings};
use stage::Stage;
use ui::Look;
use window::{MIN_SIZE, Page, Shell, client::Ask as _, screens};

/// The window at its smallest size.
fn small(demo: Demo, page: Page, text_size: f32) -> Stage {
    let mut stage = Stage::new(Look { text: text_size, ..Look::default() }).unwrap();
    stage.update(|cx| screens::install(demo, cx));
    let size = (MIN_SIZE.width.into(), MIN_SIZE.height.into());
    stage.open(size, |window, cx| Shell::new(None, Some(page), window, cx)).unwrap();
    stage.update(|cx| {
        let settings = Settings { text_size, ..cx.replica().settings.clone() };
        cx.command(Command::UpdateSettings(settings.into()));
    });
    stage.wait(EFFECT);
    stage
}

#[test]
fn the_list_of_threads_opens_above_a_narrow_page_and_a_click_beside_closes_it() {
    let screen = screens::all().into_iter().find(|screen| screen.name == "review-joined").unwrap();
    let mut stage = screen.open_at(Look::default(), (f32::from(MIN_SIZE.width), 900.)).unwrap();
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "thread-th_spec"), "the thread and the panel take the width");

    stage.click("toggle-sidebar");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "sidebar-over") && is_there(&mut stage, "thread-th_spec"));
    let panel = stage.find("pull").unwrap().bounds();
    assert!(panel.right() <= MIN_SIZE.width, "the panel stays in the window under the list");

    stage.in_window(|window, cx| window.click_at("sidebar-over", point(px(700.), px(400.)), cx));
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "sidebar-over"));
}

#[test]
fn the_field_of_a_new_thread_stays_in_the_smallest_window_with_large_text() {
    let mut stage = small(sidebar::many(20), Page::Work, 1.2);
    let field = stage.find("ask").unwrap().bounds();
    assert!(field.right() <= MIN_SIZE.width, "the field ends at {:?}", field.right());
}

#[test]
fn what_the_window_says_leaves_the_button_of_the_message_free() {
    let mut stage = small(Demo::new(), Page::Thread("th_bug".into()), 1.);
    stage.write("My next message");
    stage.reach("threads", text("thread-th_readme"));
    sidebar::choose(&mut stage, "Archive");
    let close = (0..4usize).find_map(|id| stage.find(("told-close", id))).unwrap().bounds();
    let send = stage.find("send").unwrap().bounds();
    assert!(!close.intersects(&send), "{close:?} is on {send:?}");
}

#[test]
fn the_tabs_of_the_agents_stay_over_their_list() {
    for text_size in [1., 1.2] {
        let mut stage = small(Demo::active(40), Page::Agents, text_size);
        let (tabs, last) = (stage.find("page-tabs").unwrap().bounds(), stage.find(text("tab-steps")).unwrap().bounds());
        assert!(last.right() <= tabs.right(), "{text_size}: {last:?} is out of {tabs:?}");
    }
}
