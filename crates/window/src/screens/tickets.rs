//! The tickets: the list, a ticket before Claude starts, its steps, and the settings of the tracker.

use super::{Page, Screen, snapshot};
use crate::go::Section;
use demo::Demo;
use protocol::*;
use stage::Stage;
use std::time::Duration;

const PAUSE: Duration = Duration::from_millis(60);
/// The time that the tracker takes to answer.
const LOAD: Duration = Duration::from_millis(500);

pub fn all() -> Vec<Screen> {
    let screen = |name, page: fn() -> Page, scene: fn() -> Demo, steps: fn(&mut Stage)| Screen {
        scene,
        steps,
        ..Screen::new(name, page, Vec::new())
    };
    let list = |name, scene, steps| screen(name, || Page::Tickets, scene, steps);
    let ticket = |name, steps| screen(name, bug, Demo::new, steps);
    let settings = |name, scene, steps| screen(name, || Page::Settings(Section::Tickets), scene, steps);
    vec![
        list("tickets", Demo::new, |_| {}),
        list("tickets-many", many, |stage| {
            stage.press("down");
            stage.press("down");
        }),
        list("tickets-search", Demo::new, |stage| stage.write("order")),
        list("tickets-nothing", Demo::new, |stage| stage.write("invoice")),
        list("tickets-team", Demo::new, |stage| tab(stage, 1)),
        list("tickets-team-many", many, |stage| tab(stage, 1)),
        list("tickets-late", Demo::new, |stage| tab(stage, 2)),
        list("tickets-others", Demo::new, |stage| tab(stage, 3)),
        list("tickets-unassigned", Demo::new, |stage| {
            tab(stage, 1);
            stage.click(("ticket-filter", 2usize));
        }),
        list("tickets-sprints", Demo::new, |stage| {
            tab(stage, 1);
            stage.click("sprint");
        }),
        list("tickets-many-teams", many_teams, |stage| tab(stage, 1)),
        list("tickets-between", other_teams, |stage| tab(stage, 1)),
        list("tickets-kanban", other_teams, |stage| tab(stage, 2)),
        list("tickets-closed", other_teams, |stage| tab(stage, 3)),
        list("tickets-follow", Demo::new, |stage| {
            stage.wait(LOAD);
            stage.click("follow-team");
            stage.wait(LOAD);
        }),
        list("tickets-alone", alone, |stage| stage.wait(LOAD)),
        list("tickets-link", Demo::new, |stage| {
            stage.write("https://tracker.atelier.test/browse/SHOP-7");
            stage.wait(LOAD);
        }),
        list("tickets-status", Demo::new, |stage| stage.click(id("ticket-STORE-214-state"))),
        list("tickets-refused", refused, |stage| {
            command(stage, Command::CheckTickets);
            stage.wait(LOAD);
        }),
        list("tickets-none", no_tracker, |stage| stage.wait(LOAD)),
        ticket("ticket", |_| {}),
        ticket("ticket-end", |stage| stage.click("fact-comments")),
        ticket("ticket-history", |stage| {
            stage.click("fact-comments");
            stage.wait(PAUSE);
            stage.click(("ticket-story", 1usize));
        }),
        ticket("ticket-comment", |stage| {
            stage.click("write-comment");
            stage.write("The guide `returns.md` stops at its second part too.");
            stage.press("ctrl-enter");
        }),
        ticket("ticket-mention", |stage| {
            stage.click("write-comment");
            stage.write("The guide stops at its second part too.");
            stage.wait(LOAD);
            stage.click("call-person");
        }),
        ticket("ticket-answered", |stage| {
            stage.click(("question", 0usize));
            stage.write("Keep the limit. Tell when a guide passes it.");
        }),
        ticket("ticket-status", |stage| stage.click("ticket-status")),
        ticket("ticket-people", |stage| stage.click("field-assignee")),
        ticket("ticket-steps", open_steps),
        ticket("ticket-steps-none", |stage| {
            open_steps(stage);
            stage.click(("step-lists", StepList::all_of_the_app().len()));
        }),
        ticket("ticket-step", |stage| {
            open_steps(stage);
            stage.click(id("step-1"));
        }),
        ticket("ticket-step-add", |stage| {
            open_steps(stage);
            stage.click("add-step");
        }),
        screen(
            "ticket-repos",
            || Page::Ticket("ticket_STORE-221".into()),
            Demo::new,
            |stage| stage.click("ticket-repo"),
        ),
        screen("ticket-taken", || Page::Ticket("ticket_STORE-209".into()), Demo::new, |_| {}),
        screen("ticket-closed", || Page::Ticket("ticket_STORE-201".into()), Demo::new, |_| {}),
        settings("settings-tickets", Demo::new, |stage| {
            stage.reach("section", "check-tracker");
            stage.click("check-tracker");
            stage.wait(LOAD);
        }),
        settings("settings-tickets-connection", Demo::new, |stage| {
            stage.reach("section", "change-tracker");
            stage.click("change-tracker");
            stage.wait(LOAD);
        }),
        settings("settings-tickets-move", Demo::new, |stage| {
            stage.wait(LOAD);
            stage.reach("section", "move-merged");
            stage.click("move-start");
        }),
        settings("settings-tickets-token", no_tracker, |stage| stage.click("tracker-token")),
        settings("settings-tickets-teams", Demo::new, |stage| {
            stage.wait(LOAD);
            stage.reach("section", "add-team");
        }),
        settings("settings-tickets-follow", other_teams, |stage| {
            stage.wait(LOAD);
            stage.reach("section", "add-team");
            stage.click("add-team");
            stage.wait(LOAD);
        }),
    ]
}

