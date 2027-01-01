//! The states of the palette, of “Claude’s context”, of “Ship” and of the image viewer.

use super::{Page, Screen, settings_of, snapshot};
use crate::{
    client::Ask as _,
    go::{Open, Overlay, PaletteMode},
};
use demo::Demo;
use protocol::{Change, Command, DeliveryKind, DeliveryPlan, DeliveryRisk, RepoDelivery, ReviewerState};
use stage::Stage;
use std::time::Duration;
use ui::prelude::ElementId;

const ANSWER: Duration = Duration::from_millis(60);
const LOAD: Duration = Duration::from_millis(400);

pub fn all() -> Vec<Screen> {
    let screen = |name, overlay: Overlay, scene: fn() -> Demo, steps: fn(&mut Stage)| Screen {
        scene,
        steps,
        ..Screen::new(name, || Page::Thread("th_bug".into()), vec![Box::new(Open(overlay))])
    };
    let palette = |name, mode, steps| screen(name, Overlay::Palette(mode), Demo::new, steps);
    let ask = |name, steps| Screen { steps, ..Screen::new(name, || Page::Work, vec![Box::new(Open(Overlay::Ask))]) };
    vec![
        ask("ask-ticket", |stage| write(stage, "STORE-214")),
        ask("ask-unknown", |stage| write(stage, "STORE-999")),
        ask("ask-place", |stage| {
            write(stage, "Write a message to the team");
            stage.click("place");
            stage.wait(ANSWER);
        }),
        palette("palette-typed", PaletteMode::All, |stage| write(stage, "pa")),
        palette("palette-nothing", PaletteMode::All, |stage| write(stage, "zzz")),
        palette("palette-none", PaletteMode::Files, |stage| write(stage, "zzz")),
        palette("palette-recent", PaletteMode::Files, |_| {}),
        palette("palette-files", PaletteMode::Files, |stage| write(stage, "search.t")),
        palette("palette-text", PaletteMode::Text, |stage| write(stage, "client")),
        screen("palette-many", Overlay::Palette(PaletteMode::Text), many_files, |stage| write(stage, "te")),
        screen("tray-skills", Overlay::Tray, Demo::new, |stage| find_skill(stage, "writ")),
        screen("tray-none", Overlay::Tray, Demo::new, |stage| find_skill(stage, "zzz")),
        screen("tray-full", Overlay::Tray, Demo::full_context, |_| {}),
        screen("deliver-texts", Overlay::Deliver, Demo::new, |stage| {
            stage.click(("files", 0usize));
        }),
        screen("deliver-risks", Overlay::Deliver, risky, |_| {}),
        screen("deliver-secret", Overlay::Deliver, secret, |_| {}),
        screen("deliver-repos", Overlay::Deliver, two_repos, |_| {}),
        screen("deliver-no-token", Overlay::Deliver, no_token, |_| {}),
        screen("deliver-again", Overlay::Deliver, again, |_| {}),
        screen("deliver-nothing", Overlay::Deliver, nothing, |_| {}),
        screen("deliver-running", Overlay::Deliver, Demo::new, |stage| send(stage, 900)),
        screen("deliver-checks", Overlay::Deliver, Demo::new, |stage| send(stage, 2_200)),
        screen("deliver-done", Overlay::Deliver, Demo::new, |stage| send(stage, 5_000)),
        screen("deliver-failed", Overlay::Deliver, refused_push, |stage| send(stage, 5_000)),
        screen("deliver-red", Overlay::Deliver, red_checks, |stage| send(stage, 5_000)),
        screen("chat-ci-running", Overlay::Deliver, Demo::new, |stage| leave(stage, 2_200)),
        screen("chat-ci", Overlay::Deliver, red_checks, |stage| leave(stage, 5_000)),
        screen("chat-sent", Overlay::Deliver, Demo::new, |stage| leave(stage, 5_000)),
        screen("chat-read", Overlay::Deliver, read_by_colleagues, |stage| leave(stage, 5_000)),
        screen("chat-merged", Overlay::Deliver, Demo::new, |stage| {
            leave(stage, 5_000);
            merge(stage);
            stage.wait(Duration::from_secs(7));
        }),
        screen("chat-push-failed", Overlay::Deliver, refused_push, |stage| leave(stage, 5_000)),
        screen("tray-rules", Overlay::Tray, Demo::new, |stage| stage.click("mine")),
        Screen {
            scene: Demo::read_files,
            steps: open_image,
            ..Screen::new("image-viewer", || Page::Thread("th_read".into()), Vec::new())
        },
    ]
}

