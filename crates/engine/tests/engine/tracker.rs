//! The tickets from the false Jira to the windows, and what the user writes on them.

use crate::app::{App, Window, until};
use fake_claude::Scenario;
use fake_jira::{Effect, FakeJira, Fault, OWNER, TicketSpec, demo, email, token};
use protocol::*;
use std::time::Duration;
use tokio::runtime::Runtime;

const ME: &str = demo::ME;

struct Desk {
    window: Window,
    app: App,
    jira: FakeJira,
    runtime: Runtime,
}

impl Desk {
    fn new() -> Self {
        let mut desk = Self::with_token(&token(ME));
        desk.until("the first read", |window| (window.replica.tickets.len() > 8).then_some(()));
        desk
    }

    /// The address and the token go in the settings, as the user writes them.
    fn with_token(token: &str) -> Self {
        let app = App::new(Scenario::default());
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let jira = runtime.block_on(demo::builder().start()).unwrap();
        let mut window = app.window();
        connect(&mut window, &jira, token);
        Self { window, app, jira, runtime }
    }

    fn until<T>(&mut self, what: &str, read: impl Fn(&Window) -> Option<T>) -> T {
        self.window.until(what, read)
    }

    fn id(&self, key: &str) -> TicketId {
        ticket_of(&self.window, key).map(|ticket| ticket.id.clone()).unwrap()
    }

    fn wait(&mut self, key: &str, what: &str, is: impl Fn(&Ticket) -> bool) -> Ticket {
        self.until(what, |window| ticket_of(window, key).filter(|ticket| is(ticket)).cloned())
    }

    fn read(&mut self) {
        self.window.live.clear();
        self.window.command(Command::CheckTickets).unwrap();
        self.until("a read", |window| window.live.iter().any(|l| matches!(l, Live::TrackerRead(_))).then_some(()));
    }

    fn page(&mut self, key: &str) -> TicketPage {
        let ticket = self.id(key);
        let Reply::Ticket(page) = self.window.ask(Query::Ticket { ticket }).unwrap() else { panic!("no page") };
        *page
    }

    fn edit(&mut self, key: &str, edit: TicketEdit) {
        let ticket = self.id(key);
        self.window.command(Command::EditTicket { ticket, edit }).unwrap();
    }

    fn move_to(&mut self, key: &str, status: &str) -> TicketEdit {
        let to = self.page(key).moves.into_iter().find(|to| to.to.name == status).unwrap();
        TicketEdit::Move { resolution: to.resolutions.first().cloned(), to }
    }

    fn comment(&mut self, key: &str, text: &str) {
        let ticket = self.id(key);
        self.window.command(Command::CommentTicket { ticket, text: text.into() }).unwrap();
    }

    fn trouble(&mut self) -> Refusal {
        self.until("the failure that the user sees", |window| {
            window.live.iter().find_map(|live| match live {
                Live::Trouble { refusal, .. } => Some(refusal.clone()),
                _ => None,
            })
        })
    }

    fn find(&mut self, text: String) -> Result<TicketId, Refusal> {
        self.window.command(Command::WatchTicket { text: text.clone() }).unwrap();
        self.until("the answer to the link", |window| {
            window.live.iter().find_map(|live| match live {
                Live::TicketFound { text: known, found } if *known == text => Some(found.clone()),
                _ => None,
            })
        })
    }
}

pub fn connect(window: &mut Window, jira: &FakeJira, token: &str) {
    let mut settings = window.replica.settings.clone();
    settings.tracker = TrackerSettings {
        url: Some(jira.url().into()),
        email: email(ME),
        projects: vec!["SHOP".into()],
        owner_field: Some(OWNER.into()),
        ..TrackerSettings::default()
    };
    window.command(Command::UpdateSettings(settings.into())).unwrap();
    window.command(Command::SetTrackerToken { token: token.into() }).unwrap();
}

fn ticket_of<'a>(window: &'a Window, key: &str) -> Option<&'a Ticket> {
    window.replica.tickets.values().find(|ticket| ticket.key == key)
}

fn person(name: &str) -> Person {
    Person { id: fake_jira::account(name), name: name.into() }
}

