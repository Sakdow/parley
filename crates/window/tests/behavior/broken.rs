//! What is missing or stopped on the computer: the language server, Claude Code, the servers of a thread.

use crate::common::*;
use demo::Demo;
use protocol::{ClaudeHealth, Command, LanguageState, Login, Outgoing, SendWhen, TurnId};
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::{
    Page, Shell,
    client::Ask as _,
    go::{Go, Open, Overlay, Target},
    screens,
};

const LOAD: Duration = Duration::from_millis(400);

fn scene(demo: Demo, page: Page) -> Stage {
    let mut stage = Stage::new(Look::default()).expect("a stage");
    stage.update(|cx| screens::install(demo, cx));
    stage.open(stage::SIZE, |window, cx| Shell::new(None, Some(page), window, cx)).expect("the window opens");
    stage.wait(ANSWER);
    stage
}

fn file(stage: &mut Stage, path: &str) {
    dispatch(stage, Go(Target::File { repo: "repo_nodes".into(), path: path.into(), line: None }));
    stage.wait(LOAD);
}

fn with_server(state: Option<LanguageState>, change: impl FnOnce(&mut demo::Twist)) -> Stage {
    let mut demo = Demo::new();
    demo.twist.server = state;
    change(&mut demo.twist);
    let mut stage = scene(demo, Page::Thread("th_bug".into()));
    file(&mut stage, "search/db.ts");
    stage
}

fn missing(private: bool) -> Option<LanguageState> {
    let command = "npm install typescript-language-server".to_string();
    Some(LanguageState::Missing { tool: "typescript-language-server".into(), command, megabytes: 34, private })
}

#[test]
fn a_missing_server_installs_then_works() {
    let mut stage = with_server(missing(true), |_| {});
    assert!(label(&mut stage, "server").contains("typescript-language-server"));
    stage.click("server-install");
    stage.wait(ANSWER);
    assert!(label(&mut stage, "server").starts_with("Installing"), "{}", label(&mut stage, "server"));

    stage.wait(Duration::from_millis(1_300));
    assert!(!is_there(&mut stage, "server"), "a server that loads needs nothing from the user");
    stage.wait(LOAD);
    assert!(label(&mut stage, "server-work").contains("43%"));

    stage.wait(Duration::from_millis(1_500));
    assert!(!is_there(&mut stage, "server-work") && !is_there(&mut stage, "server"));
}

#[test]
fn an_install_that_fails_says_why_and_can_start_again() {
    let mut stage = with_server(missing(true), |twist| twist.no_install = Some("pas de réseau".into()));
    stage.click("server-install");
    stage.wait(ANSWER);
    assert!(label(&mut stage, "server").contains("pas de réseau"));
    assert!(is_there(&mut stage, "server-install"));
}

#[test]
fn a_server_of_the_system_gives_its_command() {
    let mut stage = with_server(missing(false), |_| {});
    assert!(!is_there(&mut stage, "server-install"));
    stage.click("server-copy");
    assert_eq!(clipboard(&mut stage), "npm install typescript-language-server");
    stage.click("server-look");
    stage.wait(ANSWER);
    assert!(label(&mut stage, "server").contains("still not found"));
}

#[test]
fn a_crashed_server_starts_again() {
    let mut stage = with_server(Some(LanguageState::Crashed { reason: "out of memory".into() }), |_| {});
    assert!(label(&mut stage, "server").contains("out of memory"));
    stage.click("server-install");
    stage.wait(LOAD);
    assert!(!is_there(&mut stage, "server"));
    assert!(is_there(&mut stage, "server-work"));
}

#[test]
fn a_closed_line_comes_back_only_with_another_state() {
    let mut stage = with_server(missing(true), |_| {});
    stage.click("server-close");
    assert!(!is_there(&mut stage, "server"));
    file(&mut stage, "search/ingest.ts");
    assert!(!is_there(&mut stage, "server"), "the same program is missing for each file");

    stage.update(|cx| {
        cx.command(Command::InstallLanguage { repo: "repo_nodes".into(), language: "TypeScript".into() });
    });
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "server"));
}

#[test]
fn a_wait_shorter_than_a_blink_shows_nothing() {
    let mut stage = with_server(None, |_| {});
    assert!(!is_there(&mut stage, "server") && !is_there(&mut stage, "server-work"));
}

fn health(version: Option<&str>) -> ClaudeHealth {
    ClaudeHealth {
        path: version.map(|_| "/usr/local/bin/claude".into()),
        version: version.map(Into::into),
        wanted: "2.1".into(),
        ..ClaudeHealth::default()
    }
}

