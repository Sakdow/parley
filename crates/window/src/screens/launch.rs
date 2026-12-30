//! The states of the card that starts a review: empty, written, after a pass, from scratch, and near a limit of
//! Claude.

use super::{Page, Screen, reviews::PAUSE};
use crate::go::LaunchReview;
use demo::Demo;
use stage::Stage;

pub fn all() -> Vec<Screen> {
    let review: fn() -> Page = || Page::Review("pr_7".into());
    let other: fn() -> Page = || Page::Review("pr_12".into());
    let screen = |name, page: fn() -> Page, scene: fn() -> Demo, steps: fn(&mut Stage)| Screen {
        scene,
        steps,
        ..Screen::new(name, page, Vec::new())
    };
    vec![
        screen("launch", other, Demo::new, open),
        screen("launch-written", other, Demo::new, |stage| {
            open(stage);
            stage.write("An empty page does not break the import");
        }),
        screen("launch-again", review, Demo::new, open),
        screen("launch-options", other, Demo::new, open_options),
        screen("launch-fresh", review, Demo::new, |stage| {
            open_options(stage);
            stage.click("fresh");
        }),
        screen("launch-fresh-started", review, Demo::new, |stage| {
            open_options(stage);
            stage.click("fresh");
            stage.click("launch");
            stage.wait(PAUSE);
        }),
        screen("launch-limits", other, near_the_limit, open),
    ]
}

fn open(stage: &mut Stage) {
    stage.in_window(|window, cx| window.dispatch_action(Box::new(LaunchReview), cx));
    stage.wait(PAUSE);
}

/// With all the choices.
fn open_options(stage: &mut Stage) {
    open(stage);
    stage.click("launch-options");
}

fn near_the_limit() -> Demo {
    let mut demo = Demo::new();
    if let Some(five_hours) = &mut demo.limits.five_hours {
        five_hours.percent = 82.;
    }
    demo
}