#[test]
fn the_first_read_gives_the_tickets_of_the_projects() {
    let mut desk = Desk::new();
    let ticket = desk.wait("SHOP-12", "a ticket", |_| true);
    assert!(ticket.mine);
    assert_eq!((ticket.status.stage, ticket.owner), (TicketStage::Doing, Some(person("Heron"))));
    assert!(ticket.body.contains("### Expected"), "{}", ticket.body);
    assert!(ticket_of(&desk.window, "OPS-8").is_none(), "the settings do not name this project");
    assert!(desk.window.replica.settings.tracker.has_token);
    let page = desk.page("SHOP-12");
    assert_eq!((page.comments.len(), page.comments[2].mine, page.moves.len()), (3, true, 2));
    let ticket = desk.id("SHOP-12");
    let Reply::People(people) = desk.window.ask(Query::People { ticket, text: "Her".into() }).unwrap() else {
        panic!()
    };
    assert_eq!(people, [person("Heron")]);
    assert!(desk.jira.writes().is_empty());
}

#[test]
fn a_change_in_the_tracker_comes_and_a_ticket_that_goes_leaves() {
    let mut desk = Desk::new();
    let kept = desk.id("SHOP-21");
    desk.window.command(Command::LaterTicket { ticket: kept, on: true }).unwrap();
    desk.jira.move_to("SHOP-14", "Heron", "Done");
    desk.jira.remove("SHOP-15");
    desk.jira.remove("SHOP-21");
    desk.jira.add(TicketSpec::new("SHOP-30", "A new ticket").reporter("Heron"));
    desk.read();
    desk.wait("SHOP-14", "the new status", |ticket| ticket.status.stage == TicketStage::Done);
    desk.wait("SHOP-30", "the new ticket", |_| true);
    desk.until("the end of a ticket", |window| ticket_of(window, "SHOP-15").is_none().then_some(()));
    assert!(ticket_of(&desk.window, "SHOP-21").is_some_and(|ticket| ticket.later), "the user keeps it");
}

#[test]
fn an_edit_shows_at_once_and_reaches_the_tracker() {
    let mut desk = Desk::new();
    let done = desk.move_to("SHOP-12", "Done");
    desk.edit("SHOP-12", done);
    assert_eq!(desk.wait("SHOP-12", "the status", |_| true).status.name, "Done");
    desk.edit("SHOP-19", TicketEdit::Assignee(Some(person(ME))));
    desk.edit("SHOP-19", TicketEdit::Owner(Some(person("Juniper"))));
    desk.wait("SHOP-19", "the owner", |ticket| ticket.mine && ticket.owner == Some(person("Juniper")));
    crate::app::until("the writes", || (desk.jira.writes().len() == 3).then_some(()));
    assert_eq!(desk.jira.status("SHOP-12"), Some(("Done".into(), Some("Fixed".into()))));
    assert_eq!((desk.jira.assignee("SHOP-19").as_deref(), desk.jira.owners("SHOP-19").len()), (Some(ME), 1));
    desk.wait("SHOP-12", "the ticket after the edit", |ticket| ticket.resolution.as_deref() == Some("Fixed"));
}

/// The way back has no id: only the tracker knows it, once the ticket has its new status.
#[test]
fn a_status_goes_back_without_the_id_of_the_move() {
    let mut desk = Desk::new();
    let first = desk.wait("SHOP-14", "a ticket", |_| true).status;
    let done = desk.move_to("SHOP-14", "Done");
    desk.edit("SHOP-14", done);
    let back = TicketMove { id: String::new(), to: first.clone(), resolutions: Vec::new() };
    desk.edit("SHOP-14", TicketEdit::Move { to: back, resolution: None });
    crate::app::until("the writes", || (desk.jira.writes().len() == 2).then_some(()));
    assert_eq!(desk.jira.status("SHOP-14").map(|(name, _)| name), Some(first.name.clone()));
    let nowhere = TicketStatus { id: "404".into(), name: "Frozen".into(), stage: TicketStage::Todo };
    let lost = TicketMove { id: String::new(), to: nowhere, resolutions: Vec::new() };
    desk.edit("SHOP-14", TicketEdit::Move { to: lost, resolution: None });
    assert!(desk.trouble().detail.contains("no way to “Frozen”"));
    desk.wait("SHOP-14", "the old status", |ticket| ticket.status == first);
}

