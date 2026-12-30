//! The session against `fake-claude`.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use claude::{
    Answer, Error, Event, Exited, Launch, MessageState, Permission, Session, Stopped, TurnEnd, answered, find_binary,
    questions,
};
use fake_claude::{Fake, Scenario, Turn, bin_path, edit_file, mcp, run, tool, write_file};
use protocol::{Mode, ServerStatus, ToolState};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};
use tokio::{sync::mpsc, time::timeout};

/// Far more than a test needs. A test that waits this long is blocked.
const PATIENCE: Duration = Duration::from_secs(20);

struct Talk {
    session: Session,
    events: mpsc::Receiver<Event>,
    fake: Fake,
}

impl Talk {
    fn start(turns: impl IntoIterator<Item = Turn>) -> Self {
        Self::with(&turns.into_iter().fold(Scenario::new(), Scenario::turn), |_| {})
    }

    fn with(scenario: &Scenario, change: impl FnOnce(&mut Launch)) -> Self {
        let fake = Fake::new(scenario);
        let mut launch = Launch { binary: bin_path(), cwd: fake.cwd(), env: fake.env(), ..Launch::default() };
        change(&mut launch);
        let (session, events) = Session::start(launch).unwrap();
        Self { session, events, fake }
    }

    fn send(&self, text: &str) -> String {
        self.session.send(text, &[], true).unwrap()
    }

    async fn until<T>(&mut self, mut found: impl FnMut(&Event) -> Option<T>) -> (T, Vec<Event>) {
        let mut seen = Vec::new();
        loop {
            match timeout(PATIENCE, self.events.recv()).await {
                Ok(Some(event)) => {
                    let value = found(&event);
                    seen.push(event);
                    if let Some(value) = value {
                        return (value, seen);
                    }
                }
                Ok(None) => panic!("the session ended after {seen:#?}"),
                Err(_) => panic!("nothing came after {seen:#?}"),
            }
        }
    }

    async fn turn(&mut self) -> (TurnEnd, Vec<Event>) {
        self.until(|event| if let Event::TurnEnd(end) = event { Some((**end).clone()) } else { None }).await
    }

    async fn permission(&mut self) -> Permission {
        self.until(|event| if let Event::Permission(asked) = event { Some((**asked).clone()) } else { None }).await.0
    }

    async fn exited(&mut self) -> Exited {
        let exited =
            self.until(|event| if let Event::Exited(exited) = event { Some(exited.clone()) } else { None }).await.0;
        assert_eq!(timeout(PATIENCE, self.events.recv()).await, Ok(None), "nothing comes after the end");
        exited
    }

    async fn file(&self, name: &str) -> String {
        let path = self.fake.cwd().join(name);
        let start = Instant::now();
        loop {
            match fs::read_to_string(&path) {
                Ok(text) if !text.is_empty() => return text.trim().to_owned(),
                _ if start.elapsed() > PATIENCE => panic!("{} does not come", path.display()),
                _ => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        }
    }
}

fn texts(events: &[Event]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|event| if let Event::Text { text, .. } = event { Some(text.as_str()) } else { None })
        .collect()
}

fn states(events: &[Event]) -> Vec<ToolState> {
    events.iter().filter_map(|event| if let Event::ToolEnd(end) = event { Some(end.state) } else { None }).collect()
}

fn alive(pid: &str) -> bool {
    let state = Command::new("ps").args(["-o", "stat=", "-p", pid]).output().unwrap().stdout;
    let state = String::from_utf8_lossy(&state).trim().to_owned();
    !state.is_empty() && !state.starts_with('Z')
}

