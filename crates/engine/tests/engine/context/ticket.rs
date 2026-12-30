//! What Claude knows of a ticket: each field, what changed since the last step, and the tickets that others name.

use super::*;
use fake_jira::{Effect, Fault, only_role};

fn down(path: &str, times: u32) -> Fault {
    Fault::new("GET", path, Effect::Status(403, "no right".into())).times(times)
}

fn criteria(text: &str) -> String {
    format!("- One capture for each order.\n- {text}")
}

impl Room {
    /// A work with a plan that waits for the user, then the code.
    fn planned(more: impl FnOnce(&Self)) -> Self {
        let code = || gives("Code", code());
        let mut room = Self::new(Scenario::new().turn(gives("Plan", plan())).turn(code()).turn(code()));
        more(&room);
        room.start(&["plan", "code"], "");
        room.wait("plan", StepState::Asks);
        room
    }

    fn code(&mut self) -> String {
        self.go_on("");
        self.wait("code", StepState::Done);
        self.of_step("Code")
    }

    fn code_again(&mut self) -> String {
        let redo = Command::RedoStep { work: "work".into(), step: "code".into(), note: String::new() };
        self.window.command(redo).unwrap();
        self.window.until("the second code", |window| {
            let step = window.replica.works.values().next()?.step("code")?;
            (step.runs == 2 && step.state == StepState::Done).then_some(())
        });
        self.of_step("Code")
    }
}

#[test]
fn the_first_step_has_the_fields_the_pages_and_the_comments_for_some_people() {
    let room = Room::planned(|room| {
        room.jira.edit(TICKET, |spec| {
            spec.text_field("Acceptance criteria", &long("THE LAST CRITERION"))
                .environment("Production, second region")
                .component("Checkout")
                .affects("2.3")
                .page("Wiki page", "The rules of a capture", "https://wiki.test/capture")
        });
        room.jira.say_with(TICKET, "Juniper", "The provider changed its limit.", only_role("Developers"));
    });
    let asked = room.of_step("Plan");
    has(&asked, &["field=\"Acceptance criteria\"", "THE LAST CRITERION", "Production, second region"]);
    has(&asked, &["Checkout", "2.3", "- Linked page: The rules of a capture, https://wiki.test/capture, Wiki page"]);
    has(&asked, &["only_for=\"the role Developers\"", "The provider changed its limit.", "Never repeat it"]);
    has_not(&asked, &["What the app could not read"]);
}

#[test]
fn a_later_step_names_what_changed_and_has_the_new_comments_first() {
    let mut room = Room::planned(|room| {
        room.jira.edit(TICKET, |spec| spec.text_field("Acceptance criteria", &criteria("Two tries at most.")));
    });
    room.jira.edit(TICKET, |spec| {
        spec.body("A capture can time out.").text_field("Acceptance criteria", &criteria("Three tries at most."))
    });
    room.jira.say(TICKET, "Juniper", "Only for the orders of the Netherlands.");
    let asked = room.code();
    has(
        &asked,
        &[
            "Someone changed the ticket SHOP-12 since you read it: the description, the field \"Acceptance criteria\" and 1 new comment.",
            "This is the whole ticket of now.",
            "Three tries at most.",
        ],
    );
    has_not(&asked, &["Two tries at most."]);
    has_not(&asked, &["The comments that are new or different:"]);
    let new = asked.lines().find(|line| line.contains("new=\"yes\"")).unwrap_or_else(|| panic!("{asked}"));
    assert!(new.starts_with("<comment ") && new.contains("Juniper"), "{new}");
    assert_eq!(asked.matches("new=\"yes\"").count(), 1, "{asked}");
    assert_eq!(asked.matches("Only for the orders of the Netherlands.").count(), 1, "one time: {asked}");
    assert!(place(&asked, new) < place(&asked, "Only for the orders of the Netherlands."), "{asked}");
    has(&asked, &["It happened again this morning"]);
}

#[test]
fn new_comments_alone_come_without_the_rest_of_the_ticket() {
    let mut room = Room::planned(|_| {});
    room.jira.say(TICKET, "Juniper", "Only for the orders of the Netherlands.");
    let asked = room.code();
    has(&asked, &["The comments that are new or different:", "Only for the orders of the Netherlands."]);
    has_not(&asked, &["<ticket key=", "It happened again this morning", "This is the whole ticket of now."]);
}

