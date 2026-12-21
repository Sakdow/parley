//! Each named screen takes random clicks, keys and text from a fixed seed. No screen may stop. A stop prints the seed
//! and the steps before it, so `MONKEY_SEED=<seed>` plays the same run again.
//!
//! It takes minutes, so `./dev check` runs it and the CI does not.
#![allow(clippy::unwrap_used, reason = "a test stops at the first error")]

use gpui_kit::{
    Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point, Role,
    base::test_support,
    point,
    test::{ElementSnapshot, TestWindowExt as _},
};
use std::{
    any::Any,
    panic::{self, AssertUnwindSafe},
};
use ui::prelude::*;
use window::screens;

const STEPS: usize = 40;
const KEYS: [&str; 14] = [
    "enter",
    "tab",
    "shift-tab",
    "up",
    "down",
    "left",
    "right",
    "escape",
    "backspace",
    "ctrl-k",
    "ctrl-n",
    "ctrl-e",
    "ctrl-,",
    "ctrl-a",
];
const TEXTS: [&str; 3] = ["a", "fix the test", "é « » \n"];
/// The buttons of the system that a window without a display cannot follow.
const SYSTEM: [&str; 2] = ["minimize", "maximize"];
/// What a user can click, open or type in.
const TARGETS: [Role; 10] = [
    Role::Button,
    Role::Tab,
    Role::CheckBox,
    Role::Switch,
    Role::MenuItem,
    Role::ListItem,
    Role::Link,
    Role::RadioButton,
    Role::TextInput,
    Role::MultilineTextInput,
];

#[test]
#[ignore = "minutes long: ./dev check runs it"]
fn no_screen_stops_under_random_clicks_and_keys() {
    let seed = std::env::var("MONKEY_SEED").ok().and_then(|seed| seed.parse().ok()).unwrap_or(1_u64);
    let mut stops = Vec::new();
    for screen in screens::all() {
        let mut random = Random(seed ^ hash(screen.name));
        let mut steps = Vec::new();
        let run = panic::catch_unwind(AssertUnwindSafe(|| {
            let mut stage = screen.open(Look::default()).unwrap();
            stage.wait(crate::common::ANSWER);
            for _ in 0..STEPS {
                let windows = stage.windows();
                let Some(&newest) = windows.last() else { break };
                // A click can close the window of the steps while another one stays, as a user sees it.
                if stage.window().is_none_or(|window| !windows.contains(&window)) {
                    stage.turn_to(newest);
                }
                steps.push(stage.in_window(|window, cx| act(&mut random, window, cx)));
                stage.wait(crate::common::ANSWER);
            }
        }));
        if let Err(stop) = run {
            stops.push(format!("{}: {}\n  after {}", screen.name, reason(&*stop), steps.join(", ")));
        }
    }
    assert!(stops.is_empty(), "seed {seed}\n{}", stops.join("\n"));
}

/// One step of a user, and its name for the report.
fn act(random: &mut Random, window: &mut Window, cx: &mut App) -> String {
    let size = window.viewport_size();
    let all = test_support::snapshots(window);
    let name = |element: &ElementSnapshot| element.path().last().map(ToString::to_string).unwrap_or_default();
    let system: Vec<_> = all.iter().filter(|element| SYSTEM.contains(&name(element).as_str())).collect();
    match random.below(10) {
        0..6 => {
            let targets: Vec<_> = all
                .iter()
                .filter(|element| element.visible() && element.role().is_some_and(|role| TARGETS.contains(&role)))
                .filter(|element| !system.iter().any(|control| control.path() == element.path()))
                .collect();
            let Some(target) = targets.get(random.below(targets.len().max(1))) else { return "nothing".into() };
            click(window, target.bounds().center(), cx);
            format!("click {}", name(target))
        }
        6 => {
            let at = point(size.width * random.share(), size.height * random.share());
            if system.iter().any(|control| control.bounds().contains(&at)) {
                return "nothing".into();
            }
            click(window, at, cx);
            format!("click at {:.0} {:.0}", f32::from(at.x), f32::from(at.y))
        }
        7 | 8 => {
            let key = KEYS[random.below(KEYS.len())];
            window.press(key, cx);
            format!("key {key}")
        }
        _ => {
            let text = TEXTS[random.below(TEXTS.len())];
            window.input(text, cx);
            format!("text {text:?}")
        }
    }
}

/// A press and a release at the same place, so the element on top gets it, as with a mouse. Without a move, the top
/// bar does not start to move the window, which a window without a display cannot do.
fn click(window: &mut Window, at: Point<Pixels>, cx: &mut App) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    let down = MouseDownEvent { button, position: at, modifiers, click_count: 1, first_mouse: false };
    window.dispatch_event(PlatformInput::MouseDown(down), cx);
    window.render_frame(cx);
    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position: at, modifiers, click_count: 1 }), cx);
    window.render_frame(cx);
}

/// FNV-1a, which does not change with the version of Rust.
fn hash(name: &str) -> u64 {
    name.bytes().fold(0xCBF2_9CE4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3))
}

/// SplitMix64: the same seed gives the same steps on each computer.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, count: usize) -> usize {
        (self.next() % count.max(1) as u64) as usize
    }

    fn share(&mut self) -> f32 {
        (self.next() % 1000) as f32 / 1000.
    }
}

fn reason(stop: &(dyn Any + Send)) -> String {
    let text = stop.downcast_ref::<String>().map(String::as_str).or_else(|| stop.downcast_ref::<&str>().copied());
    text.unwrap_or("a panic").lines().next().unwrap_or_default().to_string()
}