#[test]
fn a_refused_edit_takes_the_old_value_back() {
    let mut desk = Desk::new();
    desk.jira.fail(Fault::new("PUT", "/assignee", Effect::Status(400, "Sorrel left the project.".into())));
    desk.edit("SHOP-15", TicketEdit::Assignee(Some(person("Sorrel"))));
    let refusal = desk.trouble();
    assert!(refusal.detail.starts_with("SHOP-15 did not change."), "{refusal}");
    assert!(refusal.detail.contains("Sorrel left the project."), "{refusal}");
    desk.wait("SHOP-15", "the old value", |ticket| ticket.assignee == Some(person("Heron")));
    assert_eq!(desk.jira.assignee("SHOP-15").as_deref(), Some("Heron"));
}

/// The app reads the ticket again and never writes two times.
#[test]
fn an_edit_without_an_answer_is_read_again() {
    let mut desk = Desk::new();
    desk.jira.fail(Fault::new("PUT", "/assignee", Effect::Status(504, String::new())));
    desk.edit("SHOP-15", TicketEdit::Assignee(Some(person(ME))));
    assert_eq!(desk.trouble().code, RefusalCode::Offline);
    desk.wait("SHOP-15", "the value of the tracker", |ticket| ticket.assignee == Some(person("Heron")));
    assert_eq!(desk.jira.writes().len(), 1);
}

/// The tracker did the work and its answer is lost.
#[test]
fn an_edit_and_a_comment_whose_answers_are_lost_are_in_the_tracker() {
    let mut desk = Desk::new();
    desk.jira.fail(Fault::new("PUT", "/assignee", Effect::Hidden(504)));
    desk.jira.fail(Fault::new("POST", "/comment", Effect::Hidden(500)));
    let before = desk.jira.comments("SHOP-14").len();
    desk.edit("SHOP-15", TicketEdit::Assignee(Some(person(ME))));
    desk.comment("SHOP-14", "Ready for a test");
    let is_mine = |ticket: &Ticket| ticket.assignee == Some(person(ME));
    crate::app::until("the writes", || (desk.jira.writes().len() == 2).then_some(()));
    desk.wait("SHOP-14", "the comment", |ticket| ticket.outbox.is_none());
    desk.read();
    assert!(is_mine(&desk.wait("SHOP-15", "the new value", is_mine)));
    assert_eq!(desk.jira.comments("SHOP-14").len(), before + 1);
    assert_eq!(desk.jira.writes().len(), 2, "nothing leaves two times");
}

#[test]
fn a_comment_leaves_after_its_delay_and_the_user_can_cancel_it() {
    let mut desk = Desk::new();
    let ticket = desk.id("SHOP-15");
    desk.comment("SHOP-15", "Never sent");
    let held = desk.wait("SHOP-15", "the comment that waits", |ticket| ticket.outbox.is_some());
    assert!(matches!(held.outbox.unwrap().send, SendState::Held { .. }));
    desk.window.command(Command::CancelComment { ticket: ticket.clone() }).unwrap();
    desk.wait("SHOP-15", "the cancel", |ticket| ticket.outbox.is_none());

    let text = format!("Ready for a test, @[Heron]({})", fake_jira::account("Heron"));
    desk.comment("SHOP-15", &text);
    desk.wait("SHOP-15", "the comment that waits", |ticket| ticket.outbox.is_some());
    assert!(desk.jira.writes().is_empty(), "nothing leaves before the delay");
    desk.wait("SHOP-15", "the comment in the tracker", |ticket| ticket.outbox.is_none() && ticket.comments == 1);
    let page = desk.page("SHOP-15");
    assert_eq!((page.comments.len(), page.comments[0].body.as_str()), (1, "Ready for a test, @Heron"));
    assert_eq!(desk.jira.writes().len(), 1);
    let late = desk.window.command(Command::CancelComment { ticket }).unwrap_err();
    assert_eq!(late.code, RefusalCode::Expired);
}

#[test]
fn a_comment_that_fails_keeps_its_text() {
    let mut desk = Desk::new();
    desk.jira.fail(Fault::new("POST", "/comment", Effect::Status(400, "Comment body is not valid!".into())));
    desk.comment("SHOP-15", "Hello");
    let ticket = desk.wait("SHOP-15", "the failure", |ticket| {
        ticket.outbox.as_ref().is_some_and(|held| matches!(held.send, SendState::Failed { .. }))
    });
    assert_eq!(ticket.outbox.unwrap().text, "Hello");
    assert!(desk.trouble().detail.starts_with("The comment on SHOP-15 did not leave."));
    assert!(desk.jira.comments("SHOP-15").is_empty());
}