#[test]
fn comments_that_come_later_are_not_a_change_of_the_ticket() {
    let mut room = Room::planned(|room| room.jira.fail(down("/issue/SHOP-12/comment", 1)));
    has(&room.of_step("Plan"), &["- The comments of SHOP-12: ", "leaves the order unpaid"]);
    let asked = room.code();
    has(&asked, &["The app can now read a part of the ticket SHOP-12 that was missing: the comments."]);
    has(&asked, &["It happened again this morning"]);
    has_not(&asked, &["Someone changed the ticket", "What the app could not read"]);
}

#[test]
fn comments_that_do_not_come_any_more_are_said_one_time() {
    let mut room = Room::planned(|_| {});
    room.jira.fail(down("/issue/SHOP-12/comment", 1000));
    let asked = room.code();
    has(&asked, &["The app cannot read the comments of the ticket SHOP-12 now.", "- The comments of SHOP-12: "]);
    has_not(&asked, &["Someone changed the ticket", "<ticket key="]);
    has_not(&room.code_again(), &["The app cannot read", "Someone changed the ticket", "- The comments of SHOP-12: "]);
}

#[test]
fn a_ticket_that_another_person_closes_and_takes_is_told_in_two_lines() {
    let mut room = Room::planned(|_| {});
    room.jira.assign(TICKET, "Juniper", "Heron");
    room.jira.move_to(TICKET, "Juniper", "Done");
    let asked = room.code();
    has(&asked, &["The ticket SHOP-12 is not where it was when you read it:"]);
    has(&asked, &["- Status: Done, set by Juniper on ", "The ticket is closed now"]);
    has(&asked, &["- Assignee: Heron, set by Juniper on ", "does not belong to the user any more"]);
    has(&asked, &["ask the user with `ask_decision` if this work must continue"]);
    has_not(&asked, &["Someone changed the ticket", "<ticket key="]);
    has_not(&room.code_again(), &["is not where it was"]);
}

#[test]
fn a_ticket_that_another_person_moves_does_not_stop_the_work() {
    let mut room = Room::planned(|_| {});
    room.jira.move_to(TICKET, "Juniper", "In Review");
    let asked = room.code();
    has(&asked, &["is not where it was when you read it:", "set by Juniper on "]);
    has_not(&asked, &["if this work must continue", "The ticket is closed now", "<ticket key="]);
}

#[test]
fn a_review_of_the_code_does_not_read_what_the_coder_thinks_of_it() {
    let sure = json!({ "step": "code", "summary": "All of it works", "text": "I AM SURE OF THE TOTAL" });
    let review = Plays::on("Step \"Review\"").mcp("app", "read_ticket", json!({}));
    let review = review.mcp("app", "finish_step", json!({ "step": "review", "summary": "Nothing" }));
    let after = Plays::on("And now?").mcp("app", "read_ticket", json!({})).say("Fine.");
    let scenario = Scenario::new().turn(gives("Plan", plan())).turn(gives("Code", sure)).turn(review).turn(after);
    let mut room = Room::new(scenario);
    let thread = room.start(&["plan", "code", "review"], "");
    room.wait("plan", StepState::Asks);
    room.go_on("");
    room.wait("review", StepState::Done);
    let read = room.app.claude.answers("read_ticket").pop().unwrap();
    has(&read, &["<ticket key=\"SHOP-12\">", PLAN, "THE LAST LINE OF THE PLAN", "Judge the code itself"]);
    has_not(&read, &["All of it works", "I AM SURE OF THE TOTAL"]);
    has_not(&room.of_step("Review"), &["All of it works", "I AM SURE OF THE TOTAL"]);
    room.say(&thread, "And now?");
    let read = room.app.claude.answers("read_ticket").pop().unwrap();
    has(&read, &["All of it works", "I AM SURE OF THE TOTAL"]);
    has_not(&read, &["Judge the code itself"]);
}

