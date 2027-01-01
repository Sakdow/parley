//! The failures of the spec: each one happens here, on purpose.

use crate::app::App;
use fake_claude::{Scenario, Turn as Plays, write_file};
use protocol::{replica::ThreadGroup, *};
use serde_json::json;
use std::{
    fs,
    os::unix::fs::PermissionsExt as _,
    process::Stdio,
    time::{Duration, Instant},
};

#[test]
fn a_window_that_is_lost_does_not_stop_the_work() {
    let app = App::new(Scenario::new().turn(Plays::new().run("sleep 0.6").write_file("done.txt", "1").say("Done.")));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Go");
    window.until("the start", |window| (!window.story(&thread, &turn).is_empty()).then_some(()));
    drop(window);

    let mut window = app.window();
    window.show(&thread);
    assert_eq!(window.end(&thread, &turn).state, TurnState::Done);
    assert_eq!(window.story(&thread, &turn).last().unwrap(), "say Done.");
}

#[test]
fn closing_the_last_window_stops_the_engine_and_claude() {
    let settings = r#"{ "claude": { "limits_mins": 0 }, "stop_secs": 0 }"#;
    let mut app = App::with_settings(Scenario::new().turn(Plays::new().say("I work.").hang()), Some(settings));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Go");
    window.until("the start", |window| (!window.story(&thread, &turn).is_empty()).then_some(()));
    window.tell(wire::ToEngine::Windows { count: 0 });
    assert!(app.ends(), "the engine stops when the user closes the last window");

    app.start();
    let mut window = app.window();
    window.show(&thread);
    assert_eq!(window.turn(&thread, &turn).unwrap().state, TurnState::Interrupted, "Claude stops with the engine");
}

#[test]
fn an_engine_that_dies_loses_no_message() {
    let mut app = App::new(
        Scenario::new()
            .turn(Plays::on("first").say("I read it.").hang())
            .turn(Plays::on("second").say("Second."))
            .turn(Plays::new().say("I continue.")),
    );
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let first = window.send(&thread, "first");
    window.until("the first text", |window| (!window.story(&thread, &first).is_empty()).then_some(()));
    let second = window.send_when(&thread, "second", SendWhen::AfterTurn);
    let session = window.replica.threads[&thread].session.clone();
    app.kill();
    app.start();

    let mut window = app.window();
    window.show(&thread);
    let turn = window.turn(&thread, &first).unwrap();
    assert_eq!((turn.text.as_str(), &turn.state), ("first", &TurnState::Interrupted));
    assert_eq!(window.story(&thread, &first), ["say I read it."]);
    assert!(window.turn(&thread, &second).is_some_and(|turn| turn.text == "second"), "the message that waited is here");
    assert!(
        matches!(window.replica.threads[&thread].status, ThreadStatus::Interrupted { .. }),
        "{:?}",
        window.replica.threads[&thread].status
    );

    window.command(Command::Resume { thread: thread.clone() }).unwrap();
    window.until("the end of the work", |window| {
        let turns = &window.replica.open[&thread].turns;
        (turns.len() > 1 && turns.values().all(|turn| !turn.state.is_open())).then_some(())
    });
    window.status(&thread, ThreadStatus::Idle);
    assert!(session.is_some() && window.replica.threads[&thread].session == session, "the same session continues");
    assert!(app.claude.starts().last().unwrap().contains(&"--resume".to_string()));
}

