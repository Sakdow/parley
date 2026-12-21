//! The states of the dialog that starts a review: empty, written, after a pass, from scratch, and near a limit of
//! Claude.

use super::{Page, Screen, reviews::PAUSE};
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
            stage.click("launch-focus");
            stage.write("pages/split.py");
        }),
        screen("launch-again", review, Demo::new, open),
        screen("launch-fresh", review, Demo::new, |stage| {
            open(stage);
            stage.click("fresh");
        }),
        screen("launch-fresh-started", review, Demo::new, |stage| {
            open(stage);
            stage.click("fresh");
            stage.click("launch");
            stage.wait(PAUSE);
        }),
        screen("launch-limits", other, near_the_limit, open),
    ]
}

/// A review without a conversation starts from its overview, the others from the panel.
fn open(stage: &mut Stage) {
    let button = if stage.find("start-review").is_some() { "start-review" } else { "launch-review" };
    stage.click(button);
    stage.wait(PAUSE);
}

fn near_the_limit() -> Demo {
    let mut demo = Demo::new();
    if let Some(five_hours) = &mut demo.limits.five_hours {
        five_hours.percent = 82.;
    }
    demo
}