#[test]
fn a_review_of_the_code_has_the_page_of_a_step_before() {
    let page = json!({ "step": "research", "summary": "Two ways exist", "text": "THE LIMIT IS TEN CAPTURES" });
    let review = Plays::on("Step \"Review\"").mcp("app", "read_ticket", json!({}));
    let review = review.mcp("app", "finish_step", json!({ "step": "review", "summary": "Nothing" }));
    let sure = json!({ "step": "code", "summary": "All of it works", "text": "I AM SURE OF THE TOTAL" });
    let scenario = Scenario::new().turn(gives("Research", page)).turn(gives("Code", sure)).turn(review);
    let mut room = Room::new(scenario);
    let ticket = room.window.replica.tickets.values().find(|ticket| ticket.key == TICKET).unwrap().id.clone();
    let listed = |step: &str| ListedStep { step: step.into(), ..ListedStep::default() };
    let list = StepList { steps: ["research", "code", "review"].map(listed).into(), ..StepList::default() };
    let start = WorkStart {
        id: "work".into(),
        ticket,
        workspace: room.workspace.clone(),
        repos: vec![room.window.repo("app")],
        note: String::new(),
        steps: room.window.replica.settings.crew.planned(&list),
    };
    room.window.command(Command::StartWork(Box::new(start))).unwrap();
    room.wait("review", StepState::Done);
    let read = room.app.claude.answers("read_ticket").pop().unwrap();
    has(&read, &["<step name=\"Research\" key=\"research\"", "THE LIMIT IS TEN CAPTURES", "Judge the code itself"]);
    has_not(&read, &["All of it works", "I AM SURE OF THE TOTAL"]);
}

#[test]
fn a_step_has_the_pull_requests_of_the_ticket_and_what_the_user_said() {
    let code = Plays::on("Step \"Code\"").mcp("app", "read_ticket", json!({})).mcp("app", "finish_step", code());
    let noted = Plays::on("The refund too").say("Noted.");
    let mut room = Room::new(Scenario::new().turn(gives("Plan", plan())).turn(noted).turn(code));
    let first = |spec: PullSpec| spec.body("It waits two seconds.");
    room.remote.pull_with(&room.app, 7, "fix(SHOP-12): the first try", &[AFTER], first);
    room.remote.pull_with(&room.app, 8, "feat: another subject", &[LATER], |spec| spec);
    room.remote.poll(&mut room.window);
    room.window.until("the pull requests", |window| (window.replica.pulls.len() == 2).then_some(()));
    let thread = room.start(&["plan", "code"], "Keep the name of the file");
    room.wait("plan", StepState::Asks);
    let asked = room.of_step("Plan");
    has(&asked, &["The pull requests of the ticket", "<pull_request place=\"team/app#7\" state=\"open\""]);
    has(&asked, &["Title: fix(SHOP-12): the first try", "Author: heron", "It waits two seconds."]);
    has_not(&asked, &["another subject", "What the user said in the conversation"]);

    room.say(&thread, "The refund too");
    room.go_on("");
    room.wait("code", StepState::Done);
    let read = room.app.claude.answers("read_ticket").pop().unwrap();
    has(&read, &["What the user said in the conversation", "<user_message step=\"Plan\"", "The refund too"]);
    has(&read, &["team/app#7"]);
    assert_eq!(read.matches("Keep the name of the file").count(), 1, "the note of the start has one place");
}

#[test]
fn a_reviewer_does_not_read_what_the_writer_said_to_the_team() {
    let share = |text: &str| json!({ "text": text });
    let code = Plays::on("Step \"Code\"")
        .agent("writer", |agent| agent.mcp("app", "share", share("I am sure of the total.")).say("Written."))
        .mcp("app", "finish_step", code());
    let review = Plays::on("Step \"Review\"")
        .mcp("app", "share", share("The tests run with make."))
        .agent("reviewer", |agent| agent.mcp("app", "read_team", json!({})).say("Read."))
        .mcp("app", "finish_step", json!({ "step": "review", "summary": "Nothing" }));
    let mut room = Room::new(Scenario::new().turn(code).turn(review));
    room.start(&["code", "review"], "");
    room.wait("review", StepState::Done);
    let read = room.app.claude.answers("read_team").pop().unwrap();
    has(&read, &["The tests run with make."]);
    has_not(&read, &["I am sure of the total."]);
}

