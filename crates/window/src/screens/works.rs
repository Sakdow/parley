//! Claude works on a ticket: each step with its result and its part of the conversation, and what opens beside it.

use super::{Page, Screen};
use crate::go::{Go, Target};
use demo::{Demo, Moment};
use protocol::{Change, Timestamp, Workspace, WorkspaceLook};
use stage::Stage;
use std::time::Duration;

/// The time that a change or an agent takes to load.
const LOAD: Duration = Duration::from_millis(500);

pub fn all() -> Vec<Screen> {
    let screen = |name, page: fn() -> Page, scene: fn() -> Demo, steps: fn(&mut Stage)| Screen {
        scene,
        steps,
        ..Screen::new(name, page, Vec::new())
    };
    let at = |name, scene, steps| screen(name, || Page::Ticket("ticket_STORE-214".into()), scene, steps);
    let on = |name, moment: fn() -> Demo| at(name, moment, |stage| stage.wait(LOAD));
    vec![
        on("step-plan", plan),
        on("step-held", Demo::held_on_ticket),
        on("step-review", review),
        on("step-pull", pull),
        at("step-pull-readers", pull, |stage| stage.click("ask-review-pr_41")),
        at("step-pull-merging", pull, |stage| stage.click("merge-now")),
        at("step-pull-later", pull, |stage| {
            stage.click("go-on");
            stage.wait(LOAD);
        }),
        on("step-merged", || Demo::on_ticket(Moment::Merged)),
        at("step-ticket", review, |stage| tab(stage, 0)),
        at("step-old-plan", review, |stage| tab(stage, 1)),
        at("step-code", review, |stage| tab(stage, 2)),
        at("step-tests", review, |stage| tab(stage, 3)),
        at("step-own", pull, |stage| tab(stage, 4)),
        at("step-later", review, |stage| tab(stage, 6)),
        at("step-add", review, |stage| stage.click("add-step")),
        at("step-all", review, |stage| {
            stage.click(("step-part", 1usize));
            stage.wait(LOAD);
        }),
        at("step-redo", review, |stage| {
            tab(stage, 2);
            stage.click("step-again");
        }),
        at("step-agents", review, |stage| {
            stage.click("work-agents");
            stage.wait(LOAD);
        }),
        at("step-questions", review, |stage| {
            stage.click("work-questions");
            stage.wait(LOAD);
        }),
        at("step-file", review, |stage| {
            let file = Target::File { repo: "repo_nodes".into(), path: "search/db.ts".into(), line: Some(121) };
            stage.in_window(|window, cx| window.dispatch_action(Box::new(Go(file)), cx));
            stage.wait(LOAD);
        }),
        at("step-ended", review, |stage| {
            stage.click("ticket-more");
            stage.wait(LOAD);
            stage.click(("ticket-menu", 4usize));
            stage.wait(LOAD);
        }),
        screen("step-criteria", || Page::Ticket("ticket_STORE-221".into()), Demo::on_tickets, |stage| tab(stage, 0)),
        screen("works", || Page::Work, Demo::on_tickets, |_| {}),
        screen("works-tickets", || Page::Work, Demo::on_tickets, |stage| kind(stage, 1)),
        screen("works-reviews", || Page::Work, Demo::on_tickets, |stage| kind(stage, 2)),
        screen("works-threads", || Page::Work, Demo::on_tickets, |stage| kind(stage, 3)),
        screen(
            "works-steps",
            || Page::Work,
            Demo::on_tickets,
            |stage| {
                stage.click(ui::prelude::SharedString::from("steps-ticket_STORE-221-count"));
                stage.wait(LOAD);
            },
        ),
        screen("works-empty", || Page::Work, idle, |stage| stage.wait(LOAD)),
    ]
}

fn plan() -> Demo {
    Demo::on_ticket(Moment::Plan)
}

fn review() -> Demo {
    Demo::on_ticket(Moment::Review)
}

fn pull() -> Demo {
    Demo::on_ticket(Moment::Pull)
}

/// A workspace where nothing started.
fn idle() -> Demo {
    let mut demo = Demo::empty();
    demo.put(Change::Workspace(Workspace {
        id: "ws_support".into(),
        name: "Support".into(),
        repos: Vec::new(),
        opened_at: Timestamp(0),
        look: WorkspaceLook::default(),
    }));
    demo
}

fn kind(stage: &mut Stage, index: usize) {
    stage.click(("kind", index));
    stage.wait(LOAD);
}

fn tab(stage: &mut Stage, index: usize) {
    stage.click(("work-tabs", index));
    stage.wait(LOAD);
}