async fn ends(pid: &str) {
    let start = Instant::now();
    while alive(pid) {
        assert!(start.elapsed() < PATIENCE, "the process {pid} still runs");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn say_after(answer: &'static str) -> impl Fn(Turn) -> Turn {
    move |turn| turn.say(answer)
}

#[tokio::test]
async fn a_turn_gives_the_live_text_then_the_blocks() {
    let mut talk = Talk::start([Turn::new().think("A greeting.").say("Hello, how are you?")]);
    let id = talk.send("hi");
    let (end, events) = talk.turn().await;
    let live: String = events
        .iter()
        .filter_map(|e| if let Event::TextDelta { text, .. } = e { Some(text.as_str()) } else { None })
        .collect();
    assert_eq!(live, "Hello, how are you?");
    assert_eq!(texts(&events), ["Hello, how are you?"]);
    assert!(matches!(events[0], Event::Started { ref models, .. } if models.len() == 3));
    assert!(events.contains(&Event::Thinking { text: "A greeting.".into(), parent: None }));
    assert!(events.contains(&Event::TurnStart { messages: vec![id.clone()] }));
    assert_eq!((end.messages, end.error, end.interrupted, end.alone), (vec![id.clone()], None, false, false));
    let ready = events.iter().find_map(|e| if let Event::Ready(ready) = e { Some(ready) } else { None }).unwrap();
    assert_eq!(ready.session, talk.session.id());
    let (fill, _) = talk.until(|event| if let Event::ContextFill(fill) = event { Some(*fill) } else { None }).await;
    assert_eq!(fill.size, 200_000);
    talk.session.close().await;
    assert_eq!(talk.exited().await, Exited { code: Some(0), ..Exited::default() });
    assert_eq!(talk.session.send("more", &[], true), Err(Error::Gone));
}

#[tokio::test]
async fn a_tool_gives_its_start_and_its_end() {
    let turn = Turn::new().write_file("src/a.rs", "fn a() {}").then(edit_file("src/b.rs", "x", "y")).run("echo out");
    let mut talk = Talk::start([turn]);
    talk.send("go");
    let (_, events) = talk.turn().await;
    assert_eq!(states(&events), [ToolState::Done, ToolState::Failed, ToolState::Done]);
    let targets: Vec<_> = events
        .iter()
        .filter_map(|e| if let Event::ToolStart(s) = e { Some(s.target.as_str()) } else { None })
        .collect();
    assert_eq!(targets, ["src/a.rs", "src/b.rs", "echo out"]);
    assert!(events.iter().any(|event| matches!(event, Event::ToolEnd(end) if end.output == "out")));
    assert_eq!(fs::read_to_string(talk.fake.cwd().join("src/a.rs")).unwrap(), "fn a() {}");
}

#[tokio::test]
async fn an_allowed_permission_runs_the_changed_command() {
    let turn = Turn::new().ask(run("echo first"), say_after("ran"), say_after("refused"));
    let mut talk = Talk::start([turn.clone(), turn]);
    talk.send("go");
    let asked = talk.permission().await;
    assert_eq!((asked.tool.as_str(), asked.target.as_str(), asked.interactive), ("Bash", "echo first", false));
    let answer = Answer::Allow { input: Some(json!({"command": "echo second"})), always: asked.rule.clone() };
    talk.session.answer_permission(&asked.id, answer).unwrap();
    assert_eq!(talk.session.answer_permission(&asked.id, Answer::allow()), Err(Error::NotWaiting));
    let (_, events) = talk.turn().await;
    assert!(events.iter().any(|event| matches!(event, Event::ToolEnd(end) if end.output == "second")));
    assert_eq!(texts(&events), ["ran"]);
    talk.send("again");
    let (_, events) = talk.turn().await;
    assert!(!events.iter().any(|event| matches!(event, Event::Permission(_))), "the rule holds");
}

#[tokio::test]
async fn a_refused_permission_tells_claude_why() {
    let mut talk = Talk::start([Turn::new().ask(write_file("a.txt", "no"), say_after("ran"), say_after("refused"))]);
    talk.send("go");
    let asked = talk.permission().await;
    talk.session.answer_permission(&asked.id, Answer::deny("Not this file.")).unwrap();
    let (_, events) = talk.turn().await;
    assert_eq!(states(&events), [ToolState::Refused]);
    assert!(events.iter().any(|event| matches!(event, Event::ToolEnd(end) if end.output == "Not this file.")));
    assert_eq!(texts(&events), ["refused"]);
    assert!(!talk.fake.cwd().join("a.txt").exists());
}

#[tokio::test]
async fn a_question_takes_the_choice_of_the_user() {
    let mut talk = Talk::start([Turn::new().question("Tea or coffee?", &["Tea", "Coffee"])]);
    talk.send("go");
    let asked = talk.permission().await;
    assert!(asked.interactive && asked.rule.is_none());
    assert_eq!(questions(&asked.input)[0].choices.len(), 2);
    let input = Some(answered(&asked.input, &["Coffee".into()]));
    talk.session.answer_permission(&asked.id, Answer::Allow { input, always: None }).unwrap();
    let (_, events) = talk.turn().await;
    assert!(events.iter().any(|event| matches!(event, Event::ToolEnd(end) if end.output.contains("Coffee"))));
}

#[tokio::test]
async fn a_stop_keeps_the_session() {
    let mut talk = Talk::start([Turn::new().say("Wait.").hang(), Turn::new().say("Back."), Turn::new().hang()]);
    let first = talk.send("go");
    talk.until(|event| matches!(event, Event::Text { .. }).then_some(())).await;
    assert_eq!(talk.session.interrupt().await, Ok(Stopped::Kept { cancelled: vec![] }));
    let (end, _) = talk.turn().await;
    assert!(end.interrupted && end.error.is_none());
    let stopped = Event::Message { id: first, state: MessageState::Cancelled };
    talk.until(|event| (*event == stopped).then_some(())).await;
    talk.send("again");
    assert_eq!(texts(&talk.turn().await.1), ["Back."]);
    talk.send("last");
    talk.until(|event| matches!(event, Event::TurnStart { .. }).then_some(())).await;
    talk.session.interrupt().await.unwrap();
    talk.session.close().await;
    assert_eq!(talk.exited().await.code, Some(1), "the code of a stopped turn is not a crash");
}

#[tokio::test]
async fn a_stop_closes_the_permission_and_the_messages_that_wait() {
    let mut talk = Talk::start([Turn::new().ask(run("echo no"), |t| t, |t| t), Turn::new().say("Back.")]);
    talk.send("go");
    let asked = talk.permission().await;
    let waiting = talk.send("and then this");
    talk.until(|event| matches!(event, Event::Message { state: MessageState::Queued, .. }).then_some(())).await;
    assert_eq!(talk.session.interrupt().await, Ok(Stopped::Kept { cancelled: vec![waiting.clone()] }));
    let (end, events) = talk.turn().await;
    assert!(end.interrupted);
    assert!(events.contains(&Event::PermissionGone { id: asked.id.clone() }));
    assert!(events.contains(&Event::Message { id: waiting, state: MessageState::Cancelled }));
    assert_eq!(states(&events), [ToolState::Refused]);
    assert_eq!(talk.session.answer_permission(&asked.id, Answer::allow()), Err(Error::NotWaiting));
    talk.send("again");
    assert_eq!(texts(&talk.turn().await.1), ["Back."]);
}

#[tokio::test]
async fn a_message_joins_the_turn_that_runs_a_tool() {
    let first = Turn::new().ask(tool("Read", json!({"file_path": "/a"}), "text"), say_after("done"), |t| t);
    let mut talk = Talk::start([first, Turn::on("banana").say("yellow")]);
    let first = talk.send("go");
    let asked = talk.permission().await;
    let second = talk.send("banana");
    talk.until(|event| matches!(event, Event::Message { state: MessageState::Queued, .. }).then_some(())).await;
    talk.session.answer_permission(&asked.id, Answer::allow()).unwrap();
    let (end, events) = talk.turn().await;
    assert_eq!(end.messages, [first, second.clone()]);
    let after = events.iter().find_map(|event| match event {
        Event::Message { id, state: MessageState::Taken { after } } if *id == second => after.clone(),
        _ => None,
    });
    assert!(after.is_some() && after != end.reply, "Claude spoke before the message and after it");
    assert_eq!(texts(&events), ["done", "yellow"]);
}

/// Claude works with three tools. A message comes during the first one.
async fn during_the_work(asks: bool, answer: Turn) -> Vec<Event> {
    let read = || tool("Read", json!({"file_path": "/a"}), "text");
    let first = Turn::new().ask(read(), |t| t, |t| t).run("true").run("true").say("done");
    let scenario = [first, answer, Turn::on("No answer yet").say("reminded")].into_iter();
    let scenario = scenario.fold(Scenario::new(), Scenario::turn);
    let mut talk = Talk::with(&scenario, |launch| launch.unanswered = Some("No answer yet.".into()));
    talk.send("go");
    let asked = talk.permission().await;
    let id = talk.session.send("banana", &[], asks).unwrap();
    talk.until(|event| matches!(event, Event::Message { state: MessageState::Queued, .. }).then_some(())).await;
    talk.session.answer_permission(&asked.id, Answer::allow()).unwrap();
    let (end, events) = talk.turn().await;
    assert!(end.messages.contains(&id), "the message joined the turn");
    events
}

#[tokio::test]
async fn a_message_without_an_answer_comes_back_at_the_next_step() {
    let silent = Turn::on("banana");
    assert_eq!(texts(&during_the_work(true, silent.clone()).await), ["done", "reminded"]);
    assert_eq!(texts(&during_the_work(false, silent).await), ["done"], "a message of the app wants no answer");
}

#[tokio::test]
async fn a_program_that_ignores_the_stop_must_resume() {
    let mut talk = Talk::with(&Scenario::new().stubborn().turn(Turn::new().run("echo $$ > pid; sleep 300")), |_| {});
    talk.send("go");
    let pid = talk.file("pid").await;
    assert_eq!(talk.session.interrupt().await, Ok(Stopped::MustResume));
    assert!(!talk.session.is_running());
    assert_eq!(talk.exited().await.code, None);
    ends(&pid).await;
}

#[tokio::test]
async fn a_signal_is_enough_when_the_program_only_lost_its_input() {
    let mut talk = Talk::start([Turn::new().say("Wait.").hang()]);
    talk.send("go");
    talk.until(|event| matches!(event, Event::Text { .. }).then_some(())).await;
    assert!(Command::new("kill").args(["-INT", &talk.session.pid().to_string()]).status().unwrap().success());
    let (end, _) = talk.turn().await;
    assert!(end.interrupted);
    assert_eq!(talk.exited().await.code, Some(0));
    assert_eq!(talk.session.interrupt().await, Err(Error::Gone));
}

#[tokio::test]
async fn a_crash_gives_the_code_and_the_errors() {
    let mut talk = Talk::start([Turn::new().say("Bye.").crash(7, "out of memory")]);
    talk.send("go");
    assert_eq!(
        talk.exited().await,
        Exited { code: Some(7), stderr: "out of memory".into(), cause: None, memory: None }
    );
    assert_eq!(talk.session.limits().await, Err(Error::Gone));
    assert_eq!(talk.session.interrupt().await, Err(Error::Gone));
}

#[tokio::test]
async fn an_unknown_message_stays_readable() {
    let message = json!({"type": "hologram", "size": 3});
    let mut talk = Talk::start([Turn::new().raw(message.clone()).say("Still here.")]);
    talk.send("go");
    let (_, events) = talk.turn().await;
    assert!(events.contains(&Event::Unknown { kind: "hologram".into(), json: message }));
    assert_eq!(texts(&events), ["Still here."]);
}

#[tokio::test]
async fn an_unknown_request_is_refused_so_claude_goes_on() {
    let request = json!({"type": "control_request", "request_id": "r1", "request": {"subtype": "dance"}});
    let mut talk = Talk::start([Turn::new().raw(request).say("Still here.")]);
    talk.send("go");
    talk.turn().await;
    talk.session.close().await;
    let answers: Vec<_> = talk.fake.received().into_iter().filter(|m| m["response"]["request_id"] == "r1").collect();
    assert_eq!(answers[0]["response"]["subtype"], "error");
}

#[tokio::test]
async fn a_slow_consumer_blocks_neither_the_stop_nor_the_answers() {
    let text = "word ".repeat(4_000);
    let steps = Turn::new().stream(&text, 4_000, 0);
    let steps = (0..400).fold(steps, |turn, n| turn.tool("Read", json!({"n": n}), "text"));
    let mut talk = Talk::start([steps.run("echo yes > reached").hang()]);
    talk.send("go");
    talk.file("reached").await;
    assert!(talk.session.limits().await.unwrap().week.is_some());
    assert_eq!(talk.session.interrupt().await, Ok(Stopped::Kept { cancelled: vec![] }));
    let (end, events) = talk.turn().await;
    assert!(end.interrupted);
    assert_eq!(texts(&events), [text.as_str()]);
    let pieces = events.iter().filter(|event| matches!(event, Event::TextDelta { .. })).count();
    assert!(pieces < 1_000, "{pieces} pieces");
    let started = events.iter().filter(|event| matches!(event, Event::ToolStart(_))).count();
    assert_eq!((started, states(&events).len()), (401, 401));
}

#[tokio::test]
async fn a_resumed_session_keeps_its_identifier() {
    let mut first = Talk::start([Turn::new().say("One.")]);
    first.send("go");
    first.turn().await;
    let id = first.session.id().to_owned();
    first.session.close().await;
    let mut second = Talk::with(&Scenario::new(), |launch| launch.session = Some(id.clone()));
    second.send("hello");
    second.turn().await;
    assert_eq!(second.session.id(), id);
    let args = &second.fake.starts()[0];
    let at = args.iter().position(|arg| arg == "--resume").unwrap();
    assert_eq!(args[at + 1], id);
    assert!(first.fake.starts()[0].contains(&"--session-id".to_owned()));
}

#[tokio::test]
async fn a_lost_conversation_has_a_cause() {
    let mut talk = Talk::with(&Scenario::new().lost_session(), |launch| launch.session = Some("gone".into()));
    let exited = talk.exited().await;
    assert_eq!((exited.code, exited.cause.as_deref()), (Some(1), Some("resume_target_not_found")));
    assert!(exited.stderr.contains("gone"));
}

#[tokio::test]
async fn two_sessions_do_not_mix() {
    let mut one = Talk::start([Turn::new().stream("one one one", 10, 5)]);
    let mut two = Talk::start([Turn::new().ask(run("echo two"), say_after("two"), |t| t)]);
    assert_ne!(one.session.id(), two.session.id());
    one.send("go");
    two.send("go");
    let asked = two.permission().await;
    let (_, events) = one.turn().await;
    assert_eq!(texts(&events), ["one one one"]);
    assert_eq!(one.session.answer_permission(&asked.id, Answer::allow()), Err(Error::NotWaiting));
    assert_eq!(one.session.interrupt().await, Ok(Stopped::Kept { cancelled: vec![] }));
    two.session.answer_permission(&asked.id, Answer::allow()).unwrap();
    let (end, events) = two.turn().await;
    assert!(!end.interrupted);
    assert_eq!(texts(&events), ["two"]);
}

#[tokio::test]
async fn a_dropped_session_leaves_no_process() {
    let talk = Talk::start([Turn::new().run("echo $$ > pid; sleep 300")]);
    talk.send("go");
    let command = talk.file("pid").await;
    let program = talk.session.pid().to_string();
    assert!(alive(&command) && alive(&program));
    let Talk { session, events, fake } = talk;
    drop(session);
    ends(&program).await;
    ends(&command).await;
    drop((events, fake));
}

#[tokio::test]
async fn a_dropped_stubborn_session_is_killed() {
    let scenario = Scenario::new().stubborn().turn(Turn::new().run("echo $$ > pid; sleep 300"));
    let talk = Talk::with(&scenario, |_| {});
    talk.send("go");
    let command = talk.file("pid").await;
    let program = talk.session.pid().to_string();
    let Talk { session, fake, .. } = talk;
    drop(session);
    ends(&program).await;
    ends(&command).await;
    drop(fake);
}

#[tokio::test]
async fn a_subagent_gives_its_steps_under_its_call() {
    let turn = Turn::new().agent("Look around", |t| t.run("echo inner").say("Found.")).say("All good.");
    let mut talk = Talk::start([turn]);
    talk.send("go");
    let (_, events) = talk.turn().await;
    let call =
        events.iter().find_map(|e| if let Event::ToolStart(s) = e { Some(s.call.clone()) } else { None }).unwrap();
    let inner = events.iter().filter_map(|e| if let Event::ToolStart(s) = e { s.parent.clone() } else { None });
    assert!(inner.eq([call.clone()]));
    assert!(events.contains(&Event::Text { text: "Found.".into(), parent: Some(call) }));
    assert!(events.contains(&Event::Text { text: "All good.".into(), parent: None }));
}

#[tokio::test]
async fn a_background_agent_asks_after_the_turn_then_claude_continues_alone() {
    let work = |turn: Turn| turn.ask(run("echo inner"), |t| t, |t| t);
    let mut talk = Talk::start([Turn::new().background("Long work", work, say_after("It is over.")).say("Started.")]);
    talk.send("go");
    let (_, events) = talk.turn().await;
    let call =
        events.iter().find_map(|e| if let Event::ToolStart(s) = e { Some(s.call.clone()) } else { None }).unwrap();
    let tasks =
        events.iter().find_map(|e| if let Event::Background { tasks } = e { Some(tasks.clone()) } else { None });
    assert_eq!(tasks.unwrap()[0].text, "Long work");
    let asked = talk.permission().await;
    assert_eq!(asked.parent, Some(call));
    talk.session.answer_permission(&asked.id, Answer::allow()).unwrap();
    let (end, events) = talk.turn().await;
    assert!(end.alone && end.messages.is_empty());
    assert!(events.contains(&Event::TurnStart { messages: vec![] }));
    assert!(events.contains(&Event::Background { tasks: vec![] }));
    assert_eq!(texts(&events), ["It is over."]);
}

#[tokio::test]
async fn an_error_of_the_service_ends_the_turn_and_keeps_the_session() {
    let mut talk = Talk::start([Turn::new().fail("API Error: 529 overloaded"), Turn::new().say("Back.")]);
    talk.send("go");
    let (end, _) = talk.turn().await;
    assert_eq!(end.error.as_deref(), Some("API Error: 529 overloaded"));
    assert!(!end.interrupted);
    talk.send("again");
    assert_eq!(texts(&talk.turn().await.1), ["Back."]);
}

#[tokio::test]
async fn the_limits_come_from_the_turn_and_on_demand() {
    let mut talk = Talk::start([Turn::new().limits(61.0, 12.0)]);
    let before = talk.session.limits().await.unwrap();
    assert!(before.five_hours.unwrap().percent < 61.0 && !before.heavy.is_empty());
    talk.send("go");
    let (_, events) = talk.turn().await;
    let limits = events.iter().find_map(|e| if let Event::Limits(limits) = e { Some(limits) } else { None }).unwrap();
    assert_eq!(limits.five_hours.unwrap().percent.round(), 61.0);
    assert_eq!(talk.session.limits().await.unwrap().five_hours.unwrap().percent, 61.0);
    let usage = talk.session.context().await.unwrap();
    assert_eq!(usage.weights[0].label, "system_prompt");
    assert!(usage.fill.unwrap().used > 0);
}

#[tokio::test]
async fn an_unattended_session_refuses_a_write() {
    let write = |name: &str| Turn::new().write_file(name, "x");
    let mut talk = Talk::with(&Scenario::new().turn(write("a.txt")), |launch| launch.unattended = true);
    talk.send("one");
    assert_eq!(states(&talk.turn().await.1), [ToolState::Refused]);
    assert!(!talk.fake.cwd().join("a.txt").exists());
}

#[tokio::test]
async fn the_mode_changes_during_the_session() {
    let write = |name: &str| Turn::new().write_file(name, "x");
    let mut talk = Talk::with(&Scenario::new().turn(write("a.txt")), |launch| launch.mode = Mode::Plan);
    talk.session.set_mode(Mode::Auto).await.unwrap();
    talk.send("one");
    assert_eq!(states(&talk.turn().await.1), [ToolState::Done]);
    assert!(talk.fake.cwd().join("a.txt").exists());
}

#[tokio::test]
async fn the_model_and_the_servers_change_during_the_session() {
    let call = || Turn::new().then(mcp("app", "show", json!({})));
    let config = json!({"mcpServers": {"app": {"command": "/nowhere/app"}}});
    let mut talk = Talk::with(&Scenario::new().turn(call()).turn(call()), |launch| {
        launch.mcp_config = config;
        launch.allowed_tools = vec!["mcp__app".into()];
    });
    let ready = |event: &Event| if let Event::Ready(ready) = event { Some((**ready).clone()) } else { None };
    talk.send("one");
    let (first, _) = talk.until(ready).await;
    assert!(matches!(first.servers[0].status, ServerStatus::Failed { .. }));
    assert_eq!(states(&talk.turn().await.1), [ToolState::Failed]);
    talk.session.set_model(Some("small")).await.unwrap();
    talk.session.set_server("app", false).await.unwrap();
    talk.send("two");
    let (second, _) = talk.until(ready).await;
    assert_eq!((second.model.as_str(), &second.servers[0].status), ("small", &ServerStatus::Unknown));
}

#[tokio::test]
async fn an_image_goes_with_the_text() {
    let mut talk = Talk::start([]);
    let image = claude::Image::new(b"\x89PNG\r\n\x1a\n".to_vec()).unwrap();
    talk.session.send("look", &[image], true).unwrap();
    assert_eq!(texts(&talk.turn().await.1), ["look"]);
    let message = talk.fake.received().into_iter().find(|message| message["type"] == "user").unwrap();
    let source = &message["message"]["content"][1]["source"];
    assert_eq!((&source["media_type"], &source["data"]), (&Value::from("image/png"), &Value::from("iVBORw0KGgo=")));
}

#[tokio::test]
async fn the_session_does_not_start_without_a_program_or_a_folder() {
    let here = std::env::temp_dir();
    let missing = Launch { binary: "/nowhere/claude".into(), cwd: here, ..Launch::default() };
    assert!(Session::start(missing).is_err());
    let nowhere = Launch { binary: bin_path(), cwd: "/nowhere/folder".into(), ..Launch::default() };
    let Err(error) = Session::start(nowhere) else { panic!() };
    assert!(format!("{error:#}").contains("/nowhere/folder"));
}

#[tokio::test]
async fn the_fake_program_passes_the_check_of_the_version() {
    let health = find_binary(Some(Path::new(&bin_path()))).await;
    assert!(health.ok, "{health:?}");
    assert_eq!(health.version.as_deref(), Some(fake_claude::VERSION));
}
