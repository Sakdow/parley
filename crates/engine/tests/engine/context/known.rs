//! What Claude does not have any more goes again: a message that it never read, a compaction, a command that ends the
//! conversation, a lost conversation, an earlier point. A copy of a conversation keeps its subject and only reads it.

use super::*;

/// Words of the whole pull request that no list of changes has.
const WHOLE: &str = "THE LAST LINE OF THE DESCRIPTION";
const NEWS: &str = "since your last answer";

/// Claude Code says that it put a summary in place of the conversation.
fn compaction() -> Value {
    json!({ "type": "system", "subtype": "compact_boundary",
        "compact_metadata": { "trigger": "auto", "pre_tokens": 150_000, "post_tokens": 9_000 } })
}

/// Claude Code answers a command itself.
fn itself(text: &str) -> Value {
    json!({ "type": "system", "subtype": "local_command_output", "content": text })
}

fn answers(texts: &[&str]) -> Scenario {
    texts.iter().fold(Scenario::new(), |all, text| all.turn(Plays::on(text).say(&format!("The answer to {text}"))))
}

impl Room {
    /// The conversation of a review where Claude read the whole pull request for the message "One".
    fn read(scenario: Scenario) -> (Self, PullId, ThreadId) {
        let mut room = Self::new(scenario.turn(Plays::on("One").say("The first answer.")));
        let pull = room.pull("feat: the discount", full);
        let thread = room.talk(&pull);
        has(&room.say(&thread, "One"), &[WHOLE]);
        (room, pull, thread)
    }

    /// The author pushes a commit, and the window shows it.
    fn news(&mut self, pull: &PullId) {
        let old = self.head(pull);
        self.remote.push(&self.app, 7, &[LATER]);
        self.remote.poll(&mut self.window);
        self.window.until("the new commit", |window| (window.replica.pulls[pull].head.sha != old).then_some(()));
    }

    /// Waits until Claude Code has the message, even if no turn reads it.
    fn received(&mut self, text: &str) -> String {
        self.window.until(text, |_| self.app.asked().into_iter().find(|asked| asked.ends_with(text)))
    }

    fn copy(&mut self, thread: &ThreadId) -> ThreadId {
        let turns = &self.window.replica.open[thread].turns;
        let turn = turns.values().max_by_key(|turn| turn.index).unwrap().id.clone();
        let id = ThreadId::new();
        self.window.command(Command::Branch { id: id.clone(), thread: thread.clone(), turn }).unwrap();
        self.window.until("the copy", |window| window.replica.threads.contains_key(&id).then_some(()));
        self.window.show(&id);
        id
    }

    /// The names of the tools that the last process of Claude Code has.
    fn last_tools(&self, before: usize) -> String {
        self.app.claude.tools().iter().skip(before).map(|tool| format!("{} ", tool["name"])).collect()
    }
}

#[test]
fn news_that_no_turn_read_before_the_end_of_the_process_go_again() {
    let (mut room, pull, thread) = Room::read(answers(&["Four"]).turn(Plays::on("Slow").hang()));
    room.window.send(&thread, "Slow");
    room.received("Slow");
    room.news(&pull);
    room.window.send(&thread, "Two");
    has(&room.received("Two"), &["new commits", NEWS]);
    room.window.send(&thread, "Three");
    assert_eq!(room.received("Three"), "Three", "Claude Code has the news already");
    let pid = room.app.claude.pids().pop().unwrap().to_string();
    assert!(std::process::Command::new("kill").args(["-TERM", &pid]).status().unwrap().success());
    room.window.until("the end of the process", |window| {
        matches!(window.replica.threads[&thread].status, ThreadStatus::Failed { .. }).then_some(())
    });
    room.app.play(&answers(&["Slow", "Two", "Three", "Four"]));
    room.window.send(&thread, "Four");
    room.received("Four");
    let again = room.app.asked().split_off(4);
    has(&again[0], &["new commits", NEWS, "Slow"]);
    assert_eq!(again[1..], ["Two", "Three", "Four"], "the messages that waited go first");
}

#[test]
fn a_compaction_brings_the_whole_pull_request_again() {
    let long = Plays::on("Long").raw(compaction()).say("Done.");
    let typed = Plays::on("/compact").raw(compaction());
    let (mut room, _, thread) = Room::read(answers(&["Two", "Three", "Four"]).turn(long).turn(typed));
    assert_eq!(room.say(&thread, "Long"), "Long");
    has(&room.say(&thread, "Two"), &[WHOLE, "THE LAST LINE OF THE COMMENT"]);
    assert_eq!(room.say(&thread, "Three"), "Three");
    assert_eq!(room.say(&thread, "/compact"), "/compact");
    has(&room.say(&thread, "Four"), &[WHOLE]);
    let turns = room.window.replica.open[&thread].turns.values();
    let summarized: Vec<&str> = turns.filter(|turn| turn.summarized).map(|turn| turn.text.as_str()).collect();
    assert_eq!(summarized, ["Long", "/compact"]);
}

