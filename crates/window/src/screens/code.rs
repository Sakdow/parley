//! The states of the code, of the terminal and of the debugger.

use super::{Page, Screen};
use crate::go::{Go, Target};
use demo::Demo;
use stage::Stage;
use std::time::Duration;
use ui::prelude::{Action, ElementId};

const PAUSE: Duration = Duration::from_millis(60);
const LOAD: Duration = Duration::from_millis(400);

fn thread() -> Page {
    Page::Thread("th_bug".into())
}

fn file(path: &str, line: Option<u32>) -> Box<dyn Action> {
    Box::new(Go(Target::File { repo: "repo_nodes".into(), path: path.into(), line }))
}

fn folder(folder: &str) -> Box<dyn Action> {
    Box::new(Go(Target::Folder { repo: "repo_nodes".into(), folder: folder.into() }))
}

#[allow(clippy::too_many_lines, reason = "one entry for each screen")]
pub fn all() -> Vec<Screen> {
    let screen = |name, then: Vec<Box<dyn Action>>, steps: fn(&mut Stage)| Screen {
        scene: Demo::new,
        steps,
        ..Screen::new(name, thread, then)
    };
    vec![
        screen("code", Vec::new(), |stage| stage.wait(LOAD)),
        screen("code-thread", Vec::new(), |stage| {
            stage.wait(LOAD);
            stage.click(ElementId::NamedInteger("changes-since".into(), 1));
            stage.wait(LOAD);
        }),
        screen("file-card", vec![file("search/db.ts", Some(133))], |stage| {
            stage.wait(LOAD);
            right(stage, 17);
            stage.press("shift-f12");
            stage.wait(PAUSE);
            stage.press("alt-f12");
            stage.wait(PAUSE);
        }),
        screen("problems", vec![file("search/ingest.ts", None)], |stage| {
            stage.wait(LOAD);
            stage.click("problems");
            stage.press("f8");
            stage.wait(PAUSE);
        }),
        screen("file-fix", vec![file("search/ingest.ts", Some(35))], |stage| {
            stage.wait(LOAD);
            stage.press("f8");
            stage.press("alt-enter");
            stage.wait(PAUSE);
        }),
        screen("file-rename", vec![file("search/db.ts", Some(133))], |stage| {
            stage.wait(LOAD);
            right(stage, 17);
            stage.press("f2");
            stage.wait(PAUSE);
        }),
        screen("file-line", vec![file("search/db.ts", Some(133))], |stage| {
            stage.wait(LOAD);
            stage.press("ctrl-g");
            stage.write("40:3");
            stage.wait(PAUSE);
        }),
        screen("file-pick", vec![file("search/db.ts", Some(120))], |stage| {
            // The editor shows its selection only in the window that the user has.
            stage.in_window(|window, _| window.activate_window());
            stage.wait(LOAD);
            for _ in 0..4 {
                stage.press("shift-down");
            }
        }),
        screen("file-author", vec![file("search/db.ts", Some(40))], |stage| {
            stage.wait(LOAD);
            stage.press("down");
            stage.wait(LOAD);
            stage.wait(LOAD);
        }),
        screen("file-gone", vec![file("search/old.ts", None)], |stage| stage.wait(LOAD)),
        screen("file-find", vec![file("search/db.ts", Some(120))], |stage| {
            stage.wait(LOAD);
            stage.press("ctrl-f");
            stage.write("page");
            stage.wait(PAUSE);
        }),
        screen("file-complete", vec![file("search/db.ts", Some(134))], |stage| {
            stage.wait(LOAD);
            stage.write("re");
            stage.wait(LOAD);
        }),
        screen("file-changed", vec![file("search/db.ts", Some(12))], |stage| {
            stage.wait(LOAD);
            stage.write("// mine");
            stage.press("enter");
            stage.press("ctrl-`");
            stage.wait(PAUSE);
            run(stage, &["echo '// theirs' >> search/db.ts"]);
            stage.wait(LOAD);
        }),
        screen("tests", vec![file("search/db.test.ts", None)], |stage| {
            stage.wait(LOAD);
            for _ in 0..4 {
                stage.press("ctrl-shift-t");
                stage.wait(LOAD);
                for _ in 0..8 {
                    stage.press("down");
                }
            }
            stage.wait(LOAD);
        }),
        screen("debug", vec![file("search/db.ts", Some(133))], |stage| {
            stage.wait(LOAD);
            stage.press("f9");
            stage.press("f5");
            stage.wait(LOAD);
        }),
        screen("shell", Vec::new(), |stage| {
            terminal(stage);
            run(stage, &["colors", "git status", "npm test"]);
            stage.wait(Duration::from_millis(900));
        }),
        screen("drawer-shell", vec![file("search/db.ts", Some(133))], |stage| {
            stage.wait(LOAD);
            stage.press("ctrl-`");
            stage.wait(PAUSE);
            run(stage, &["npm run test"]);
            stage.wait(Duration::from_millis(900));
        }),
        screen("shell-menu", Vec::new(), |stage| {
            terminal(stage);
            run(stage, &["menu"]);
            stage.press("down");
            stage.wait(PAUSE);
        }),
        Screen {
            scene: Demo::new,
            steps: |stage| stage.wait(LOAD),
            ..Screen::new("code-same", || Page::Thread("th_spec".into()), vec![])
        },
        screen("shells", Vec::new(), |stage| {
            terminal(stage);
            run(stage, &["menu"]);
            stage.press("down");
            stage.click("new-terminal");
            stage.wait(PAUSE);
            run(stage, &["ls", "exit 2"]);
        }),
        screen("folder-wrong", vec![folder("tables")], |stage| stage.wait(LOAD)),
        screen("folder-rule", vec![folder("songs")], |stage| stage.wait(LOAD)),
        screen("folder-none", vec![folder("credentials")], |stage| stage.wait(LOAD)),
        screen("binary", vec![file("search/pipeline.png", None)], |stage| stage.wait(LOAD)),
        screen("huge", vec![file("fixtures/pages.sql", None)], |stage| stage.wait(LOAD)),
        screen("long", vec![file("fixtures/pages.ts", Some(12_000))], |stage| stage.wait(LOAD)),
    ]
}

fn right(stage: &mut Stage, count: usize) {
    for _ in 0..count {
        stage.press("right");
    }
}

/// A terminal in its own tab.
fn terminal(stage: &mut Stage) {
    stage.click("add-subject");
    stage.click(ElementId::NamedInteger("add".into(), 2));
    stage.wait(PAUSE);
    stage.click("terminal-screen");
}

fn run(stage: &mut Stage, lines: &[&str]) {
    for line in lines {
        stage.write(line);
        stage.press("enter");
        stage.wait(PAUSE);
    }
}
