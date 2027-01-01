//! The states of “Setup”: a new computer, a ready one, the toast at start and the first start.

use super::{Page, Screen};
use crate::go::Section;
use demo::Demo;
use stage::Stage;

pub fn all() -> Vec<Screen> {
    let screen = |name, page: fn() -> Page, scene: fn() -> Demo, steps: fn(&mut Stage)| Screen {
        scene,
        steps,
        ..Screen::new(name, page, Vec::new())
    };
    vec![
        screen("setup", || Page::Settings(Section::Setup), Demo::unset, |_| {}),
        screen("setup-ready", || Page::Settings(Section::Setup), Demo::new, |_| {}),
        screen("setup-asked", || Page::Thread("th_bug".into()), Demo::unset, |_| {}),
        screen("welcome-first", || Page::Welcome, Demo::empty, |_| {}),
    ]
}