#[test]
fn a_compaction_brings_the_whole_ticket_again() {
    let plays = gives("Plan", plan()).raw(compaction());
    let mut room = Room::new(answers(&["What did you find?", "And then?"]).turn(plays));
    let thread = room.start(&["plan"], "Keep the name of the file");
    room.wait("plan", StepState::Asks);
    let asked = room.say(&thread, "What did you find?");
    has(&asked, &["<ticket key=\"SHOP-12\">", "Keep the name of the file", "THE LAST LINE OF THE PLAN"]);
    has_not(&room.say(&thread, "And then?"), &["<ticket key="]);
}

#[test]
fn a_ticket_that_closes_during_a_compaction_stops_the_work() {
    let mut room =
        Room::new(answers(&["What did you find?", "And then?"]).turn(gives("Plan", plan()).raw(compaction())));
    let thread = room.start(&["plan"], "");
    room.wait("plan", StepState::Asks);
    room.jira.move_to(TICKET, "Juniper", "Done");
    let asked = room.say(&thread, "What did you find?");
    let moved = place(&asked, "The ticket is not where it was when you read it:");
    has(&asked, &["- Status: Done, set by Juniper on ", "if this work must continue"]);
    assert!(moved < place(&asked, "<ticket key=\"SHOP-12\">"), "{asked}");
    has_not(&room.say(&thread, "And then?"), &["is not where it was", "<ticket key="]);
}

#[test]
fn a_ticket_that_closes_before_a_lost_conversation_stops_the_work() {
    let mut room = Room::new(Scenario::new().turn(gives("Plan", plan())));
    let thread = room.start(&["plan"], "");
    room.wait("plan", StepState::Asks);
    room.jira.move_to(TICKET, "Juniper", "Done");
    room.app.play(&Scenario::new().lost_session().turn(Plays::on("What did you find?").say("Two tries.")));
    room.window.command(Command::Reload { thread: thread.clone() }).unwrap();
    let asked = room.say(&thread, "What did you find?");
    has(&asked, &["The ticket is not where it was when you read it:", "if this work must continue"]);
    has(&asked, &["<ticket key=\"SHOP-12\">", "THE LAST LINE OF THE PLAN"]);
}

#[test]
fn each_command_that_ends_the_conversation_brings_the_whole_pull_request_again() {
    let texts = ["/clear", "/reset", "/new", "Two", "Three", "Four"];
    let (mut room, _, thread) = Room::read(answers(&texts));
    for (clear, next) in [("/clear", "Two"), ("/reset", "Three"), ("/new", "Four")] {
        assert_eq!(room.say(&thread, clear), clear);
        has(&room.say(&thread, next), &[WHOLE]);
    }
}

#[test]
fn a_command_that_claude_code_runs_itself_leaves_the_news_to_the_next_message() {
    let texts = ["/stats", "/usage", "/model opus"];
    let commands = texts.iter().fold(answers(&["Two"]), |all, text| all.turn(Plays::on(text).raw(itself("Done."))));
    let (mut room, pull, thread) = Room::read(commands);
    room.news(&pull);
    for command in texts {
        assert_eq!(room.say(&thread, command), command);
    }
    has(&room.say(&thread, "Two"), &["new commits", NEWS]);
}

#[test]
fn a_command_that_claude_code_does_not_know_takes_nothing_with_it() {
    let unknown = Plays::on("/nothing").raw(itself("Unknown command: /nothing"));
    let mut room = Room::new(answers(&["Two", "Three"]).turn(unknown));
    let pull = room.pull("feat: the discount", full);
    let thread = room.talk(&pull);
    has(&room.say(&thread, "/nothing it"), &[WHOLE]);
    has(&room.say(&thread, "Two"), &[WHOLE]);
    assert_eq!(room.say(&thread, "Three"), "Three");
}

#[test]
fn a_clear_from_the_claude_app_brings_the_whole_pull_request_again() {
    let (mut room, _, thread) = Room::read(answers(&["Two"]).phone("/clear"));
    room.window.command(Command::SetRemote { thread: thread.clone(), on: true }).unwrap();
    room.window.until("the end of the message of the phone", |window| {
        let mut turns = window.replica.open.get(&thread)?.turns.values();
        turns.any(|turn| turn.origin == Origin::Remote && !turn.state.is_open()).then_some(())
    });
    has(&room.say(&thread, "Two"), &[WHOLE]);
}

