//! The texts that the app writes, with the changes of the user and their problems.

use super::{Page, Screen};
use crate::{client::Ask as _, go::Section};
use demo::Demo;
use protocol::{Command, Refusal, RefusalCode};
use stage::Stage;
use std::time::Duration;
use ui::prelude::ElementId;

const PAUSE: Duration = Duration::from_millis(60);
const LOAD: Duration = Duration::from_millis(400);

pub fn all() -> Vec<Screen> {
    let page: fn() -> Page = || Page::Settings(Section::Texts);
    let screen = |name, steps: fn(&mut Stage)| Screen { steps, ..Screen::new(name, page, Vec::new()) };
    let failed = || {
        let mut demo = Demo::new();
        demo.twist.no_prompts = Some(Refusal::new(RefusalCode::Failed, "prompts/review.md: permission denied"));
        demo
    };
    vec![
        screen("texts", |_| {}),
        screen("texts-review", |stage| show(stage, "review")),
        screen("texts-own", |stage| show(stage, "shorten")),
        screen("texts-draft", |stage| {
            show(stage, "shorten");
            write(stage, "Keep the tone of the message.");
            show(stage, "review");
            write(stage, "Skip the generated files.\n\n");
        }),
        screen("texts-problem", |stage| {
            show(stage, "message");
            write(stage, "Answer in {{lang}}.\n");
        }),
        screen("texts-missing", |stage| {
            show(stage, "shorten");
            stage.click("text");
            stage.press("ctrl-a");
            stage.write("Write less.");
        }),
        screen("texts-differences", |stage| {
            show(stage, "shorten");
            compare(stage);
        }),
        screen("texts-repo", |stage| {
            show(stage, "review");
            scope(stage, 2);
        }),
        screen("texts-repo-new", |stage| {
            show(stage, "review");
            scope(stage, 4);
        }),
        screen("texts-repo-differences", |stage| {
            show(stage, "review");
            scope(stage, 2);
            compare(stage);
        }),
        screen("texts-scopes", |stage| {
            show(stage, "review");
            stage.click("scope");
        }),
        screen("texts-moved", |stage| {
            show(stage, "shorten");
            write(stage, "Keep the tone of the message.");
            let text = "Cut half of the words.\n\n{{message}}\n".to_string();
            let saved = Command::SavePrompt { key: "shorten".into(), repo: None, text };
            stage.update(|cx| cx.command(saved));
            stage.wait(PAUSE);
        }),
        screen("texts-tool", |stage| show(stage, "tool.name_thread")),
        Screen { scene: failed, ..screen("texts-failed", |stage| stage.wait(LOAD)) },
    ]
}

fn show(stage: &mut Stage, key: &str) {
    let id = ElementId::from(ui::prelude::SharedString::from(format!("prompt-{key}")));
    stage.reach("prompts", id.clone());
    stage.click(id);
    stage.wait(PAUSE);
}

/// Writes at the start of the text.
fn write(stage: &mut Stage, text: &str) {
    stage.click("text");
    stage.press("ctrl-home");
    stage.write(text);
}

fn compare(stage: &mut Stage) {
    stage.click(ElementId::NamedInteger("text-view".into(), 1));
    stage.wait(PAUSE);
}

fn scope(stage: &mut Stage, index: u64) {
    stage.click("scope");
    stage.click(ElementId::NamedInteger("scopes".into(), index));
    stage.wait(PAUSE);
}
