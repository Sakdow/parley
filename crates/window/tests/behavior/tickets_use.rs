//! The tickets as a user meets them: the teams, their sprints, the search, the statuses that end a ticket and the keys.

use crate::{
    common::*,
    engine::{Does, Engine},
    sidebar::opened,
};
use demo::{Demo, NOW};
use protocol::{wire::ToEngine, *};
use stage::Stage;
use std::{cell::Cell, collections::BTreeSet, rc::Rc};
use ui::prelude::*;
use window::{
    Page,
    client::{Ask as _, News},
};

const LINK: &str = "https://tracker.atelier.test/browse/SHOP-7";

fn row(key: &str) -> SharedString {
    format!("ticket-{key}").into()
}

fn known(stage: &mut Stage, key: &str) -> Ticket {
    let id = TicketId::from(format!("ticket_{key}"));
    replica(stage, |replica| replica.tickets.get(&id).cloned()).expect("the ticket is in the demo")
}

fn tab(stage: &mut Stage, index: usize) {
    stage.click(("tickets-tab", index));
    stage.wait(ANSWER);
}

fn settings_of(stage: &mut Stage) -> Settings {
    replica(stage, |replica| replica.settings.clone())
}

fn on_page(stage: &mut Stage) -> bool {
    is_there(stage, ("tickets-tab", 0usize))
}

/// The rows of the list that the user can see, from the top.
fn rows(stage: &mut Stage) -> Vec<String> {
    let keys = replica(stage, |replica| replica.tickets.values().map(|ticket| ticket.key.clone()).collect::<Vec<_>>());
    let mut found: Vec<_> = keys
        .into_iter()
        .filter_map(|key| {
            let row = stage.find(row(&key))?;
            row.visible().then(|| (f32::from(row.bounds().top()), key))
        })
        .collect();
    found.sort_by(|one, other| one.0.total_cmp(&other.0));
    found.into_iter().map(|(_, key)| key).collect()
}

/// The tickets and the settings of the demo.
fn data() -> (Vec<Ticket>, Settings) {
    let mut stage = opened(Demo::new(), Page::Tickets);
    replica(&mut stage, |replica| (replica.tickets.values().cloned().collect(), replica.settings.clone()))
}

fn many() -> Demo {
    let mut demo = Demo::new();
    for copy in 1..=30 {
        for ticket in &data().0 {
            let key = format!("{}{copy:02}", ticket.key);
            let ticket = Ticket { id: format!("ticket_{key}").into(), key, pinned: false, ..ticket.clone() };
            demo.put(Change::Ticket(Box::new(ticket)));
        }
    }
    demo
}

fn failed(stage: &mut Stage, engine: &Engine) {
    let refusal = Refusal::new(RefusalCode::Failed, "Jira answers 500.");
    engine.live(stage, Live::TrackerRead(TrackerRead { at: NOW, tickets: 0, refusal: Some(refusal) }));
}

fn no_links(frame: &ToEngine) -> Does {
    match frame {
        ToEngine::Command { command: Command::WatchTicket { .. }, .. } => Does::Waits,
        _ => Does::Answers,
    }
}

#[test]
fn the_arrows_move_in_the_list_after_a_click_on_a_tab() {
    let mut stage = open("tickets");
    tab(&mut stage, 1);
    stage.press("down");
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "ticket"), "the first ticket of the team opens");
}

#[test]
fn the_arrows_move_in_the_list_after_a_click_on_a_filter() {
    let mut stage = open("tickets");
    tab(&mut stage, 1);
    stage.click(("ticket-filter", 2usize));
    stage.wait(ANSWER);
    stage.press("down");
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "ticket"));
}

#[test]
fn a_key_after_a_click_on_a_tab_writes_in_the_search() {
    let mut stage = open("tickets");
    tab(&mut stage, 1);
    tab(&mut stage, 0);
    stage.write("refund");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, row("HELP-219")), "{:?}", rows(&mut stage));
}

#[test]
fn escape_closes_the_menu_of_the_sprint_and_the_arrows_still_move() {
    let mut stage = open("tickets-sprints");
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, ("sprint-menu", 0usize)));
    assert!(on_page(&mut stage));
    stage.press("down");
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "ticket"));
}

#[test]
fn the_arrows_choose_a_team_in_the_menu_that_finds_one() {
    let mut stage = open("tickets-follow");
    stage.press("down");
    stage.press("down");
    stage.press("enter");
    stage.wait(EFFECT);
    let teams = settings_of(&mut stage).tracker.teams;
    assert_eq!(teams.len(), 3, "{teams:?}");
}

#[test]
fn a_link_of_another_tracker_does_not_open_a_ticket_of_this_one() {
    let mut stage = open("tickets");
    stage.write("https://elsewhere.test/browse/STORE-214");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "ticket"));
}

#[test]
fn a_ticket_that_the_link_finds_late_does_not_take_the_user_from_another_page() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Tickets);
    engine.on.set(no_links);
    stage.write(LINK);
    stage.wait(ANSWER);
    stage.click("nav-todo");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "todo-box"));
    let shop = Ticket { id: "ticket_SHOP-7".into(), key: "SHOP-7".into(), ..known(&mut stage, "STORE-214") };
    engine.put(&mut stage, Change::Ticket(Box::new(shop.clone())));
    engine.live(&mut stage, Live::TicketFound { text: LINK.into(), found: Ok(shop.id) });
    assert!(is_there(&mut stage, "todo-box"), "the user writes a todo now");
}

fn place(stage: &mut Stage, key: &str) -> f32 {
    f32::from(stage.find(row(key)).expect("the row").bounds().top())
}