#[test]
fn what_ran_in_the_background_of_an_engine_that_died_is_over() {
    let plays = Plays::new()
        .watch("make watch", 60_000, |then| then.say("Over."))
        .background("Look", |agent| agent.wait(60_000).say("Seen."), |then| then.say("Over."))
        .say("Started.");
    let mut app = App::new(Scenario::new().turn(plays));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Watch");
    window.end(&thread, &turn);
    window.until("the command and the agent", |window| (window.replica.threads[&thread].launched == 2).then_some(()));
    app.kill();
    app.start();

    let mut window = app.window();
    window.show(&thread);
    let now = &window.replica.threads[&thread];
    assert_eq!((now.launched, now.agents.len()), (0, 0));
    let running = |step: &&Step| matches!(&step.body, StepBody::Tool(tool) if tool.state == ToolState::Running);
    let left: Vec<_> = window.replica.open[&thread].steps_of(&turn).filter(running).collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_command_that_comes_twice_counts_once() {
    let mut app = App::new(Scenario::new());
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let outgoing = Outgoing {
        thread: thread.clone(),
        turn: TurnId::new(),
        text: "once".into(),
        attachments: Vec::new(),
        when: SendWhen::Now,
    };
    let id = CommandId::new();
    for _ in 0..2 {
        assert_eq!(window.command_as(id.clone(), Command::Send(outgoing.clone())), Ok(()));
    }
    window.end(&thread, &outgoing.turn);
    app.kill();
    app.start();
    let mut window = app.window();
    assert_eq!(window.command_as(id, Command::Send(outgoing)), Ok(()), "also after a restart");
    window.show(&thread);
    assert_eq!(window.replica.open[&thread].turns.len(), 1);
    assert_eq!(app.claude.received().iter().filter(|message| message["type"] == "user").count(), 1);
}

#[test]
fn a_permission_of_a_dead_session_says_why_it_is_too_late() {
    let asks = Plays::new().ask(write_file("a.txt", "1"), |plays| plays.say("Written."), |plays| plays.say("No."));
    let mut app = App::new(Scenario::new().turn(asks));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    window.send(&thread, "Go");
    let question = window.question(&thread);
    app.kill();
    app.start();
    let mut window = app.window();
    let refusal = window.decide(&question.id, Answer::Allow { always: false }).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::Expired);
    assert!(window.replica.next_decision(&thread).is_none(), "the question does not wait any more");
}

#[test]
fn an_unknown_message_of_claude_shows_as_it_is() {
    let app = App::new(Scenario::new().turn(Plays::new().raw(json!({ "type": "hologram", "size": 3 })).say("Done.")));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Go");
    assert_eq!(window.end(&thread, &turn).state, TurnState::Done);
    assert_eq!(window.story(&thread, &turn), ["raw hologram", "say Done."]);
}

#[test]
fn a_checkpoint_that_fails_does_not_stop_the_turn() {
    let app = App::new(Scenario::new().turn(Plays::new().write_file("b.txt", "1").say("Done.")));
    let folder = app.repo("nodes", &[("a.txt", "1\n")]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: window.repo("nodes") }]);
    // Git cannot write there, as on a full disk.
    fs::write(folder.join("a.txt"), "2\n").unwrap();
    let objects = folder.join(".git/objects");
    fs::set_permissions(&objects, fs::Permissions::from_mode(0o500)).unwrap();
    let turn = window.send(&thread, "Go");
    let ended = window.end(&thread, &turn);
    fs::set_permissions(&objects, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!((ended.state, ended.checkpoint), (TurnState::Done, None));
    assert!(folder.join("b.txt").exists());
    window.until("a warning", |window| {
        window
            .live
            .iter()
            .any(|live| matches!(live, Live::Trouble { thread: Some(id), .. } if *id == thread))
            .then_some(())
    });
}

#[test]
fn a_claude_that_crashes_ends_the_turn_with_its_reason() {
    let app = App::new(
        Scenario::new()
            .turn(Plays::on("Go").say("I start.").crash(7, "out of memory"))
            .turn(Plays::on("Again").say("Back.")),
    );
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Go");
    let ended = window.end(&thread, &turn);
    assert!(
        matches!(&ended.state, TurnState::Failed { reason } if reason.contains("out of memory")),
        "{:?}",
        ended.state
    );
    let turn = window.send(&thread, "Again");
    assert_eq!(window.end(&thread, &turn).state, TurnState::Done, "the next message starts Claude again");
}

#[test]
fn a_claude_that_dies_in_the_middle_of_a_text_leaves_what_it_wrote() {
    let piece = |text: &str| {
        let delta = json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}});
        json!({"type": "stream_event", "event": delta, "parent_tool_use_id": null})
    };
    let dies = Plays::on("Go").say("I start.").raw(piece("The cause is ")).raw(piece("the cache")).crash(7, "killed");
    let app = App::new(Scenario::new().turn(dies));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Go");
    window.end(&thread, &turn);
    assert_eq!(window.story(&thread, &turn), ["say I start.", "say The cause is the cache"]);
}

