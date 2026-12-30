//! The tickets: the user finds one, changes it, writes a comment, and starts Claude with the steps that they want.

use crate::{common::*, sidebar::opened};
use demo::Demo;
use protocol::{Change, Command, Live, Refusal, RefusalCode, SendState, Ticket, TicketId, Work, replica::Touch};
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::{
    Page,
    client::{Ask as _, News},
    go::{Go, Target},
};

/// Longer than the time to take back a comment.
const HOLD: Duration = Duration::from_secs(6);
const COMMENT: &str = "The guide stops at its second part too.";

fn id(text: &'static str) -> SharedString {
    text.into()
}

fn ticket(stage: &mut Stage, key: &str) -> Ticket {
    let id = TicketId::from(format!("ticket_{key}"));
    replica(stage, |replica| replica.tickets.get(&id).cloned()).expect("the ticket is in the demo")
}

fn work(stage: &mut Stage) -> Option<Work> {
    replica(stage, |replica| replica.work_on(&"ticket_STORE-214".into()).cloned())
}

fn comment(stage: &mut Stage) {
    stage.click("write-comment");
    stage.write(COMMENT);
    stage.press("ctrl-enter");
    stage.wait(ANSWER);
}

fn open_steps(stage: &mut Stage) {
    stage.click(("ticket-tabs", 1usize));
    stage.wait(ANSWER);
}

#[test]
fn the_search_finds_a_ticket_and_enter_opens_it() {
    let mut stage = open("tickets");
    stage.write("refund");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, id("ticket-HELP-219")));
    assert!(!is_there(&mut stage, id("ticket-DOCS-37")));
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "ticket"), "The total of the cart is wrong after a refund");
}

#[test]
fn a_link_that_jira_does_not_have_can_be_read_again() {
    let mut stage = open("tickets-link");
    assert_eq!(label(&mut stage, "read-ticket"), "Try again");
    stage.click("show-all");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, id("ticket-STORE-214")));
}

#[test]
fn the_status_changes_in_the_list() {
    let mut stage = open("tickets-status");
    stage.click(("status-menu", 3usize));
    stage.wait(ANSWER);
    stage.click(("status-menu", 0usize));
    stage.wait(EFFECT);
    let closed = ticket(&mut stage, "STORE-214");
    assert_eq!((closed.status.name.as_str(), closed.resolution.as_deref()), ("Done", Some("Fixed")));
}

#[test]
fn a_comment_goes_back_in_its_box_or_leaves() {
    let mut stage = open("ticket");
    stage.wait(EFFECT);
    let count = |stage: &mut Stage| label(stage, "fact-comments");
    let before = count(&mut stage);
    comment(&mut stage);
    stage.scroll("ticket", -200.);
    stage.wait(ANSWER);
    assert_ne!(count(&mut stage), before, "the comment counts before it leaves");
    stage.scroll("ticket", 200.);
    stage.wait(ANSWER);
    let held = ticket(&mut stage, "STORE-214").outbox.expect("the comment waits");
    assert!(matches!(held.send, SendState::Held { .. }));
    stage.click("take-back");
    stage.wait(ANSWER);
    assert_eq!(ticket(&mut stage, "STORE-214").outbox, None);
    stage.press("ctrl-enter");
    stage.wait(ANSWER);
    assert_eq!(ticket(&mut stage, "STORE-214").outbox.map(|held| held.text).as_deref(), Some(COMMENT));
    stage.wait(HOLD);
    assert_eq!(ticket(&mut stage, "STORE-214").outbox, None, "Jira has it");
}

#[test]
fn a_comment_that_comes_back_keeps_the_next_one() {
    let mut demo = Demo::new();
    demo.twist.tracker_fails = Some(Refusal::new(RefusalCode::Offline, "Jira does not answer"));
    let mut stage = opened(demo, Page::Ticket("ticket_STORE-214".into()));
    stage.wait(EFFECT);
    comment(&mut stage);
    stage.wait(HOLD);
    let outbox = |stage: &mut Stage| ticket(stage, "STORE-214").outbox.expect("the comment is there");
    assert!(matches!(outbox(&mut stage).send, SendState::Failed { .. }));
    stage.write("And the last guide.");
    stage.press("ctrl-enter");
    stage.wait(ANSWER);
    assert_eq!(outbox(&mut stage).text, COMMENT, "the comment before did not leave");
    stage.click("take-back");
    stage.wait(ANSWER);
    stage.press("ctrl-enter");
    stage.wait(ANSWER);
    assert_eq!(outbox(&mut stage).text, format!("{COMMENT}\n\nAnd the last guide."));
}

