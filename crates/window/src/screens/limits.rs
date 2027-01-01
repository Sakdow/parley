//! The states of a limit of the plan: near its end, reached, paid with the credits, then over.

use super::{Page, Screen};
use crate::go::{Open, Overlay};
use demo::Demo;

pub fn all() -> Vec<Screen> {
    let talk: fn() -> Page = || Page::Thread("th_bug".into());
    let stopped: fn() -> Page = || Page::Thread("th_limit".into());
    let panel = |name, page, scene: fn() -> Demo| Screen {
        scene,
        ..Screen::new(name, page, vec![Box::new(Open(Overlay::Limits))])
    };
    let thread = |name, scene: fn() -> Demo| Screen { scene, ..Screen::new(name, stopped, Vec::new()) };
    vec![
        panel("limits-high", talk, high),
        panel("limits-waits", stopped, Demo::limited),
        panel("limits-week", stopped, Demo::week_limited),
        panel("limits-paid", talk, Demo::paid),
        panel("limits-over", stopped, Demo::limit_over),
        panel("limits-back", talk, Demo::back_on_plan),
        thread("chat-limited", Demo::limited),
        thread("chat-limited-silent", Demo::limited_without_end),
        thread("chat-tries", Demo::tries_again),
    ]
}

fn high() -> Demo {
    let mut demo = Demo::new();
    if let Some(five_hours) = &mut demo.limits.five_hours {
        five_hours.percent = 86.;
    }
    demo
}