#[test]
fn a_second_engine_leaves_and_the_first_one_stops_after_its_work() {
    let mut app = App::new(Scenario::new().turn(Plays::new().run("sleep 0.8").say("Done.")));
    let second = app.engine().stdin(Stdio::null()).output().unwrap();
    assert!(second.status.success(), "two windows can start an engine at the same time");

    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Go");
    window.until("the start", |window| (!window.story(&thread, &turn).is_empty()).then_some(()));
    let start = Instant::now();
    assert!(app.engine().arg("stop").output().unwrap().status.success());
    assert_eq!(window.end(&thread, &turn).state, TurnState::Done, "the turn ends first");
    assert!(app.ends(), "then the engine");
    assert!(start.elapsed() > Duration::from_millis(400));
    assert!(!link::socket_path(&app.state()).exists());
}

#[test]
fn two_windows_of_two_workspaces_see_the_same_engine() {
    let app = App::new(Scenario::new());
    let (one, two) = (app.repo("nodes", &[("a", "1")]), app.repo("pages", &[("a", "1")]));
    let (mut left, mut right) = (app.window(), app.window());
    let work = left.workspace("Work", &[&one]);
    let home = right.workspace("Home", &[&two]);
    let thread = left.thread(&work, vec![Subject::Repo { repo: left.repo("nodes") }]);
    let turn = left.send(&thread, "hello");
    left.end(&thread, &turn);
    right.until("the thread of the other window", |window| window.replica.threads.get(&thread).map(drop));
    right.status(&thread, ThreadStatus::Idle);
    assert!(right.replica.threads_in(&home, ThreadGroup::Recent).is_empty(), "a window shows its workspace");
    assert_eq!(left.replica.workspaces.len(), 2);
}

#[test]
fn a_repository_that_moved_takes_its_threads_and_sends_the_message_again() {
    let app = App::new(Scenario::new().turn(Plays::new().say("Here.")));
    let old = app.repo("shop", &[("a.txt", "1")]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&old]);
    let repo = window.repo("shop");
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: repo.clone() }]);
    let new = old.with_file_name("shop-renamed");
    fs::rename(&old, &new).unwrap();
    let turn = window.send(&thread, "Go");
    let failed = window.end(&thread, &turn);
    assert!(matches!(failed.failure, Some(TurnFailure::NotSent(_))), "{:?}", failed.failure);

    let Reply::Moved(moved) = window.ask(Query::MovedRepo { repo: repo.clone() }).unwrap() else { panic!("no answer") };
    let new = fs::canonicalize(&new).unwrap();
    assert!(moved.missing);
    assert_eq!(moved.candidates.iter().map(|found| &found.path).collect::<Vec<_>>(), [&new], "the same history");

    window.command(Command::MoveRepo { repo: repo.clone(), path: new.clone() }).unwrap();
    window.until("the message leaves again", |window| {
        (window.turn(&thread, &turn)?.state == TurnState::Done).then_some(())
    });
    assert_eq!(window.replica.repos[&repo].path, new);
    assert_eq!(window.story(&thread, &turn), ["say Here."]);
    let Reply::Moved(moved) = window.ask(Query::MovedRepo { repo }).unwrap() else { panic!("no answer") };
    assert!(!moved.missing);
    let faults: Vec<_> = window.replica.faults.values().map(|fault| fault.last.code.clone()).collect();
    assert!(faults.is_empty(), "the thread tells the user: {faults:?}");
}

#[test]
fn a_repository_learns_its_remote_at_the_next_start() {
    let mut app = App::new(Scenario::new());
    let folder = app.repo("shop", &[("a.txt", "1")]);
    let mut window = app.window();
    window.workspace("Work", &[&folder]);
    let repo = window.repo("shop");
    assert_eq!(window.replica.repos[&repo].slug, None);
    app.git(&folder, &["remote", "add", "origin", "https://forge.example/team/shop.git"]);
    drop(window);
    app.kill();

    app.start();
    let mut window = app.window();
    let slug = window.until("the remote of the repository", |window| window.replica.repos[&repo].slug.clone());
    assert_eq!(slug, "team/shop");
}

#[test]
fn a_draft_stays_after_a_restart() {
    let mut app = App::new(Scenario::new());
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    window.command(Command::Draft { thread: thread.clone(), text: "Corrige la page 2".into() }).unwrap();
    drop(window);
    app.kill();

    app.start();
    let window = app.window();
    let draft = window.replica.threads[&thread].draft.clone().map(|draft| draft.text);
    assert_eq!(draft.as_deref(), Some("Corrige la page 2"));
}