#[test]
fn a_comment_that_did_not_leave_stays_after_the_start() {
    let mut stage = open("ticket");
    stage.wait(EFFECT);
    stage.click("write-comment");
    stage.write(COMMENT);
    stage.click("start-work");
    stage.wait(EFFECT);
    assert!(work(&mut stage).is_some());
    dispatch(&mut stage, Go(Target::Ticket("ticket_DOCS-37".into())));
    dispatch(&mut stage, Go(Target::Ticket("ticket_STORE-214".into())));
    stage.click(("work-tabs", 0usize));
    stage.wait(EFFECT);
    stage.click("write-comment");
    stage.press("ctrl-enter");
    stage.wait(ANSWER);
    assert_eq!(ticket(&mut stage, "STORE-214").outbox.map(|held| held.text).as_deref(), Some(COMMENT));
}

#[test]
fn the_key_of_an_empty_comment_does_not_start_claude() {
    let mut stage = open("ticket");
    stage.click("write-comment");
    stage.press("ctrl-enter");
    stage.wait(EFFECT);
    assert!(work(&mut stage).is_none());
}

#[test]
fn a_ticket_with_an_answer_opens_before_it_starts() {
    let mut stage = open("ticket-answered");
    dispatch(&mut stage, Go(Target::Tickets));
    stage.click(id("start-STORE-214"));
    stage.wait(EFFECT);
    assert!(work(&mut stage).is_none(), "the start from the list does not have the answer");
    assert!(is_there(&mut stage, "start-work"), "the page of the ticket has it");
}

#[test]
fn a_link_opens_its_ticket_also_when_the_list_has_it_first() {
    let mut stage = open("tickets");
    let link = "https://tracker.atelier.test/browse/SHOP-7";
    stage.write(link);
    let shop = TicketId::from("ticket_SHOP-7");
    let known = Ticket { id: shop.clone(), key: "SHOP-7".into(), ..ticket(&mut stage, "STORE-214") };
    let news = [
        News::Touch(Touch::Ticket(shop.clone())),
        News::Live(Box::new(Live::TicketFound { text: link.into(), found: Ok(shop) })),
    ];
    for (index, news) in news.into_iter().enumerate() {
        let known = known.clone();
        stage.update(|cx| {
            cx.client().update(cx, |client, cx| {
                if index == 0 {
                    client.replica.apply(Change::Ticket(Box::new(known)));
                }
                cx.emit(news);
            });
        });
    }
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "ticket"), "the page of the ticket is open");
}

#[test]
fn enter_changes_the_assignee_only_after_a_search() {
    let mut stage = open("ticket-people");
    stage.wait(EFFECT);
    let has = |stage: &mut Stage| ticket(stage, "STORE-214").assignee.map(|person| person.name);
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(has(&mut stage).as_deref(), Some("You"));
    stage.write("alix");
    stage.wait(EFFECT);
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(has(&mut stage).as_deref(), Some("Alix"));
}

#[test]
fn the_list_follows_the_work_of_a_ticket() {
    let mut stage = opened(Demo::on_tickets(), Page::Tickets);
    let row = |stage: &mut Stage| label(stage, id("ticket-STORE-221"));
    assert!(!row(&mut stage).contains("You ended the work"));
    command(&mut stage, Command::EndWork { work: "work_STORE-221".into() });
    assert!(row(&mut stage).contains("You ended the work"), "{}", row(&mut stage));
}

#[test]
fn a_comment_calls_a_person() {
    let mut stage = open("ticket-mention");
    stage.wait(ANSWER);
    let top = |stage: &mut Stage, id: ElementId| stage.find(id).expect("it is on the screen").bounds().top();
    let (person, button) = (top(&mut stage, ("person", 0usize).into()), top(&mut stage, "call-person".into()));
    assert!(person < button - px(60.), "the list leaves the comment free");
    stage.click(("person", 0usize));
    stage.wait(ANSWER);
    stage.write("for Monday");
    stage.press("ctrl-enter");
    stage.wait(ANSWER);
    let held = ticket(&mut stage, "STORE-214").outbox.expect("the comment waits").text;
    assert!(held.starts_with(&format!("{COMMENT} @[")), "the tracker gets the person, not only the name: {held}");
    assert!(held.ends_with(" for Monday"), "the next words go after the name: {held}");
}