#[test]
fn after_a_crash_a_comment_waits_for_the_user() {
    let mut desk = Desk::new();
    desk.comment("SHOP-15", "Hello");
    desk.wait("SHOP-15", "the comment that waits", |ticket| ticket.outbox.is_some());
    desk.app.kill();
    desk.app.start();
    desk.window = desk.app.window();
    let ticket = desk
        .wait("SHOP-15", "the draft", |ticket| ticket.outbox.as_ref().is_some_and(|held| held.send == SendState::Idle));
    assert_eq!(ticket.outbox.unwrap().text, "Hello");
    assert!(desk.jira.writes().is_empty());
}

#[test]
fn a_link_opens_a_ticket_of_another_project_and_it_stays() {
    let mut desk = Desk::new();
    let found = desk.find(desk.jira.ticket_url("OPS-8")).unwrap();
    assert_eq!(ticket_of(&desk.window, "OPS-8").map(|ticket| &ticket.id), Some(&found));
    desk.jira.move_to("OPS-8", "Juniper", "In Progress");
    desk.read();
    desk.wait("OPS-8", "the ticket that is still there", |ticket| ticket.status.stage == TicketStage::Doing);
    assert_eq!(desk.find("SHOP-404".into()).unwrap_err().code, RefusalCode::NotFound);
    assert_eq!(desk.find("https://elsewhere.test/browse/SHOP-12".into()).unwrap_err().code, RefusalCode::Invalid);
    assert_eq!(desk.find("the cart".into()).unwrap_err().code, RefusalCode::Invalid);
}

#[test]
fn claude_plans_a_new_ticket_of_the_user_alone() {
    let mut desk = Desk::new();
    let folder = desk.app.repo("app", &[("README.md", "The shop\n")]);
    desk.window.workspace("Work", &[&folder]);
    let mut settings = desk.window.replica.settings.clone();
    settings.tracker.plan_new = true;
    desk.window.command(Command::UpdateSettings(settings.into())).unwrap();
    desk.jira.add(TicketSpec::new("SHOP-30", "For another person").assignee("Heron"));
    desk.jira.add(TicketSpec::new("SHOP-31", "For the user").assignee(ME));
    desk.read();
    let planned = |window: &Window, key: &str| {
        let ticket = ticket_of(window, key)?;
        window.replica.works.values().find(|work| work.ticket == ticket.id).cloned()
    };
    let work = desk.until("the plan", |window| planned(window, "SHOP-31").filter(|work| work.running().is_some()));
    assert!(work.steps[0].model.stop);
    assert_eq!(desk.window.replica.works.len(), 1, "the tickets of the first read stay as they are");
    assert!(desk.jira.writes().is_empty());

    desk.app.kill();
    desk.jira.add(TicketSpec::new("SHOP-32", "While the app is closed").assignee(ME));
    desk.app.start();
    desk.window = desk.app.window();
    desk.until("the plan after a new start", |window| planned(window, "SHOP-32"));
    assert_eq!(desk.window.replica.works.len(), 2);

    // The same account with a new token: what the app does not know can be old.
    desk.jira.add(TicketSpec::new("SHOP-33", "Before the new token").assignee(ME));
    desk.window.command(Command::SetTrackerToken { token: token(ME) }).unwrap();
    desk.wait("SHOP-33", "the first read of the new token", |_| true);
    desk.read();
    assert_eq!(desk.window.replica.works.len(), 2);
}

