//! The worktrees of the repositories: what the page Code shows of them and what it does with them.

use crate::app::{App, Window};
use fake_claude::{Scenario, Turn as Plays};
use protocol::*;
use std::fs;

const FILE: (&str, &str) = ("src/a.ts", "export const a = 1;\n");

fn copies(window: &mut Window, workspace: &WorkspaceId) -> Vec<RepoCopy> {
    match window.ask(Query::Copies { workspace: workspace.clone() }).unwrap() {
        Reply::Copies(copies) => copies,
        other => panic!("{other:?}"),
    }
}

fn changes(window: &mut Window, copy: &RepoId, all: bool) -> Vec<String> {
    match window.ask(Query::CopyChanges { copy: copy.clone(), all }).unwrap() {
        Reply::Changes(repos) => repos.into_iter().flat_map(|repo| repo.files).map(|file| file.path).collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_worktree_of_the_user_comes_changes_goes_and_comes_back() {
    let app = App::new(Scenario::new());
    let folder = app.repo("nodes", &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let repo = window.repo("nodes");
    let first = copies(&mut window, &workspace);
    assert_eq!((first.len(), first[0].id.clone(), first[0].main), (1, repo.clone(), true));

    window.command(Command::AddCopy { repo: repo.clone(), branch: None }).unwrap();
    let copy = copies(&mut window, &workspace).pop().unwrap();
    assert_eq!((copy.main, copy.branch.as_deref(), copy.is_over()), (false, Some("try/1"), false));
    let file = Query::File { repo: copy.id.clone(), path: FILE.0.into(), rev: None };
    assert!(matches!(window.ask(file.clone()).unwrap(), Reply::File(file) if file.text == FILE.1));
    assert!(matches!(window.ask(Query::CopySize { copy: copy.id.clone() }).unwrap(), Reply::Size(1..)));

    assert!(changes(&mut window, &copy.id, false).is_empty());
    fs::write(copy.path.join("src/b.ts"), "export const b = 1;\n").unwrap();
    assert_eq!(changes(&mut window, &copy.id, false), ["src/b.ts"]);
    window.until("the news of the worktree", |window| {
        let changed = |live: &Live| matches!(live, Live::FilesChanged { repo, .. } if *repo == copy.id);
        fs::write(copy.path.join("src/b.ts"), "export const b = 2;\n").unwrap();
        window.live.iter().any(changed).then_some(())
    });

    let refused = window.command(Command::RemoveCopy { copy: copy.id.clone(), lose: false }).unwrap_err();
    assert_eq!(refused.code, RefusalCode::WrongState);
    app.git(&copy.path, &["add", "."]);
    app.git(&copy.path, &["commit", "-q", "-m", "feat: b"]);
    assert_eq!(changes(&mut window, &copy.id, false), Vec::<String>::new());
    assert_eq!(changes(&mut window, &copy.id, true), ["src/b.ts"]);
    window.command(Command::RemoveCopy { copy: copy.id.clone(), lose: false }).unwrap();
    assert!(!copy.path.exists());
    assert_eq!(copies(&mut window, &workspace).len(), 1);
    assert_eq!(window.ask(file).unwrap_err().code, RefusalCode::NotFound);

    window.command(Command::AddCopy { repo: repo.clone(), branch: copy.branch.clone() }).unwrap();
    let back = copies(&mut window, &workspace).pop().unwrap();
    assert_eq!((back.path, back.ahead, back.files), (copy.path, 1, 1));
    let main = window.command(Command::RemoveCopy { copy: repo, lose: true }).unwrap_err();
    assert_eq!(main.code, RefusalCode::Invalid);
}

#[test]
fn a_thread_that_comes_back_from_the_archive_works_again_in_its_folder() {
    let app = App::new(Scenario::new().turn(Plays::on("slow").write_file("one.txt", "1").hang()));
    let folder = app.repo("nodes", &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let repo = window.repo("nodes");
    let one = window.thread(&workspace, vec![Subject::Repo { repo: repo.clone() }]);
    let turn = window.send(&one, "slow");
    window.until("the first file", |window| (!window.story(&one, &turn).is_empty()).then_some(()));
    let two = window.thread(&workspace, vec![Subject::Repo { repo }]);
    let turn = window.send(&two, "Look at the nodes");
    assert_eq!(window.end(&two, &turn).state, TurnState::Done);
    let place = window.replica.threads[&two].cwd.clone().unwrap();
    let branch = app.git(&place, &["branch", "--show-current"]);
    assert_ne!(place, folder);

    let archive = |window: &mut Window| {
        window.command(Command::Archive { thread: two.clone() }).unwrap();
        window.until("the worktree goes", |_| (!place.exists()).then_some(()));
    };
    archive(&mut window);
    window.command(Command::Unarchive { thread: two.clone() }).unwrap();
    window.until("the worktree comes back", |_| place.join(FILE.0).exists().then_some(()));
    assert_eq!(app.git(&place, &["branch", "--show-current"]), branch);

    archive(&mut window);
    let turn = window.send(&two, "Go on");
    assert_eq!(window.end(&two, &turn).state, TurnState::Done, "a message brings it back too");
    assert!(place.join(FILE.0).exists() && !window.replica.threads[&two].archived);
    let args = app.claude.starts().pop().unwrap();
    assert!(args.iter().any(|arg| arg == "--resume"), "the conversation goes on: {args:?}");

    archive(&mut window);
    app.git(&folder, &["checkout", "-q", "--ignore-other-worktrees", branch.trim()]);
    let turn = window.send(&two, "Go on again");
    assert_eq!(window.end(&two, &turn).state, TurnState::Done, "the user took its branch in the clone");
    assert_ne!(app.git(&place, &["branch", "--show-current"]), branch);
}

#[test]
fn the_removal_of_the_worktree_of_a_thread_closes_the_thread() {
    let plays = Scenario::new()
        .turn(Plays::on("slow").write_file("one.txt", "1").hang())
        .turn(Plays::on("other").write_file("two.txt", "2").say("Done."));
    let app = App::new(plays);
    let folder = app.repo("nodes", &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let repo = window.repo("nodes");
    let one = window.thread(&workspace, vec![Subject::Repo { repo: repo.clone() }]);
    let turn = window.send(&one, "slow");
    window.until("the first file", |window| (!window.story(&one, &turn).is_empty()).then_some(()));
    let two = window.thread(&workspace, vec![Subject::Repo { repo: repo.clone() }]);
    let turn = window.send(&two, "other");
    window.end(&two, &turn);

    let copy = copies(&mut window, &workspace).pop().unwrap();
    assert_eq!((copy.thread.as_ref(), copy.dirty, copy.id.clone()), (Some(&two), 1, repo.in_worktree(&two)));
    window.command(Command::UpdateCopy { copy: copy.id.clone() }).unwrap();
    window.command(Command::RemoveCopy { copy: copy.id.clone(), lose: true }).unwrap();
    assert!(!copy.path.exists() && window.replica.threads[&two].archived);
    assert!(folder.join("one.txt").exists());
}
