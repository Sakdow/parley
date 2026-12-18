//! The states of the dialog that starts a review: the objectives, what the user changes in them, and the text for
//! Claude.

use super::{
    Page, Screen,
    reviews::{PAUSE, command, snapshot},
};
use demo::Demo;
use protocol::*;
use stage::Stage;
use ui::prelude::ElementId;

pub fn all() -> Vec<Screen> {
    let review: fn() -> Page = || Page::Review("pr_7".into());
    let other: fn() -> Page = || Page::Review("pr_12".into());
    let screen = |name, page: fn() -> Page, scene: fn() -> Demo, steps: fn(&mut Stage)| Screen {
        scene,
        steps,
        ..Screen::new(name, page, Vec::new())
    };
    vec![
        screen("launch-many", review, Demo::new, |stage| {
            open(stage);
            stage.click(("objective", 3usize));
            stage.click(("objective", 4usize));
            stage.press("up");
        }),
        screen("launch-own", review, Demo::new, |stage| {
            open(stage);
            stage.click(("objective", 1usize));
            stage.press("up");
            stage.press("up");
            stage.write("Une page vide ne casse pas l’import");
        }),
        screen("launch-limits", review, near_the_limit, open),
        screen("launch-remove", review, Demo::new, |stage| {
            open(stage);
            stage.press("down");
            stage.press("delete");
        }),
        screen("launch-hover", review, Demo::new, |stage| {
            open(stage);
            stage.hover(("objective", 0usize));
        }),
        screen("launch-hover-app", review, Demo::new, |stage| {
            open(stage);
            stage.hover(("objective", 2usize));
        }),
        screen("launch-failed", review, no_templates, open),
        screen("launch-long", review, own_templates, open),
        screen("launch-edit", review, Demo::new, |stage| {
            open(stage);
            edit(stage, 2);
        }),
        screen("launch-edit-changed", review, Demo::new, |stage| {
            let title = "La description ne promet rien de plus que le code".to_string();
            let detail = "Prends chaque phrase de la description.\nCherche la ligne qui la rend vraie.".to_string();
            command(stage, Command::SaveObjective { key: Some("truth".into()), title, detail });
            open(stage);
            edit(stage, 2);
        }),
        screen("launch-hidden", review, hidden, open),
        screen("launch-hidden-open", review, hidden, |stage| {
            open(stage);
            stage.click("hidden");
        }),
        screen("launch-hidden-all", review, all_hidden, open),
        screen("launch-text", review, Demo::new, open_text),
        screen("launch-text-changed", review, Demo::new, |stage| {
            open_text(stage);
            change(stage);
        }),
        screen("launch-text-problem", review, Demo::new, |stage| {
            open_text(stage);
            write(stage, "Réponds en {{langue}}.\n");
        }),
        screen("launch-text-empty", review, Demo::new, |stage| {
            open_text(stage);
            replace(stage, "Relis cette PR : {{pull}}");
        }),
        screen("launch-text-missing", review, Demo::new, |stage| {
            open_text(stage);
            replace(stage, "Relis cette PR et prouve ceci :\n\n{{objectives}}");
        }),
        screen("launch-text-preview", review, Demo::new, |stage| {
            open(stage);
            stage.click(("objective", 3usize));
            stage.click("sent");
            stage.wait(PAUSE);
            preview(stage);
        }),
        screen("launch-text-preview-failed", review, no_preview, |stage| {
            open_text(stage);
            preview(stage);
        }),
        screen("launch-text-repo", other, Demo::new, open_text),
        screen("launch-text-repo-preview", other, Demo::new, |stage| {
            open_text(stage);
            preview(stage);
        }),
        screen("launch-text-leave", review, Demo::new, |stage| {
            open_text(stage);
            change(stage);
            stage.press("escape");
        }),
        screen("launch-text-once", review, Demo::new, |stage| {
            open_text(stage);
            change(stage);
            stage.click("sent-once");
        }),
        screen("launch-text-failed", review, no_texts, open_text),
    ]
}

/// A review without a conversation starts from its overview, the others from the panel.
fn open(stage: &mut Stage) {
    let button = if stage.find("start-review").is_some() { "start-review" } else { "launch-review" };
    stage.click(button);
    stage.wait(PAUSE);
}

/// The buttons of an objective show under the pointer.
fn edit(stage: &mut Stage, index: usize) {
    stage.hover(("objective", index));
    stage.click(("edit", index));
}

fn open_text(stage: &mut Stage) {
    open(stage);
    stage.click("sent");
    stage.wait(PAUSE);
}

fn preview(stage: &mut Stage) {
    stage.click(ElementId::NamedInteger("sent-view".into(), 1));
    stage.wait(PAUSE);
}

/// Writes at the start of the text.
fn write(stage: &mut Stage, text: &str) {
    stage.click("text");
    stage.press("ctrl-home");
    stage.write(text);
}

fn change(stage: &mut Stage) {
    write(stage, "Cette PR part ce soir. Dis d’abord ce qui bloque.\n\n");
}

fn replace(stage: &mut Stage, text: &str) {
    stage.click("text");
    stage.press("ctrl-a");
    stage.write(text);
}

fn near_the_limit() -> Demo {
    let mut demo = Demo::new();
    if let Some(five_hours) = &mut demo.limits.five_hours {
        five_hours.percent = 82.;
    }
    demo
}

fn no_templates() -> Demo {
    let mut demo = Demo::new();
    demo.twist.no_templates = Some(Refusal::new(RefusalCode::Failed, "the store is locked"));
    demo
}

fn no_texts() -> Demo {
    let mut demo = Demo::new();
    demo.twist.no_prompts = Some(Refusal::new(RefusalCode::Failed, "prompts/review.md: permission denied"));
    demo
}

fn no_preview() -> Demo {
    let mut demo = Demo::new();
    demo.twist.no_preview = Some(Refusal::new(RefusalCode::NotFound, "this pull request does not exist"));
    demo
}

fn hide(keys: &[&str]) -> Demo {
    let mut demo = Demo::new();
    if let Some(mut settings) = snapshot(&mut demo).map(|snapshot| snapshot.settings) {
        settings.review.hidden = keys.iter().map(ToString::to_string).collect();
        demo.put(Change::Settings(settings.into()));
    }
    demo
}

fn hidden() -> Demo {
    hide(&["doc", "tests"])
}

fn all_hidden() -> Demo {
    hide(&["own-readers", "truth", "doc", "tests", "general"])
}

/// More objectives than the dialog can show, with long sentences.
fn own_templates() -> Demo {
    let mut demo = Demo::new();
    for index in 0..14_u32 {
        let key = format!("own-{index}");
        let title =
            format!("Une page du wiki avec {index} tableaux garde toutes ses lignes et tous ses liens après l’import");
        let detail =
            "Compare le texte de la page avec les morceaux, dans le code et dans les tests du repo".to_string();
        demo.put(Change::Template(
            key.clone(),
            ObjectiveTemplate { key, title, detail, builtin: false, changed: false, uses: index },
        ));
    }
    demo
}
