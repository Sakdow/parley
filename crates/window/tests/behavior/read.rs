//! A click on what Claude read outside the repositories shows it under the line: the image, or all the text.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use demo::Demo;
use protocol::{Command, Detail};
use stage::Stage;
use ui::prelude::*;
use window::{Page, Shell, screens};

/// The lines of the thread: an image that the app did not keep, an image, and a log of 2 000 lines.
const LOST: usize = 0;
const IMAGE: usize = 1;
const LOG: usize = 2;

fn thread() -> Stage {
    let mut stage = Stage::new(Look::default()).expect("a stage");
    stage.update(|cx| screens::install(Demo::read_files(), cx));
    let page = Page::Thread("th_read".into());
    stage.open(stage::SIZE, |window, cx| Shell::new(None, Some(page), window, cx)).expect("the window opens");
    stage.wait(ANSWER);
    stage
}

fn with_the_steps_open() -> Stage {
    let mut stage = thread();
    stage.click(("work", 1usize));
    stage.wait(EFFECT);
    stage
}

fn click(stage: &mut Stage, step: usize) {
    stage.click(("step", step));
    stage.wait(EFFECT);
}

#[test]
fn a_click_shows_the_image_and_a_second_click_hides_it() {
    let mut stage = with_the_steps_open();
    assert!(!is_there(&mut stage, "picture"));
    click(&mut stage, IMAGE);
    assert_eq!(label(&mut stage, "picture"), "Image");
    assert!(is_there(&mut stage, "picture-facts"));
    click(&mut stage, IMAGE);
    assert!(!is_there(&mut stage, "picture"));
}

#[test]
fn an_image_that_the_app_did_not_keep_opens_no_picture() {
    let mut stage = with_the_steps_open();
    click(&mut stage, LOST);
    assert!(!is_there(&mut stage, "picture"));
    assert!(!is_there(&mut stage, "whole"), "the mark of the image is not a text");
}

#[test]
fn a_long_text_opens_to_its_last_line() {
    let mut stage = with_the_steps_open();
    click(&mut stage, LOG);
    assert_eq!(label(&mut stage, "whole"), "Show 2000 lines", "all of it, and not its first kilobytes");
    stage.click("whole");
    stage.wait(EFFECT);
    stage.click("to-end");
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, "whole"), "Collapse");
}

#[test]
fn the_full_detail_shows_the_start_of_a_text_and_an_image_after_a_click() {
    let mut stage = thread();
    let mut settings = replica(&mut stage, |replica| replica.settings.clone());
    settings.detail = Detail::Full;
    command(&mut stage, Command::UpdateSettings(settings.into()));
    assert_eq!(label(&mut stage, "whole"), "Show all", "the count of the lines is not known");
    assert!(!is_there(&mut stage, "picture"));
    click(&mut stage, IMAGE);
    assert!(is_there(&mut stage, "picture"));
}
