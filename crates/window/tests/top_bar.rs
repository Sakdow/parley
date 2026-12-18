//! The parts of the top bar never cover each other.

mod common;

use common::open;
use ui::Edition;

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