#[test]
fn a_command_after_a_lost_conversation_does_not_take_the_exchanges_with_it() {
    let (mut room, _, thread) = Room::read(Scenario::new());
    let context = Plays::on("/context").raw(itself("Used 1%"));
    room.app.play(&answers(&["Two", "Three"]).turn(context).lost_session());
    room.window.command(Command::Reload { thread: thread.clone() }).unwrap();
    assert_eq!(room.say(&thread, "/context"), "/context");
    has(&room.say(&thread, "Two"), &["does not have the earlier conversation", "The first answer.", WHOLE]);
    assert_eq!(room.say(&thread, "Three"), "Three");
}

#[test]
fn a_rewind_brings_the_news_of_a_turn_without_an_answer_again() {
    let (mut room, pull, thread) = Room::read(answers(&["Three", "Four"]).turn(Plays::on("Two").hang()));
    room.news(&pull);
    let two = room.window.send(&thread, "Two");
    has(&room.received("Two"), &["new commits"]);
    room.window.command(Command::Stop { thread: thread.clone() }).unwrap();
    assert_eq!(room.window.end(&thread, &two).reply, None);
    room.window.status(&thread, ThreadStatus::Idle);
    let rewind = Command::Rewind { thread: thread.clone(), turn: two, files: false, text: None };
    room.window.command(rewind).unwrap();
    has(&room.say(&thread, "Three"), &["new commits", NEWS]);
    assert_eq!(room.say(&thread, "Four"), "Four");
}

#[test]
fn a_copy_of_a_review_reads_the_pull_request_and_cannot_change_it() {
    let reads = Plays::on("In the copy").mcp("app", "read_review", json!({})).say("It has a new commit.");
    let mut room = Room::new(answers(&["Once more"]).turn(pass()).turn(reads));
    let pull = room.pull("feat: the discount", full);
    let review = room.launch(&pull);
    room.window.show(&review);
    let copy = room.copy(&review);
    room.news(&pull);
    let before = room.app.claude.tools().len();
    let asked = room.say(&copy, "In the copy");
    has(&asked, &["in this copy of the conversation", "The review of team/app#7 stays in the first conversation"]);
    has(&asked, &["new commits", NEWS]);
    has_not(&asked, &[WHOLE]);
    has(&room.app.claude.answers("read_review").pop().unwrap(), &[WHOLE, "THE LAST LINE OF THE COMMENT"]);
    let tools = room.last_tools(before);
    has(&tools, &["read_review", "ask_decision"]);
    has_not(&tools, &["add_point", "finish_review", "withdraw_point", "update_point"]);
    let start = room.app.claude.starts().pop().unwrap().join(" ");
    let denied = start.split("--disallowedTools").nth(1).expect("the refused tools");
    has(denied, &["Edit", "Write"]);
    assert_eq!(room.say(&copy, "Once more"), "Once more", "it says one time that it is a copy");
    assert_eq!(room.window.replica.pulls[&pull].review.thread.as_ref(), Some(&review));
}

#[test]
fn a_copy_of_a_work_reads_the_ticket_and_gives_no_result() {
    let reads = Plays::on("In the copy").mcp("app", "read_ticket", json!({})).say("It changed.");
    let mut room = Room::new(answers(&["Once more"]).turn(gives("Plan", plan())).turn(reads));
    let work = room.start(&["plan"], "Keep the name of the file");
    let step = room.wait("plan", StepState::Asks);
    room.window.status(&work, ThreadStatus::Idle);
    let copy = room.copy(&work);
    room.jira.say(TICKET, "Juniper", "Only for the orders of the Netherlands.");
    let before = room.app.claude.tools().len();
    let asked = room.say(&copy, "In the copy");
    has(
        &asked,
        &["in this copy of the conversation", "The work on the ticket SHOP-12 stays in the first conversation"],
    );
    has(&asked, &["Someone changed the ticket SHOP-12", "Only for the orders of the Netherlands."]);
    let read = room.app.claude.answers("read_ticket").pop().unwrap();
    has(&read, &["<ticket key=\"SHOP-12\">", "Keep the name of the file", "THE LAST LINE OF THE PLAN"]);
    let tools = room.last_tools(before);
    has(&tools, &["read_ticket", "report_turn"]);
    has_not(&tools, &["finish_step"]);
    assert_eq!(room.say(&copy, "Once more"), "Once more");
    let now = room.window.replica.works.values().next().unwrap();
    assert_eq!((&now.thread, now.step("plan")), (&work, Some(&step)), "the copy changes no step");
}