#[test]
fn the_writer_takes_the_step_of_an_agent_that_the_user_deleted() {
    let mut room = Room::new(Scenario::new().turn(gives("Plan", plan())).turn(gives("Code", code())));
    let mut settings = room.window.replica.settings.clone();
    let careful = Profile { id: "careful".into(), name: "Careful".into(), does: "Writes".into(), ..Profile::default() };
    settings.crew.keep_profile(careful);
    let step = settings.crew.step("code").unwrap();
    settings.crew.keep_step(StepModel { profile: "careful".into(), ..step });
    room.window.command(Command::UpdateSettings(settings.clone().into())).unwrap();
    room.start(&["plan", "code"], "");
    room.wait("plan", StepState::Asks);
    settings.crew.drop_profile("careful");
    room.window.command(Command::UpdateSettings(settings.into())).unwrap();
    let asked = room.code();
    has(&asked, &["Give this step to the agent `writer`"]);
    has_not(&asked, &["careful"]);
}

#[test]
fn a_review_reads_any_ticket_by_its_key() {
    let ask = [json!({ "key": "SHOP-15" }), json!({}), json!({ "key": "the parent" }), json!({ "key": "SHOP-12" })];
    let turn = ask.into_iter().fold(Plays::on("Why?"), |turn, input| turn.mcp("app", "read_ticket", input));
    let mut room = Room::new(Scenario::new().turn(turn.say("Fine.")));
    let pull = room.pull("feat: the discount", |spec| spec);
    let thread = room.talk(&pull);
    room.say(&thread, "Why?");
    let answers = room.app.claude.answers("read_ticket");
    assert_eq!(answers.len(), 2, "a refusal is not an answer: {answers:?}");
    has(&answers[0], &["<ticket key=\"SHOP-15\">", "This is the ticket SHOP-15 as it is now."]);
    has_not(&answers[0], &["The work of this conversation"]);
    has(&answers[1], &["<ticket key=\"SHOP-12\">"]);
}

#[test]
fn a_question_on_a_pull_request_says_that_its_ticket_changed() {
    let texts = ["One", "Two", "Three"];
    let scenario = texts.iter().fold(Scenario::new(), |all, text| all.turn(Plays::on(text).say("Fine.")));
    let mut room = Room::new(scenario);
    let pull = room.pull("fix: count the discount one time, SHOP-12", |spec| spec);
    let thread = room.talk(&pull);
    has(&room.say(&thread, texts[0]), &["<ticket key=\"SHOP-12\">"]);
    let ticket = |window: &Window| window.replica.tickets.values().find(|ticket| ticket.key == TICKET).cloned();
    let old = ticket(&room.window).unwrap().updated_at;
    room.jira.say(TICKET, "Juniper", "Only for the orders of the Netherlands.");
    room.window.command(Command::CheckTickets).unwrap();
    room.window.until("the comment", |window| ticket(window).filter(|ticket| ticket.updated_at > old));
    let second = room.say(&thread, texts[1]);
    has(&second, &["The app sees no change of the pull request team/app#7", "read_ticket"]);
    has(&second, &["Someone changed a ticket of the pull request since you read it: SHOP-12."]);
    has_not(&second, &["<ticket key=", "The rest is as you read it"]);
    assert_eq!(room.say(&thread, texts[2]), texts[2], "Claude knows it now");
}

/// The app does not show this ticket, because the user has no part in it.
const OF_OTHERS: &str = "OPS-8";

