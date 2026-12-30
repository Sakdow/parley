//! The states of the page of the code: the files of a copy, its change, and the worktrees.

use super::{Page, Screen};
use crate::go::{Go, Target};
use demo::Demo;
use protocol::RepoId;
use stage::Stage;
use std::time::Duration;
use ui::prelude::{Action, ElementId};

/// The copies come, then the change, then the file.
const LOAD: Duration = Duration::from_millis(400);

fn loaded(stage: &mut Stage) {
    (0..3).for_each(|_| stage.wait(LOAD));
}

fn readme() -> RepoId {
    RepoId::from("repo_nodes").in_worktree(&"th_readme".into())
}

fn changes(repo: RepoId) -> Vec<Box<dyn Action>> {
    vec![Box::new(Go(Target::Changes { repo, path: None, turn: false }))]
}

fn worktrees(stage: &mut Stage) {
    loaded(stage);
    stage.click("tab-worktrees");
    loaded(stage);
}

pub fn all() -> Vec<Screen> {
    let screen = |name, then: Vec<Box<dyn Action>>, steps: fn(&mut Stage)| Screen {
        scene: Demo::new,
        steps,
        ..Screen::new(name, || Page::Files, then)
    };
    vec![
        screen("files", vec![], |stage| {
            loaded(stage);
            stage.click(("change", 1_usize));
            stage.wait(LOAD);
        }),
        screen("files-first", vec![], loaded),
        screen("files-change", changes("repo_nodes".into()), loaded),
        screen("files-ship", changes(readme()), loaded),
        screen("files-commit", changes("repo_pages".into()), loaded),
        screen("files-more", changes("repo_nodes".into()), |stage| {
            loaded(stage);
            stage.click("file-more");
        }),
        screen("files-write", vec![], |stage| {
            loaded(stage);
            stage.write("// mine ");
            stage.wait(LOAD);
        }),
        screen("files-find", vec![], |stage| {
            loaded(stage);
            stage.press("ctrl-p");
            stage.write("page");
            loaded(stage);
        }),
        screen("files-pick", vec![], |stage| {
            loaded(stage);
            stage.click("pick-copy");
        }),
        screen("files-path", vec![], |stage| {
            loaded(stage);
            stage.click(("path", 0_usize));
            stage.wait(LOAD);
        }),
        screen("files-names", vec![], |stage| {
            loaded(stage);
            stage.click("file-names");
            stage.wait(LOAD);
        }),
        screen("worktrees", vec![], worktrees),
        screen("worktrees-new", vec![], |stage| {
            worktrees(stage);
            stage.click("new-worktree");
        }),
        screen("worktrees-more", vec![], |stage| {
            worktrees(stage);
            stage.click(("copy-more", 1_usize));
        }),
        screen("worktrees-remove", vec![], |stage| {
            worktrees(stage);
            stage.click(("copy-more", 1_usize));
            stage.click(ElementId::NamedInteger("copy-menu".into(), 4));
        }),
    ]
}