/// The page far from its top, a row in the middle and its place.
fn scrolled() -> (Engine, Stage, String, f32) {
    let (engine, mut stage) = Engine::open(many(), Page::Tickets);
    stage.wait(EFFECT);
    stage.scroll("tickets", 40.);
    stage.wait(ANSWER);
    let rows = rows(&mut stage);
    let middle = rows[rows.len() / 2].clone();
    let at = place(&mut stage, &middle);
    (engine, stage, middle, at)
}

#[test]
fn a_read_that_fails_moves_no_row_under_the_eyes_of_the_user() {
    let (engine, mut stage, middle, at) = scrolled();
    failed(&mut stage, &engine);
    let after = place(&mut stage, &middle);
    assert!((after - at).abs() < 2., "{middle} goes from {at} to {after}");
}

#[test]
fn a_new_ticket_above_moves_no_row_under_the_eyes_of_the_user() {
    let (engine, mut stage, middle, at) = scrolled();
    let first = known(&mut stage, "STORE-214");
    let new = Ticket { id: "ticket_STORE-999".into(), key: "STORE-999".into(), updated_at: NOW, ..first };
    engine.put(&mut stage, Change::Ticket(Box::new(new)));
    let after = place(&mut stage, &middle);
    assert!((after - at).abs() < 2., "{middle} goes from {at} to {after}");
}

#[test]
fn a_read_that_changes_all_the_tickets_lays_the_list_one_time() {
    let (engine, mut stage) = Engine::open(many(), Page::Tickets);
    let laid = Rc::new(Cell::new(0));
    let heard = laid.clone();
    stage.update(|cx| {
        let count =
            move |_, news: &News, _: &mut App| heard.set(heard.get() + usize::from(matches!(news, News::Board)));
        cx.subscribe(&cx.client(), count).detach();
    });
    let tickets = replica(&mut stage, |replica| replica.tickets.values().cloned().collect::<Vec<_>>());
    let new = |ticket: Ticket| Change::Ticket(Box::new(Ticket { title: format!("{} again", ticket.title), ..ticket }));
    engine.put_all(&mut stage, tickets.into_iter().map(new).collect());
    assert_eq!(laid.get(), 1);
}

#[test]
fn a_status_of_two_projects_ends_the_tickets_of_both() {
    let mut demo = Demo::new();
    for (key, stage) in [("STORE-214", TicketStage::Done), ("STORE-221", TicketStage::Doing)] {
        let mut ticket = data().0.into_iter().find(|ticket| ticket.key == key).expect("it");
        ticket.status = TicketStatus { id: key.into(), name: "Released".into(), stage };
        demo.put(Change::Ticket(Box::new(ticket)));
    }
    let mut stage = opened(demo, Page::Tickets);
    let mut settings = settings_of(&mut stage);
    // The settings show one chip for the name, with the status of the first project. The user turns it off, then on.
    let first = known(&mut stage, "STORE-214").status;
    settings.tracker.set_final(&first, false);
    settings.tracker.set_final(&first, true);
    command(&mut stage, Command::UpdateSettings(settings.into()));
    stage.wait(EFFECT);
    let over = |stage: &mut Stage, key: &str| {
        let ticket = known(stage, key);
        replica(stage, |replica| replica.is_over(&ticket))
    };
    assert_eq!((over(&mut stage, "STORE-214"), over(&mut stage, "STORE-221")), (true, true));
}

#[test]
fn a_run_without_a_test_says_so() {
    let (engine, mut stage) = Engine::open(Demo::on_ticket(demo::Moment::Review), Page::Work);
    let mut work = replica(&mut stage, |replica| replica.works.values().next().cloned()).expect("a work");
    let step = work.steps.iter_mut().find(|step| step.key == "tests").expect("the step of the tests");
    let result = step.result.as_mut().expect("a result");
    let run = |passed| TestRun { passed, at: Some(NOW), ..TestRun::default() };
    (result.runs, result.tests) = (vec![run(0), run(12)], Vec::new());
    dispatch(&mut stage, window::go::Go(window::go::Target::Ticket(work.ticket.clone())));
    engine.put(&mut stage, Change::Work(Box::new(work)));
    stage.click(("work-tabs", 3usize));
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, ("test-run", 0usize)), "First version, No tests ran");
}

#[test]
fn the_teams_without_room_are_in_a_menu_and_the_open_one_has_its_tab() {
    let screen = window::screens::all().into_iter().find(|screen| screen.name == "tickets-many-teams");
    let mut stage = screen.expect("the screen exists").open_at(Look::default(), (960., 700.)).expect("it opens");
    let tabs = |stage: &mut Stage| -> Vec<(i32, bool, String)> {
        let found = (0..14usize).filter_map(|at| Some((at, stage.find(("tickets-tab", at))?)));
        let found: Vec<_> = found
            .map(|(at, tab)| (at, f32::from(tab.bounds().top()).round() as i32, tab.selected() == Some(true)))
            .collect();
        found.into_iter().map(|(at, top, is_open)| (top, is_open, label(stage, ("tickets-tab", at)))).collect()
    };
    let lines = |tabs: &[(i32, bool, String)]| tabs.iter().map(|(top, ..)| *top).collect::<BTreeSet<_>>().len();
    let before = tabs(&mut stage);
    assert_eq!(lines(&before), 2, "{before:?}");
    assert_eq!(label(&mut stage, "more-tabs"), format!("{} more", 14 - before.len()));

    stage.click("more-tabs");
    let team = label(&mut stage, ("more-tabs-menu", 2usize));
    stage.click(("more-tabs-menu", 2usize));
    stage.wait(ANSWER);
    let after = tabs(&mut stage);
    assert_eq!(lines(&after), 2, "{after:?}");
    let (_, is_open, name) = after.last().expect("a tab");
    assert!(*is_open && team.contains(name.as_str()), "{team} is not {name}");
}