#[test]
fn a_ticket_moves_in_the_tracker_when_its_work_starts() {
    let mut desk = Desk::new();
    let folder = desk.app.repo("app", &[("README.md", "The shop\n")]);
    desk.window.workspace("Work", &[&folder]);
    let Reply::Statuses(statuses) = desk.window.ask(Query::Statuses).unwrap() else { panic!("no status") };
    let names: Vec<_> = statuses.iter().map(|status| status.name.as_str()).collect();
    assert_eq!(names, ["To Do", "In Progress", "In Review", "Done"]);

    let mut settings = desk.window.replica.settings.clone();
    settings.tracker.plan_new = true;
    settings.tracker.moves.start = Some("In Progress".into());
    desk.window.command(Command::UpdateSettings(settings.into())).unwrap();
    desk.jira.add(TicketSpec::new("SHOP-30", "For the user").assignee(ME));
    desk.read();
    let ticket = desk.wait("SHOP-30", "the new ticket", |_| true);
    let work = desk.until("the plan", |window| {
        window.replica.works.values().find(|work| work.ticket == ticket.id && work.running().is_none()).cloned()
    });
    assert!(desk.jira.writes().is_empty(), "the plan starts alone and the user decided nothing");
    desk.window.command(Command::GoOn { work: work.id, note: String::new() }).unwrap();
    desk.wait("SHOP-30", "the move", |ticket| ticket.status.name == "In Progress");
    let moved = |page: &TicketPage| page.events.iter().any(|event| event.to == "In Progress");
    // The window shows the move at once, before the tracker has it.
    until("the move in the tracker", || moved(&desk.page("SHOP-30")).then_some(()));
}

#[test]
fn a_wrong_token_is_refused_and_a_revoked_one_says_what_to_do() {
    let mut desk = Desk::with_token("wrong");
    let refusal = desk.trouble();
    assert_eq!(refusal.code, RefusalCode::NotConfigured);
    assert!(!desk.window.replica.settings.tracker.has_token);
    let check = desk.window.command(Command::CheckTickets).unwrap_err();
    assert_eq!(check.code, RefusalCode::NotConfigured);

    desk.window.command(Command::SetTrackerToken { token: token(ME) }).unwrap();
    desk.until("the first read", |window| (window.replica.tickets.len() > 8).then_some(()));
    desk.jira.revoke(ME);
    desk.read();
    assert!(desk.trouble().detail.contains("Enter them again in the settings."));
    assert!(desk.window.replica.tickets.len() > 8, "an error never empties the list");

    desk.window.command(Command::SetTrackerToken { token: String::new() }).unwrap();
    desk.until("the end of the connection", |window| window.replica.tickets.is_empty().then_some(()));
}

