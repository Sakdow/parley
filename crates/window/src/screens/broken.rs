//! What is missing or stopped on the computer, and the texts that only the app has.

use super::{Page, Screen, code::open_tree};
use crate::{
    client::{Ask as _, Incoming},
    go::{Go, Open, Overlay, Quit, Section, Target, TogglePanel},
};
use demo::{Demo, Twist};
use protocol::{ClaudeHealth, Command, LanguageState, Live, Query, Refusal, RefusalCode, Reply, wire::FromEngine};
use stage::Stage;
use std::time::Duration;
use ui::prelude::{Action, ElementId};

const PAUSE: Duration = Duration::from_millis(60);
const LOAD: Duration = Duration::from_millis(400);

fn thread() -> Page {
    Page::Thread("th_bug".into())
}

fn file(path: &str) -> Box<dyn Action> {
    Box::new(Go(Target::File { repo: "repo_nodes".into(), path: path.into(), line: Some(12) }))
}

pub fn all() -> Vec<Screen> {
    let server = |name, scene: fn() -> Demo, steps: fn(&mut Stage)| Screen {
        scene,
        steps,
        ..Screen::new(name, thread, vec![file("search/db.ts")])
    };
    let claude = |name, page: fn() -> Page, scene: fn() -> Demo| Screen {
        scene,
        steps: |stage| stage.wait(LOAD),
        ..Screen::new(name, page, Vec::new())
    };
    let tray = |name, scene: fn() -> Demo, steps: fn(&mut Stage)| Screen {
        scene,
        steps,
        ..Screen::new(name, thread, vec![Box::new(Open(Overlay::Tray))])
    };
    let code = |name, steps: fn(&mut Stage)| Screen { steps, ..Screen::new(name, thread, vec![Box::new(TogglePanel)]) };
    vec![
        server("server-loading", loading, |stage| stage.wait(LOAD)),
        server("server-missing", missing, |stage| stage.wait(LOAD)),
        server("server-missing-system", missing_system, |stage| stage.wait(LOAD)),
        server("server-installing", missing, |stage| {
            stage.wait(LOAD);
            stage.click("server-install");
            stage.wait(PAUSE);
        }),
        server("server-install-failed", no_network, |stage| {
            stage.wait(LOAD);
            stage.click("server-install");
            stage.wait(PAUSE);
        }),
        server("server-crashed", crashed, |stage| stage.wait(LOAD)),
        server("server-warning", partial, |stage| stage.wait(LOAD)),
        claude("claude-missing", thread, no_claude),
        ask_old_claude(),
        claude("claude-missing-welcome", || Page::Welcome, no_claude),
        claude("claude-missing-settings", || Page::Settings(Section::Claude), no_claude),
        tray("tray-broken", no_charts, |_| {}),
        tray("tray-reload", no_charts, reload),
        tray("tray-reload-failed", no_reload, reload),
        code("files-menu", |stage| {
            open_tree(stage);
            pick(stage, 1);
            stage.press("shift-f10");
            stage.press("down");
            stage.wait(PAUSE);
        }),
        code("files-new", |stage| {
            open_tree(stage);
            pick(stage, 1);
            stage.press("alt-n");
            stage.wait(PAUSE);
        }),
        code("files-rename-wrong", |stage| {
            open_tree(stage);
            pick(stage, 1);
            stage.press("f2");
            stage.press("ctrl-a");
            stage.write("../other");
            stage.press("enter");
            stage.wait(PAUSE);
        }),
        code("files-removed", |stage| {
            open_tree(stage);
            pick(stage, 1);
            stage.press("delete");
            stage.wait(LOAD);
        }),
        code("elsewhere", |stage| from_link(stage, Incoming::Elsewhere(OTHER_BUILD.into()))),
        code("elsewhere-ends", |stage| from_link(stage, Incoming::Handover(OTHER_BUILD.into()))),
        code("handover", |stage| {
            let live = Live::Handover { to: OTHER_BUILD.into() };
            from_link(stage, Incoming::Frame(Box::new(FromEngine::Live(live))));
        }),
        code("unsaved", |stage| {
            unsaved(stage);
            stage.in_window(|window, cx| window.dispatch_action(Box::new(Quit), cx));
            stage.wait(PAUSE);
        }),
        code("unsaved-refused", |stage| {
            unsaved(stage);
            change_the_disk(stage, "search/ingest.ts");
            stage.in_window(|window, cx| window.dispatch_action(Box::new(Quit), cx));
            stage.wait(PAUSE);
            stage.click("save-all");
            stage.wait(LOAD);
        }),
    ]
}