#[test]
fn a_thread_says_that_claude_is_missing_until_it_is_there() {
    let mut demo = Demo::new();
    demo.claude = health(None);
    let mut stage = scene(demo, Page::Thread("th_bug".into()));
    assert!(label(&mut stage, "claude-need").contains("not found"));
    stage.click("claude-command");
    assert!(clipboard(&mut stage).contains("install"));

    stage.click("claude-check");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "claude-same"), "a check that finds the same problem says it");
}

#[test]
fn a_check_that_finds_claude_takes_the_card_away() {
    let mut demo = Demo::new();
    demo.claude = health(Some("2.0.9"));
    demo.twist.check = Some(ClaudeHealth { version: Some("2.1.4".into()), ok: true, ..health(Some("2.0.9")) });
    let mut stage = scene(demo, Page::Work);
    dispatch(&mut stage, Open(Overlay::Ask));
    assert!(label(&mut stage, "claude-need").contains("2.0.9"));
    stage.click("claude-check");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "claude-need"));
}

#[test]
fn a_thread_that_the_login_stopped_goes_on_after_the_sign_in() {
    let mut stage = scene(Demo::signed_out(), Page::Thread("th_chairs".into()));
    assert!(label(&mut stage, "claude-need").contains("Claude is signed out"));
    assert!(label(&mut stage, ("ended", 1usize)).contains("signed out"));
    assert!(!is_there(&mut stage, ("go-on", 1usize)), "the login does not work yet");

    stage.click("claude-sign-in");
    stage.wait(ANSWER);
    assert!(label(&mut stage, "claude-need").contains("Finish in your browser"));
    stage.click("claude-cancel-sign-in");
    stage.wait(Duration::from_secs(2));
    assert!(is_there(&mut stage, "claude-sign-in"), "a cancel brings the button back");

    stage.click("claude-sign-in");
    stage.wait(Duration::from_secs(2));
    assert!(!is_there(&mut stage, "claude-need"));
    let status = stage.update(|cx| cx.replica().threads[&"th_chairs".into()].status.clone());
    assert!(!status.is_signed_out(), "{status:?}");
}

#[test]
fn a_thread_that_did_not_go_on_proposes_it_once_the_login_works() {
    let mut demo = Demo::signed_out();
    demo.claude.login = Login::Fine;
    let mut stage = scene(demo, Page::Thread("th_chairs".into()));
    assert!(!is_there(&mut stage, "claude-need"));
    stage.click(("go-on", 1usize));
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, ("go-on", 1usize)));
}

#[test]
fn a_sign_in_that_failed_says_why() {
    let mut demo = Demo::signed_out();
    demo.claude.login = Login::Failed { reason: "nobody signed in".into() };
    let mut stage = scene(demo, Page::Thread("th_chairs".into()));
    let card = label(&mut stage, "claude-need");
    assert!(card.contains("Sign-in failed") && card.contains("Nobody signed in"), "{card}");
    assert!(is_there(&mut stage, "claude-sign-in"));
}

#[test]
fn nothing_shows_before_the_engine_looked() {
    let mut demo = Demo::new();
    demo.claude = ClaudeHealth::default();
    let mut stage = scene(demo, Page::Thread("th_bug".into()));
    assert!(!is_there(&mut stage, "claude-need"));
}

fn reload(stage: &mut Stage) -> usize {
    (0..12usize).find(|at| is_there(stage, ("reload", *at))).expect("a server that is down")
}

#[test]
fn a_server_that_is_down_starts_again_with_the_next_message() {
    let mut demo = Demo::new();
    demo.twist.no_charts = true;
    let mut stage = scene(demo, Page::Thread("th_bug".into()));
    stage.wait(LOAD);
    assert_eq!(label(&mut stage, "knows"), "Claude’s context, a tool failed");
    dispatch(&mut stage, Open(Overlay::Tray));
    let at = (0..12_usize)
        .find(|at| {
            stage.find(("broken", *at)).is_some_and(|row| row.label().is_some_and(|l| l.contains("Failed to start")))
        })
        .expect("a server that does not start");
    stage.click(("reload", at));
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("reload-wait", at)) && !is_there(&mut stage, ("reload", at)));

    command(
        &mut stage,
        Command::Send(Outgoing {
            thread: "th_bug".into(),
            turn: TurnId::new(),
            text: "Continue".into(),
            attachments: Vec::new(),
            when: SendWhen::Now,
        }),
    );
    for _ in 0..12 {
        stage.wait(LOAD);
    }
    assert!(!is_there(&mut stage, ("reload-wait", at)) && !is_there(&mut stage, ("reload", at)));
}

#[test]
fn a_reload_that_fails_says_why() {
    let mut stage = open("tray-reload-failed");
    let at = reload(&mut stage);
    assert!(is_there(&mut stage, ("reload", at)));
    assert!(label(&mut stage, ("broken", at)).contains("does not stop"));
}