#[test]
fn without_a_network_the_tickets_stay_and_a_write_says_it() {
    let desk = Desk::new();
    let count = desk.window.replica.tickets.len();
    let Desk { jira, mut window, app, runtime } = desk;
    let port = jira.url().rsplit(':').next().unwrap().parse().unwrap();
    drop(jira);
    let is_offline = |window: &Window| {
        window.live.iter().find_map(|live| match live {
            Live::TrackerRead(TrackerRead { refusal: Some(refusal), .. }) => Some(refusal.code),
            _ => None,
        })
    };
    window.command(Command::CheckTickets).unwrap();
    assert_eq!(window.until("the read that failed", is_offline), RefusalCode::Offline);
    assert!(!window.live.iter().any(|live| matches!(live, Live::Trouble { .. })), "a cut network makes no noise");
    assert_eq!(window.replica.tickets.len(), count);

    let jira = runtime.block_on(async {
        for _ in 0..50 {
            if let Ok(jira) = demo::builder().port(port).start().await {
                return jira;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the port is not free again")
    });
    let mut desk = Desk { window, app, jira, runtime };
    desk.jira.add(TicketSpec::new("SHOP-31", "After the cut"));
    desk.read();
    desk.wait("SHOP-31", "the first ticket after the cut", |_| true);
}

impl Desk {
    fn follow(&mut self, ids: &[u64]) {
        let mut settings = self.window.replica.settings.clone();
        settings.tracker.teams = ids.iter().map(|id| TrackerTeam { id: *id, name: format!("Team {id}") }).collect();
        self.window.command(Command::UpdateSettings(settings.into())).unwrap();
    }

    fn team(&mut self, what: &str, team: u64, is: impl Fn(TeamState) -> bool) {
        self.until(what, |window| is(window.replica.team_state(team)).then_some(()));
    }
}

fn is_in(state: TeamState, names: &[&str]) -> bool {
    matches!(state, TeamState::Sprints(sprints) if sprints.iter().map(|one| one.name.as_str()).eq(names.iter().copied()))
}

#[test]
fn a_team_brings_all_the_tickets_of_its_sprints() {
    let mut desk = Desk::new();
    let Reply::Boards(boards) = desk.window.ask(Query::Boards { text: "team".into() }).unwrap() else { panic!() };
    assert_eq!(boards.iter().map(|board| (board.id, board.name.as_str())).collect::<Vec<_>>(), [(1, "Shop team")]);
    desk.jira.add(TicketSpec::new("OPS-20", "Of another project").assignee("Heron").sprint(demo::SPRINTS[0]));
    desk.read();
    assert!(ticket_of(&desk.window, "OPS-20").is_none(), "no team has this sprint yet");

    desk.follow(&[1]);
    desk.team("the sprints of the team", 1, |state| is_in(state, &demo::SPRINTS));
    assert!(ticket_of(&desk.window, "OPS-20").is_some(), "the tickets come before their sprint");
    let tabs = desk.window.replica.ticket_tabs();
    assert_eq!(tabs[1].0, TicketTab::Team(1));

    // The next sprint starts: the window and a new window get it.
    desk.jira.turn_sprint(demo::SPRINTS[0], demo::SPRINTS[1]);
    desk.read();
    desk.team("the new sprint", 1, |state| is_in(state, &demo::SPRINTS[1..]));
    desk.until("the end of the old sprint", |window| ticket_of(window, "OPS-20").is_none().then_some(()));
    let sprint = desk.window.replica.sprint_of_team(1, None).cloned().unwrap();
    assert_eq!((sprint.name.as_str(), sprint.state), (demo::SPRINTS[1], SprintState::Active));
    desk.window = desk.app.window();
    desk.team("the sprint in a new window", 1, |state| is_in(state, &demo::SPRINTS[1..]));

    desk.follow(&[]);
    desk.until("the end of the team", |window| window.replica.teams.is_empty().then_some(()));
}

#[test]
fn a_board_that_does_not_answer_hides_no_other_team() {
    let mut desk = Desk::new();
    let nobody = Effect::Redirect("http://127.0.0.1:1/".into());
    desk.jira.fail(Fault::new("GET", "/board/3/", nobody.clone()).times(99));
    desk.follow(&[3, 1]);
    desk.team("the sprints of the other team", 1, |state| is_in(state, &demo::SPRINTS));
    let is_silent =
        |state: TeamState| matches!(state, TeamState::Refused(refusal) if refusal.code == RefusalCode::Offline);
    desk.team("the board without an answer", 3, is_silent);

    desk.jira.fail(Fault::new("GET", "/board/1/", nobody).times(99));
    desk.jira.add(TicketSpec::new("SHOP-30", "A new ticket"));
    desk.read();
    desk.wait("SHOP-30", "the read after the cut", |_| true);
    assert!(is_in(desk.window.replica.team_state(1), &demo::SPRINTS), "the app keeps what it knows");
}

#[test]
fn a_new_team_whose_tickets_did_not_come_stays_unread() {
    let mut desk = Desk::new();
    for method in ["GET", "POST"] {
        desk.jira.fail(Fault::new(method, "/search", Effect::Status(500, String::new())).times(99));
    }
    desk.follow(&[1]);
    desk.read();
    desk.read();
    assert_eq!(desk.window.replica.team_state(1), TeamState::Unread, "its sprint is not empty");
}

#[test]
fn a_team_without_a_sprint_hides_nothing_else() {
    let mut desk = Desk::new();
    desk.jira.fail(Fault::new("GET", "/board/3/", Effect::Status(403, "Not for you.".into())).times(9));
    desk.follow(&[2, 9, 3, 1]);
    desk.team("the sprints of the last team", 1, |state| is_in(state, &demo::SPRINTS));
    desk.team("the Kanban board", 2, |state| state == TeamState::NoSprints);
    let is = |state: TeamState, code| matches!(state, TeamState::Refused(refusal) if refusal.code == code);
    desk.team("the board that is gone", 9, |state| is(state, RefusalCode::NotFound));
    desk.team("the board that is closed", 3, |state| is(state, RefusalCode::NotConfigured));

    // An error that passes keeps what the app knows, and a new token forgets it.
    desk.jira.fail(Fault::new("GET", "/board/1/", Effect::Status(500, String::new())).times(9));
    desk.jira.add(TicketSpec::new("SHOP-30", "A new ticket"));
    desk.read();
    desk.wait("SHOP-30", "the read after the error", |_| true);
    assert!(is_in(desk.window.replica.team_state(1), &demo::SPRINTS));
}