fn bug() -> Page {
    Page::Ticket("ticket_STORE-214".into())
}

fn id(text: &'static str) -> ui::prelude::SharedString {
    text.into()
}

fn command(stage: &mut Stage, command: Command) {
    use crate::client::Ask as _;
    stage.update(|cx| cx.command(command));
}

fn tab(stage: &mut Stage, index: usize) {
    stage.wait(LOAD);
    stage.click(("tickets-tab", index));
    stage.wait(PAUSE);
}

fn open_steps(stage: &mut Stage) {
    stage.click(("ticket-tabs", 1usize));
    stage.wait(PAUSE);
}

/// Each group has many tickets, so the list scrolls.
fn many() -> Demo {
    let mut demo = Demo::new();
    let known = snapshot(&mut demo).tickets;
    for copy in 1..=30 {
        for ticket in &known {
            let key = format!("{}{copy:02}", ticket.key);
            let ticket = Ticket { id: format!("ticket_{key}").into(), key, pinned: false, ..ticket.clone() };
            demo.put(Change::Ticket(Box::new(ticket)));
        }
    }
    demo
}

/// The user follows these boards and no other one.
fn following(mut demo: Demo, teams: &[(u64, &str)]) -> Demo {
    let mut settings = snapshot(&mut demo).settings;
    let team = |(id, name): &(u64, &str)| TrackerTeam { id: *id, name: (*name).into() };
    settings.tracker.teams = teams.iter().map(team).collect();
    demo.put(Change::Settings(settings.into()));
    demo
}

/// One team between two sprints, one without sprints and one that the tracker refuses.
fn other_teams() -> Demo {
    following(Demo::new(), &[(3, "Lab"), (4, "Support"), (5, "Archive")])
}

/// As many teams as the settings keep, with long names.
fn many_teams() -> Demo {
    let names = [
        "Checkout and payment",
        "Warehouse of the north",
        "Lab",
        "Support",
        "Archive",
        "Search and discovery",
        "Delivery promises",
        "Mobile application",
        "Customer accounts",
        "Design system",
        "Data platform",
        "Returns",
    ];
    let teams: Vec<(u64, &str)> = (1..).zip(names).collect();
    following(Demo::new(), &teams)
}

/// No team, and no ticket.
fn alone() -> Demo {
    let mut demo = Demo::new();
    for ticket in snapshot(&mut demo).tickets {
        demo.put(Change::TicketGone(ticket.id));
    }
    following(demo, &[])
}

fn refused() -> Demo {
    let mut demo = Demo::new();
    let why = "Jira refused the token. Change it in the settings.";
    demo.twist.tracker_fails = Some(Refusal::new(RefusalCode::NotConfigured, why));
    demo
}

fn no_tracker() -> Demo {
    let mut demo = Demo::new();
    let known = snapshot(&mut demo);
    for ticket in known.tickets {
        demo.put(Change::TicketGone(ticket.id));
    }
    let settings = Settings { tracker: TrackerSettings::default(), ..known.settings };
    demo.put(Change::Settings(settings.into()));
    demo
}
