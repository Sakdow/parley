//! The main screens against their saved images. `./dev images` saves them again.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use std::path::Path;
use ui::Look;
use window::screens;

/// One screen for each mockup of the design. The other states have their own tests.
const MAIN: [&str; 37] = [
    "thread",
    "working",
    "reviews",
    "review",
    "review-mine",
    "review-pull",
    "review-wide",
    "ask",
    "settings",
    "faults",
    "limits",
    "palette",
    "tray",
    "launch",
    "deliver",
    "rule",
    "file",
    "folder",
    "page",
    "diagram",
    "image",
    "settings-memory",
    "setup",
    "works",
    "tickets",
    "ticket",
    "step-all",
    "step-code",
    "questions",
    "agents",
    "agents-profiles",
    "agents-steps",
    "code",
    "worktrees",
    "review-map",
    "review-read",
    "image-viewer",
];

#[test]
fn the_main_screens_look_the_same_in_dark() {
    look_the_same("dark", true);
}

#[test]
fn the_main_screens_look_the_same_in_light() {
    look_the_same("light", false);
}

fn look_the_same(theme: &str, dark: bool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = root.join("../../target/images");
    let all = screens::all();
    let mut changed = Vec::new();
    for name in MAIN {
        let screen = all.iter().find(|screen| screen.name == name).unwrap_or_else(|| panic!("no screen {name}"));
        let image = screen.open(Look { dark, ..Look::default() }).unwrap().image().unwrap();
        let saved = root.join(format!("tests/images/{name}-{theme}.png"));
        changed.extend(stage::check_image(&saved, &image, &out).err().map(|error| error.to_string()));
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