#[test]
fn a_question_reads_the_last_change_of_a_ticket_that_the_app_does_not_follow() {
    let texts = ["One", "Two", "Three", "Four", "Five"];
    let scenario = texts.iter().fold(Scenario::new(), |all, text| all.turn(Plays::on(text).say("Fine.")));
    let mut room = Room::new(scenario);
    let pull = room.pull("fix: turn the keys, OPS-8", |spec| spec);
    let thread = room.talk(&pull);
    has(&room.say(&thread, texts[0]), &["<ticket key=\"OPS-8\">"]);
    assert!(room.window.replica.tickets.values().all(|ticket| ticket.key != OF_OTHERS), "the app does not follow it");
    assert_eq!(room.say(&thread, texts[1]), texts[1]);
    room.jira.say(OF_OTHERS, "Juniper", "Only for the orders of the Netherlands.");
    has(
        &room.say(&thread, texts[2]),
        &["Someone changed a ticket of the pull request since you read it: OPS-8.", "read_ticket"],
    );
    room.jira.fail(down("/issue/OPS-8", 1000));
    has(&room.say(&thread, texts[3]), &["- The ticket OPS-8 of now: "]);
    assert_eq!(room.say(&thread, texts[4]), texts[4], "it says one time that the tracker does not answer");
}

#[test]
fn a_key_of_an_unknown_project_is_asked_to_the_tracker() {
    let mut room = Room::new(Scenario::new().turn(pass()));
    room.jira.add(fake_jira::TicketSpec::new("PAY-3", "Give the money back").reporter("Juniper"));
    let pull = room.pull("fix: PAY-3 and NEW-4", |spec| spec.body("It reads UTF-8 and the message of SHA-256."));
    room.launch(&pull);
    let asked = room.last();
    has(&asked, &["<ticket key=\"PAY-3\">", "Give the money back", "- The ticket NEW-4, if it is one: "]);
    has_not(&asked, &["UTF-8, if", "The ticket UTF-8", "The ticket SHA-256", "TOPIC-7"]);
}

#[test]
fn a_ticket_named_in_the_title_is_said_without_a_tracker() {
    let mut room = Room::new(Scenario::new().turn(pass()));
    room.window.command(Command::SetTrackerToken { token: String::new() }).unwrap();
    let pull = room.pull("fix: count the discount one time, SHOP-12", |spec| spec.body("It reads UTF-8."));
    room.launch(&pull);
    let asked = room.last();
    has(&asked, &["### What the app could not read", "- The ticket SHOP-12, if it is one: no tracker is connected"]);
    has_not(&asked, &["<ticket key=", "UTF-8, if"]);
}

#[test]
fn a_tool_reads_another_ticket_and_the_work_keeps_what_it_knows_of_its_own() {
    let read = |key: &str| json!({ "key": key });
    let first = Plays::on("Step \"Code\"")
        .mcp("app", "read_ticket", read("shop-15"))
        .mcp("app", "read_ticket", read("SHOP-12"))
        .mcp("app", "finish_step", code());
    let mut room = Room::new(Scenario::new().turn(gives("Plan", plan())).turn(first).turn(gives("Code", code())));
    room.start(&["plan", "code"], "");
    room.wait("plan", StepState::Asks);
    room.code();
    let answers = room.app.claude.answers("read_ticket");
    assert_eq!(answers.len(), 2, "{answers:?}");
    has(&answers[0], &["<ticket key=\"SHOP-15\">", "The team learns about an unpaid order from the customers."]);
    has(&answers[0], &["The work of this conversation is on another ticket."]);
    has_not(&answers[0], &["What the steps gave", "<ticket key=\"SHOP-12\">"]);
    has(&answers[1], &["<ticket key=\"SHOP-12\">", "What the steps gave"]);
    room.jira.say(TICKET, "Juniper", "A comment after the code.");
    has(&room.code_again(), &["Someone changed the ticket SHOP-12 since you read it: 1 new comment."]);
}

#[test]
fn a_pull_request_says_where_it_names_each_ticket() {
    let mut room = Room::new(Scenario::new().turn(pass()));
    let pull = room.pull("fix: count the discount one time, SHOP-12", |spec| spec.body("It comes after SHOP-15."));
    room.launch(&pull);
    let asked = room.last();
    let subject = place(&asked, "The ticket of the pull request. It is named in its title.");
    let other = place(&asked, "Also named, in its description.");
    assert!(subject < place(&asked, "<ticket key=\"SHOP-12\">"), "{asked}");
    assert!(place(&asked, "<ticket key=\"SHOP-12\">") < other, "{asked}");
    assert!(other < place(&asked, "<ticket key=\"SHOP-15\">"), "{asked}");
}