/// A build of development that shares the data of the app.
const OTHER_BUILD: &str = "0.1.0-dev";

/// What the link of the window says when another build has the data.
fn from_link(stage: &mut Stage, incoming: Incoming) {
    stage.wait(LOAD);
    stage.update(|cx| cx.client().update(cx, |client, cx| client.receive(vec![incoming], cx)));
    stage.wait(PAUSE);
}

/// Puts the cursor of the tree on a row.
fn pick(stage: &mut Stage, row: usize) {
    stage.right_click(("node", row));
    stage.press("escape");
}

/// Two files with a text that is not on the disk.
fn unsaved(stage: &mut Stage) {
    for path in ["search/db.ts", "search/ingest.ts"] {
        stage.in_window(|window, cx| window.dispatch_action(file(path), cx));
        stage.wait(LOAD);
        stage.write("// mine ");
    }
}

fn change_the_disk(stage: &mut Stage, path: &'static str) {
    stage.update(|cx| {
        let file = cx.ask(Query::File { repo: "repo_nodes".into(), path: path.into(), rev: None });
        cx.spawn(async move |cx| {
            let Ok(Reply::File(file)) = file.await else { return };
            let text = format!("// theirs\n{}", file.text);
            let write = Command::WriteFile { repo: "repo_nodes".into(), path: path.into(), text, base: file.hash };
            cx.update(|cx| cx.command(write));
        })
        .detach();
    });
    stage.wait(LOAD);
}

fn reload(stage: &mut Stage) {
    let at = (0..12usize).find(|at| stage.find(("reload", *at)).is_some_and(|found| found.visible()));
    if let Some(at) = at {
        stage.click(ElementId::from(("reload", at)));
    }
    stage.wait(PAUSE);
}

fn with(change: impl FnOnce(&mut Twist)) -> Demo {
    let mut demo = Demo::new();
    change(&mut demo.twist);
    demo
}

fn server(state: LanguageState) -> Demo {
    with(|twist| twist.server = Some(state))
}

fn loading() -> Demo {
    server(LanguageState::Loading { detail: "Indexing 45/104".into(), percent: Some(43) })
}

fn crashed() -> Demo {
    server(LanguageState::Crashed { reason: "JavaScript heap out of memory".into() })
}

fn partial() -> Demo {
    let warning = "tsconfig.json, line 14: unknown option 'moduleResolution'".into();
    server(LanguageState::Ready { warning: Some(warning) })
}

fn missing() -> Demo {
    server(LanguageState::Missing {
        tool: "typescript-language-server".into(),
        command: "npm install typescript-language-server typescript".into(),
        megabytes: 34,
        private: true,
    })
}

fn missing_system() -> Demo {
    server(LanguageState::Missing {
        tool: "typescript-language-server".into(),
        command: "npm install --global typescript-language-server".into(),
        megabytes: 34,
        private: false,
    })
}

fn no_network() -> Demo {
    let mut demo = missing();
    demo.twist.no_install = Some("npm cannot reach the registry".into());
    demo
}

fn no_claude() -> Demo {
    let mut demo = Demo::new();
    demo.claude = ClaudeHealth { path: None, version: None, wanted: "2.1".into(), ..ClaudeHealth::default() };
    demo
}

fn ask_old_claude() -> Screen {
    let then: Vec<Box<dyn Action>> = vec![Box::new(Open(Overlay::Ask))];
    Screen { scene: old_claude, ..Screen::new("claude-old", || Page::Work, then) }
}

fn old_claude() -> Demo {
    let mut demo = Demo::new();
    demo.claude = ClaudeHealth {
        path: Some("/usr/local/bin/claude".into()),
        version: Some("2.0.9".into()),
        wanted: "2.1".into(),
        ..ClaudeHealth::default()
    };
    demo
}

/// A server of tools does not start.
fn no_charts() -> Demo {
    with(|twist| twist.no_charts = true)
}

fn no_reload() -> Demo {
    let mut demo = no_charts();
    demo.twist.no_reload = Some(Refusal::new(RefusalCode::Failed, "the Claude process does not stop"));
    demo
}
