//! The parts of the top bar never cover each other.

use crate::common::{ANSWER, open};
use std::panic::{self, AssertUnwindSafe};
use ui::Edition;

/// A window without a display cannot shrink or grow, so a key on these buttons stops the test.
#[test]
fn the_tab_key_passes_over_the_buttons_of_the_window() {
    for tabs in 1..12 {
        let run = panic::catch_unwind(AssertUnwindSafe(|| {
            let mut stage = open("thread");
            stage.click("limits");
            for _ in 0..tabs {
                stage.press("tab");
            }
            stage.press("enter");
            stage.wait(ANSWER);
            assert!(!stage.windows().is_empty(), "the window stays open");
        }));
        assert!(run.is_ok(), "{tabs} tabs from the limits, then enter");
    }
}

#[test]
fn the_tab_key_passes_over_a_button_that_does_nothing() {
    let mut stage = open("thread");
    stage.click("toggle-sidebar");
    stage.press("tab");
    stage.press("tab");
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(stage.find("limits-view").is_some(), "after Back, Forward has no page, so the limits come next");
}

#[test]
fn the_title_starts_after_the_limits() {
    let mut stage = open("review");
    stage.update(|cx| {
        cx.set_global(Edition::Dev);
        cx.refresh_windows();
    });
    stage.settle();
    let limits = stage.find("limits").unwrap().bounds();
    let crumb = stage.find("to-reviews").unwrap().bounds();
    assert!(
        limits.right() <= crumb.left(),
        "the limits end at {:?}, the title starts at {:?}",
        limits.right(),
        crumb.left()
    );
}

#[test]
fn a_new_version_says_it_once_and_keeps_a_mark_until_the_restart() {
    let mut stage = open("update");
    assert!(stage.find("update-restart").is_some(), "the message comes with the new version");
    stage.click("update-later");
    stage.wait(ANSWER);
    assert!(stage.find("update-restart").is_none(), "later closes the message");
    stage.click("update-ready");
    stage.wait(ANSWER);
    assert!(stage.find("update-restart").is_some(), "the mark shows the message again");
}

#[test]
fn a_talk_about_anything_is_not_under_work() {
    assert!(open("thread").find("to-work").is_some());
    assert!(open("chat-letter").find("to-work").is_none());
}
