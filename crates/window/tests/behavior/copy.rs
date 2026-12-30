//! A message of the user and a text of Claude copy as they were written.
#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::{clipboard, label, open, replica, text};
use protocol::StepBody;
use std::time::Duration;
use ui::prelude::ElementId;

const SHOWN: &str = "Support bot, truncated pages";

/// A text and the ids of the part that shows it and of its copy button, which shows under the mouse.
type Copyable = (ElementId, ElementId, String);

/// The last message of the user and the last text of Claude, in the thread of this title.
fn texts(stage: &mut stage::Stage, title: &str) -> (Copyable, Copyable) {
    replica(stage, |replica| {
        let shown = replica.threads.values().find(|thread| thread.title == title).unwrap();
        let open = &replica.open[&shown.id];
        let (at, turn) = open.turns.iter().rev().find(|(_, turn)| !turn.text.is_empty()).unwrap();
        let you = (("you", *at as usize).into(), text(format!("copy-{at}-{}", u32::MAX)), turn.text.clone());
        let say = open.turns.iter().rev().find_map(|(at, turn)| {
            open.steps.get(&turn.id)?.iter().rev().find_map(|(step, found)| match &found.body {
                StepBody::Say { text: said, .. } => {
                    Some((text(format!("say-{at}-{step}")), text(format!("copy-{at}-{step}")), said.clone()))
                }
                _ => None,
            })
        });
        (you, say.unwrap())
    })
}

/// The list draws only what the screen shows, so the thread goes up until the part is there.
fn into_view(stage: &mut stage::Stage, id: &ElementId) {
    for _ in 0..60 {
        if stage.find(id.clone()).is_some_and(|found| found.visible()) {
            return;
        }
        stage.scroll("log", -5.);
    }
    panic!("{id} never shows");
}

#[test]
fn a_message_copies_as_it_was_written() {
    let mut stage = open("thread");
    let ((message, you, typed), (answer, say, written)) = texts(&mut stage, SHOWN);

    into_view(&mut stage, &message);
    stage.hover(message);
    stage.click(you.clone());
    assert_eq!(clipboard(&mut stage), typed);
    assert_eq!(label(&mut stage, you.clone()), "Copied");

    into_view(&mut stage, &answer);
    stage.hover(answer);
    stage.click(say.clone());
    assert_eq!(clipboard(&mut stage), written, "the Markdown of Claude stays");
    assert_eq!(label(&mut stage, say.clone()), "Copied");

    stage.wait(Duration::from_secs(3));
    assert_eq!(label(&mut stage, say), "Copy");
    assert_eq!(label(&mut stage, you), "Copy");
}

#[test]
fn a_code_block_copies_its_code() {
    let mut stage = open("chat-code");
    let copy = ElementId::from("copy-code");
    let (_, (answer, ..)) = texts(&mut stage, "App spec");
    assert!(!stage.find(copy.clone()).unwrap().visible(), "the code has its corner to itself");
    stage.hover(answer);
    assert!(stage.find(copy.clone()).unwrap().visible(), "the button shows under the mouse");
    stage.click(copy.clone());
    assert_eq!(clipboard(&mut stage), "type Card = {\n  path: string;\n  added: number;\n  removed: number;\n};");
    assert_eq!(label(&mut stage, copy), "Copied");
}

#[test]
fn a_pasted_image_goes_with_the_message() {
    use ui::prelude::{ClipboardItem, Image, ImageFormat};
    let mut stage = open("thread");
    let png = Image::from_bytes(ImageFormat::Png, vec![137, 80, 78, 71, 13, 10, 26, 10]);
    stage.update(|cx| cx.write_to_clipboard(ClipboardItem::from(png)));
    stage.press("ctrl-v");
    stage.wait(Duration::from_millis(200));
    assert!(stage.find(("chip", 0usize)).is_some(), "the image is a chip of the message");

    stage.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("some text".into())));
    stage.press("ctrl-v");
    stage.wait(Duration::from_millis(60));
    assert!(stage.find(("chip", 1usize)).is_none(), "a text goes in the message");
}
