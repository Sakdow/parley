//! The frames of what moves over the whole window. The budget holds for a release build: `./dev bench`.

use stage::{BUDGET, Frames, Stage};
use std::time::Duration;
use ui::prelude::*;
use window::{
    Page, Shell,
    client::Ask as _,
    go::{Go, Target},
    screens,
};

/// The window opens on a thread, then moves for this time.
fn moving(time: Duration, start: impl FnOnce(&mut Stage)) -> Frames {
    let mut stage = Stage::new(Look::default()).expect("a stage");
    stage.update(|cx| {
        let look = ui::Design::global(cx).look;
        Look { still: false, ..look }.apply(cx);
        screens::install_demo(cx);
    });
    let page = Page::Thread("th_bug".into());
    stage.open(stage::SIZE, |window, cx| Shell::new(None, Some(page), window, cx)).expect("the window opens");
    start(&mut stage);
    stage.moving(time)
}

fn check(name: &str, frames: &Frames) {
    println!("{name}: {frames}");
    if !cfg!(debug_assertions) {
        assert!(frames.percentile(99.) <= BUDGET, "{name}: {frames}");
    }
}

#[test]
fn the_owl_that_opens_the_app_keeps_each_frame_in_its_budget() {
    check("opening", &moving(Duration::from_millis(2_300), |_| {}));
}

#[test]
fn a_new_workspace_keeps_each_frame_in_its_budget() {
    let frames = moving(Duration::from_millis(520), |stage| {
        // The owl of the opening goes first.
        for _ in 0..300 {
            stage.wait(Duration::from_millis(10));
        }
        let here = stage.update(|cx| cx.replica().last_workspace().map(|one| one.id.clone()));
        let other = stage.update(|cx| {
            cx.replica().workspaces.values().find(|one| Some(&one.id) != here.as_ref()).map(|one| one.id.clone())
        });
        let target = Target::Workspace(other);
        stage.in_window(|window, cx| window.dispatch_action(Box::new(Go(target)), cx));
    });
    check("workspace", &frames);
}
