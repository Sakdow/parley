//! The states of the code and of the debugger.

use super::{Page, Screen};
use crate::{
    client::Ask as _,
    go::{Go, Target, TogglePanel},
};
use demo::Demo;
use protocol::{Command, TextEdit};
use stage::Stage;
use std::time::Duration;
use ui::prelude::{Action, ElementId};

const PAUSE: Duration = Duration::from_millis(60);
const LOAD: Duration = Duration::from_millis(400);
const FLOW: &str = "flowchart LR\n  A[Question] --> B{Near parts?}\n  B -->|yes| C[(Pages)]\n  B -->|no| D[No answer]";

fn thread() -> Page {
    Page::Thread("th_bug".into())
}

fn file(path: &str, line: Option<u32>) -> Box<dyn Action> {
    Box::new(Go(Target::File { repo: "repo_nodes".into(), path: path.into(), line }))
}

/// The file comes, then its text, then its diagrams.
fn drawn(stage: &mut Stage) {
    (0..3).for_each(|_| stage.wait(LOAD));
}

/// Beside a thread, the files wait behind their button.
pub fn open_tree(stage: &mut Stage) {
    stage.wait(LOAD);
    stage.click("toggle-files");
    stage.wait(LOAD);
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
        screen("code", vec![Box::new(TogglePanel)], |stage| stage.wait(LOAD)),
        screen("code-menu", vec![Box::new(TogglePanel)], |stage| {
            stage.wait(LOAD);
            stage.click("change-name");
            stage.wait(PAUSE);
        }),
        screen("code-files", vec![Box::new(TogglePanel)], open_tree),
        screen("code-thread", vec![Box::new(TogglePanel)], |stage| {
            open_tree(stage);
            stage.click(ElementId::NamedInteger("changes-since".into(), 0));
            stage.wait(LOAD);
        }),
        screen("code-part", vec![Box::new(TogglePanel)], |stage| {
            open_tree(stage);
            stage.click(ElementId::NamedInteger("changes-since".into(), 0));
            stage.click("toggle-files");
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
            write_elsewhere(stage, "search/db.ts", "// theirs");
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
        Screen {
            scene: Demo::new,
            steps: |stage| stage.wait(LOAD),
            ..Screen::new("code-same", || Page::Thread("th_spec".into()), vec![])
        },
        screen("folder-wrong", vec![folder("tables")], |stage| stage.wait(LOAD)),
        screen("folder-rule", vec![folder("songs")], |stage| stage.wait(LOAD)),
        screen("folder-none", vec![folder("credentials")], |stage| stage.wait(LOAD)),
        screen("binary", vec![file("search/pages.bin", None)], |stage| stage.wait(LOAD)),
        screen("image", vec![file("search/pipeline.png", None)], |stage| stage.wait(LOAD)),
        screen("image-full", vec![file("search/pipeline.png", None)], |stage| {
            stage.wait(LOAD);
            stage.click("picture");
            stage.wait(PAUSE);
        }),
        screen("image-broken", vec![file("search/broken.png", None)], |stage| stage.wait(LOAD)),
        screen("svg", vec![file("search/flow.svg", None)], |stage| stage.wait(LOAD)),
        screen("page", vec![file("search/README.md", None)], drawn),
        screen("mermaid", vec![file("search/flow.mmd", None)], drawn),
        screen("diagram", vec![Box::new(ui::ExpandDiagram(FLOW.into()))], drawn),
        screen("svg-source", vec![file("search/flow.svg", Some(4))], |stage| stage.wait(LOAD)),
        screen("huge", vec![file("fixtures/pages.sql", None)], |stage| stage.wait(LOAD)),
        screen("long", vec![file("fixtures/pages.ts", Some(12_000))], |stage| stage.wait(LOAD)),
    ]
}

fn right(stage: &mut Stage, count: usize) {
    for _ in 0..count {
        stage.press("right");
    }
}

/// Another program adds a line at the end of a file of the repository.
pub fn write_elsewhere(stage: &mut Stage, path: &str, line: &str) {
    let end = (u32::MAX, 1);
    let edit = TextEdit { path: path.into(), from: end, to: end, text: format!("{line}\n") };
    stage.update(|cx| cx.command(Command::ApplyEdits { repo: "repo_nodes".into(), edits: vec![edit] }));
    stage.wait(PAUSE);
}