/// The image that Claude read, from the steps of the thread.
fn open_image(stage: &mut Stage) {
    for target in [ElementId::from(("work", 1usize)), ("step", 1usize).into(), "picture".into()] {
        stage.click(target);
        stage.wait(LOAD);
    }
}

fn write(stage: &mut Stage, text: &str) {
    stage.write(text);
    stage.wait(ANSWER);
}

fn find_skill(stage: &mut Stage, text: &str) {
    stage.click("more-skills");
    write(stage, text);
}

fn send(stage: &mut Stage, time: u64) {
    stage.click("deliver-now");
    stage.wait(Duration::from_millis(time));
}

/// The delivery goes on in the thread, after the sheet closes.
fn leave(stage: &mut Stage, time: u64) {
    send(stage, time);
    stage.press("escape");
    stage.wait(Duration::from_millis(60));
}

/// The user merges the pull request that the delivery opened.
pub fn merge(stage: &mut Stage) {
    stage.update(|cx| {
        let opened = cx.replica().pulls.values().find(|pull| pull.url.ends_with("/nodes/pulls/4"));
        if let Some(pull) = opened.map(|pull| pull.id.clone()) {
            cx.command(Command::MergePull { pull });
        }
    });
}

fn with(change: impl FnOnce(&mut demo::Twist)) -> Demo {
    let mut demo = Demo::new();
    change(&mut demo.twist);
    demo
}

fn not_tested() -> DeliveryRisk {
    DeliveryRisk::NotTested { repo: "repo_nodes".into() }
}

fn conflict() -> DeliveryRisk {
    let paths = ["search/db.ts", "search/operations.ts", "search/page.ts"].map(String::from).into();
    DeliveryRisk::Conflict { repo: "repo_nodes".into(), paths }
}

fn risky() -> Demo {
    with(|twist| twist.plan = Some(|plan| plan.risks = vec![not_tested(), conflict()]))
}

fn secret() -> Demo {
    let change = |plan: &mut DeliveryPlan| {
        let (repo, path, what) = ("repo_nodes".into(), "search/db.ts".into(), "password".into());
        plan.risks = vec![DeliveryRisk::Secret { repo, path, line: 43, what }, not_tested(), conflict()];
    };
    with(|twist| twist.plan = Some(change))
}

fn nothing() -> Demo {
    with(|twist| twist.plan = Some(|plan| plan.repos.clear()))
}

/// The module goes first, so its parent can point to the new commit.
fn two_repos() -> Demo {
    let change = |plan: &mut DeliveryPlan| {
        let module = plan.repos[0].clone();
        plan.repos.push(RepoDelivery {
            repo: "repo_stack".into(),
            files: vec!["compose.yaml".into()],
            moved: 0,
            commit: Some("chore(search): keep the whole page".into()),
            parent: None,
            ..module
        });
    };
    with(|twist| twist.plan = Some(change))
}

fn no_token() -> Demo {
    let mut demo = with(|twist| twist.plan = Some(|plan| plan.repos[0].pull = None));
    let mut settings = settings_of(&mut demo);
    settings.forge.has_token = false;
    demo.put(Change::Settings(settings.into()));
    demo
}

/// The branch of the thread has an open pull request.
fn again() -> Demo {
    let mut demo = with(|twist| twist.plan = Some(|plan| (plan.repos[0].pull, plan.repos[0].push) = (None, true)));
    let nodes = snapshot(&mut demo).pulls.into_iter().find(|pull| pull.mine && pull.slug.ends_with("/nodes"));
    if let Some(mut pull) = nodes {
        pull.head.branch = "fix/whole-page".into();
        demo.put(Change::Pull(pull.into()));
    }
    demo
}

fn refused_push() -> Demo {
    let reason = "! [rejected] fix/whole-page -> fix/whole-page (non-fast-forward). The tip of your current branch is \
                  behind its remote counterpart.";
    with(|twist| twist.step_fails = Some((DeliveryKind::Push, reason.into())))
}

fn read_by_colleagues() -> Demo {
    with(|twist| twist.opinions = vec![("sacha", ReviewerState::Commented), ("camille", ReviewerState::Approved)])
}

fn red_checks() -> Demo {
    with(|twist| twist.step_fails = Some((DeliveryKind::Follow, "integration / postgres Failing after 1m 12s".into())))
}

fn many_files() -> Demo {
    with(|twist| twist.copies = 60)
}
