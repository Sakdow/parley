//! The program around the engine: its version, its commands and the bridge that Claude Code starts.

use crate::app::App;
use fake_claude::{Scenario, Turn as Plays};
use protocol::{
    Live, TurnState,
    wire::{self, ClientKind, FromEngine, ToEngine},
};
use std::{
    fs,
    io::{BufReader, Write as _},
    os::unix::net::UnixStream,
    process::{Output, Stdio},
};

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn the_commands_of_the_program_answer() {
    let mut app = App::new(Scenario::new());
    let doctor = app.engine().arg("doctor").output().unwrap();
    assert!(doctor.status.success(), "{}", text(&doctor));
    let logs = app.engine().arg("logs").output().unwrap();
    assert_eq!(text(&logs), app.state().join("logs").display().to_string());
    let trace = app.engine().arg("trace").output().unwrap();
    assert!(trace.status.success());
    let json: serde_json::Value = serde_json::from_slice(&fs::read(text(&trace)).unwrap()).unwrap();
    assert!(json["traceEvents"].as_array().is_some_and(|events| !events.is_empty()) || json.is_array(), "{json}");
    assert!(!app.engine().arg("nothing").output().unwrap().status.success());
    assert!(app.engine().arg("stop").output().unwrap().status.success());
    assert!(app.ends());
}

#[test]
fn a_window_can_stop_the_engine_when_it_has_no_work() {
    let mut app = App::new(Scenario::new());
    let mut window = app.window();
    window.tell(ToEngine::Shutdown { when_idle: true, by: None });
    assert!(app.ends());
}

#[test]
fn the_windows_hear_which_build_takes_the_data() {
    let mut app = App::new(Scenario::new());
    let mut window = app.window();
    // The first live message says that the window receives the broadcasts. The shutdown does not wait for it.
    window.until("the first live message", |window| (!window.live.is_empty()).then_some(()));
    let mut other = app.window();
    other.tell(ToEngine::Shutdown { when_idle: true, by: Some("2026.12.18.9".into()) });
    window.until("the build that takes the data", |window| {
        window.live.iter().find(|live| matches!(live, Live::Handover { to } if to == "2026.12.18.9")).map(drop)
    });
    assert!(app.ends());
}

#[test]
fn a_window_that_starts_to_follow_receives_what_the_engine_knows() {
    let app = App::new(Scenario::new());
    let mut window = app.window();
    window.until("the version of Claude Code", |window| window.replica.claude.ok.then_some(()));
    // As if the check ended after the snapshot of this window.
    window.replica.claude = protocol::ClaudeHealth::default();
    window.tell(ToEngine::Follow { seq: window.replica.seq });
    window.until("the version of Claude Code again", |window| window.replica.claude.ok.then_some(()));
}

#[test]
fn a_second_engine_leaves_the_first_one_alone() {
    let app = App::new(Scenario::new());
    let second = app.engine().stdin(Stdio::null()).output().unwrap();
    assert!(second.status.success(), "{}", String::from_utf8_lossy(&second.stderr));
    app.window();
}

#[test]
fn a_hook_without_the_engine_lets_claude_continue() {
    let mut app = App::new(Scenario::new());
    app.kill();
    let mut hook = app.engine();
    hook.args(["bridge", "hook"]).env("APP_THREAD", "t").stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut hook = hook.spawn().unwrap();
    let call = r#"{"hook_event_name":"InstructionsLoaded","file_path":"/repo/CLAUDE.md"}"#;
    hook.stdin.take().unwrap().write_all(call.as_bytes()).unwrap();
    let output = hook.wait_with_output().unwrap();
    assert!(output.status.success() && output.stdout.is_empty(), "{output:?}");
}

/// The window of another build that waits for the data. Its frames can have another version.
fn next_window(app: &App, version: u32) -> UnixStream {
    let mut stream = UnixStream::connect(link::socket_path(&app.state())).unwrap();
    wire::write(&mut stream, &ToEngine::Hello { version, client: ClientKind::Window }).unwrap();
    let welcome = wire::read(&mut BufReader::new(stream.try_clone().unwrap()), &mut Vec::new()).unwrap();
    assert!(matches!(welcome, Some(FromEngine::Welcome { .. })), "{welcome:?}");
    wire::write(&mut stream, &ToEngine::Shutdown { when_idle: true, by: Some("2026.12.18.9".into()) }).unwrap();
    stream
}

/// Claude works, another build waits for the data, then the user closes the window of the first build. The state of the
/// turn at the next start.
fn turn_after_a_handover(turn: Plays, version: u32, then: Option<ToEngine>) -> TurnState {
    let settings = r#"{ "claude": { "limits_mins": 0 }, "stop_secs": 0 }"#;
    let mut app = App::with_settings(Scenario::new().turn(turn), Some(settings));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Go");
    window.until("the work", |window| (!window.story(&thread, &turn).is_empty()).then_some(()));
    let mut next = next_window(&app, version);
    window.tell(ToEngine::Windows { count: 0 });
    drop(window);
    if let Some(frame) = then {
        wire::write(&mut next, &frame).unwrap();
    }
    assert!(app.ends());

    app.start();
    let mut window = app.window();
    window.show(&thread);
    window.turn(&thread, &turn).unwrap().state.clone()
}

#[test]
fn an_update_does_not_interrupt_claude() {
    let works = || Plays::new().say("I work.").wait(3000).say("Done.");
    for version in [wire::VERSION, wire::VERSION + 1] {
        assert_eq!(turn_after_a_handover(works(), version, None), TurnState::Done, "version {version}");
    }
}

#[test]
fn the_window_that_waits_can_stop_claude() {
    let hangs = || Plays::new().say("I work.").hang();
    for frame in [ToEngine::Shutdown { when_idle: false, by: None }, ToEngine::Windows { count: 0 }] {
        let state = turn_after_a_handover(hangs(), wire::VERSION, Some(frame.clone()));
        assert_eq!(state, TurnState::Interrupted, "{frame:?}");
    }
}