#[test]
fn claude_starts_with_the_answers_and_the_steps_of_the_user() {
    let mut stage = open("ticket-answered");
    open_steps(&mut stage);
    let before = (0..9usize).filter(|at| is_there(&mut stage, SharedString::from(format!("step-{at}")))).count();
    stage.click(id("step-1"));
    stage.wait(ANSWER);
    stage.click("step-remove");
    stage.wait(ANSWER);
    stage.press("ctrl-enter");
    stage.wait(EFFECT);
    let work = work(&mut stage).expect("Claude works on the ticket");
    assert_eq!(work.steps.len(), before - 1);
    assert!(work.note.starts_with("> Is the limit of 20 parts still right for the guides?\n\nKeep the limit."));
}

#[test]
fn a_step_comes_back_with_undo() {
    let mut stage = open("ticket-step");
    let removed = label(&mut stage, id("step-1"));
    stage.click("step-remove");
    stage.wait(ANSWER);
    assert_ne!(label(&mut stage, id("step-1")), removed);
    stage.click(("told-act", 1usize));
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, id("step-1")), removed);
}

#[test]
fn the_user_starts_from_no_step() {
    let mut stage = open("ticket-steps-none");
    assert!(!is_there(&mut stage, id("step-0")));
    assert_eq!(label(&mut stage, "start-work"), "Add a step to start");
    stage.click(("step-lists", 0usize));
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, id("step-0")));
    assert_eq!(label(&mut stage, "start-work"), "Start");
}

#[test]
fn what_the_user_wrote_stays_when_they_come_back() {
    let mut stage = open("ticket-answered");
    let before = label(&mut stage, "ticket-track");
    assert!(!before.contains("without an answer"), "{before}");
    dispatch(&mut stage, Go(Target::Tickets));
    dispatch(&mut stage, Go(Target::Ticket("ticket_STORE-214".into())));
    assert_eq!(label(&mut stage, "ticket-track"), before);
}

#[test]
fn a_closed_ticket_opens_again() {
    let mut stage = open("ticket-closed");
    assert!(!is_there(&mut stage, "start-work"));
    stage.click("reopen");
    stage.wait(ANSWER);
    stage.click(("status-menu", 0usize));
    stage.wait(EFFECT);
    assert_eq!(ticket(&mut stage, "STORE-201").status.name, "To do");
    assert!(is_there(&mut stage, "start-work"));
}

#[test]
fn the_page_of_the_settings_takes_a_token() {
    let mut stage = open("settings-tickets-token");
    stage.write("a-token");
    stage.press("enter");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "save-tracker-token"), "the form closes");
    assert!(replica(&mut stage, |replica| replica.settings.tracker.has_token));
}

#[test]
fn the_user_chooses_where_a_ticket_goes_when_its_work_starts() {
    let mut stage = open("settings-tickets-move");
    let start = |stage: &mut Stage| replica(stage, |replica| replica.settings.tracker.moves.start.clone());
    assert_eq!(start(&mut stage), None);
    stage.click(("move-start-menu", 3usize));
    stage.wait(EFFECT);
    assert_eq!(start(&mut stage).as_deref(), Some("In progress"));
    stage.click("move-start");
    stage.click(("move-start-menu", 0usize));
    stage.wait(EFFECT);
    assert_eq!(start(&mut stage), None);
}

#[test]
fn a_ticket_without_criteria_shows_the_ones_of_claude() {
    let mut stage = open("step-criteria");
    assert!(is_there(&mut stage, id("section-It is done when")));
    assert!(!is_there(&mut open("step-ticket"), id("section-It is done when")));
}

#[test]
fn a_ticket_whose_page_is_not_whole_says_it_and_opens_the_tracker() {
    let mut stage = open("ticket");
    assert!(!is_there(&mut stage, "open-missing"));
    dispatch(&mut stage, Go(Target::Ticket("ticket_DOCS-37".into())));
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "open-missing"));
}

#[test]
fn a_changed_step_of_the_app_keeps_its_task_in_the_steps_of_the_user() {
    let mut stage = open("ticket-step");
    stage.click("step-copy");
    stage.wait(ANSWER);
    stage.click("step-keep");
    stage.wait(ANSWER);
    let kept = replica(&mut stage, |replica| replica.settings.crew.steps.last().cloned()).expect("the step is kept");
    assert!(!protocol::StepModel::is_of_the_app(&kept.id), "it has its own id");
    assert!(!kept.prompt.trim().is_empty(), "the text of the app came with it");
}
