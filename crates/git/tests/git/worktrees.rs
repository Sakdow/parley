use crate::sandbox::{Sandbox, strings};
use git::{Change, Error};
use std::fs;

#[test]
fn a_worktree_is_a_separate_folder_on_a_new_branch() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.hook("post-checkout", "exit 1");
    work.write("a.txt", "not committed\n");
    let under = sandbox.path("state/trees");
    let tree = work.repo.add_worktree(&under, "thread/one", None).unwrap();
    assert_eq!((tree.path.clone(), tree.branch.as_deref()), (under.join("work-thread-one"), Some("thread/one")));
    assert_eq!(fs::read_to_string(tree.path.join("a.txt")).unwrap(), "one\ntwo\nthree\n");
    assert_eq!(work.repo.status().unwrap().branch.as_deref(), Some("main"));

    let all = work.repo.worktrees().unwrap();
    assert_eq!(all.len(), 2);
    assert!(all[0].main && !all[1].main && !all[1].missing && all[1].head == Some(work.head()));

    let inside = sandbox.git.repo(&tree.path);
    fs::write(tree.path.join("a.txt"), "in the tree\n").unwrap();
    inside.checkpoints("refs/checkpoints").save("cp_1").unwrap();
    inside.commit(&strings(&["a.txt"]), "in the tree").unwrap();
    assert_eq!(inside.status().unwrap().branch.as_deref(), Some("thread/one"));
    inside.checkpoints("refs/checkpoints").restore("cp_1").unwrap();
    assert_eq!(work.read("a.txt"), "not committed\n");

    assert!(work.repo.add_worktree(&under, "thread/one", None).is_err());
    assert!(work.repo.add_worktree(&under, "bad name", None).is_err());
    assert!(work.repo.add_worktree(&under, "thread/two", Some("nope")).is_err());
}

#[test]
fn a_worktree_with_changes_is_not_removed_unless_forced() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write(".gitignore", "*.log\n");
    work.commit("rules");
    let tree = work.repo.add_worktree(&sandbox.path("trees"), "one", None).unwrap();
    fs::write(tree.path.join("run.log"), "ignored").unwrap();
    fs::write(tree.path.join("new.txt"), "precious").unwrap();
    let error = work.repo.remove_worktree(&tree.path, false).unwrap_err();
    assert!(matches!(&error, Error::Dirty { files } if files == &["new.txt"]), "{error}");
    assert!(tree.path.exists());

    fs::remove_file(tree.path.join("new.txt")).unwrap();
    work.repo.remove_worktree(&tree.path, false).unwrap();
    assert!(!tree.path.exists());
    assert_eq!(work.run(&["branch", "--list", "one"]).trim(), "one");

    let tree = work.repo.add_worktree(&sandbox.path("trees"), "two", Some("HEAD~1")).unwrap();
    sandbox.repo("trees/work-two/inner");
    assert!(matches!(work.repo.remove_worktree(&tree.path, false), Err(Error::Dirty { .. })));
    fs::write(tree.path.join("new.txt"), "x").unwrap();
    work.repo.remove_worktree(&tree.path, true).unwrap();
    assert!(work.repo.remove_worktree(&work.root, true).is_err());
    assert!(work.exists("a.txt"));
}

#[test]
fn a_worktree_that_someone_deleted_can_still_be_removed() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let tree = work.repo.add_worktree(&sandbox.path("trees"), "one", None).unwrap();
    fs::remove_dir_all(&tree.path).unwrap();
    assert!(work.repo.worktrees().unwrap()[1].missing);
    work.repo.remove_worktree(&tree.path, false).unwrap();
    work.repo.remove_worktree(&tree.path, false).unwrap();
    assert_eq!(work.repo.worktrees().unwrap().len(), 1);
}

#[test]
fn a_detached_worktree_follows_the_commit_that_it_is_given() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let first = work.head();
    work.write("a.txt", "new\n");
    let second = work.commit("second");
    let path = sandbox.path("trees/work-pr-7");

    let tree = work.repo.detached_worktree(&path, &first).unwrap();
    assert_eq!((tree.branch, tree.head), (None, Some(first.clone())));
    assert_eq!(fs::read_to_string(path.join("a.txt")).unwrap(), "one\ntwo\nthree\n");

    let tree = work.repo.detached_worktree(&path, &second).unwrap();
    assert_eq!(tree.head, Some(second));
    assert_eq!(fs::read_to_string(path.join("a.txt")).unwrap(), "new\n");
    assert_eq!(work.repo.status().unwrap().branch.as_deref(), Some("main"), "the clone keeps its branch");

    fs::remove_dir_all(&path).unwrap();
    let tree = work.repo.detached_worktree(&path, &first).unwrap();
    assert_eq!(tree.head, Some(first), "a deleted folder comes back");
    assert!(work.repo.detached_worktree(&path, "nope").is_err());
}

#[test]
fn a_folder_knows_where_it_stands_against_the_default_branch() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    sandbox.remote(&work, "team/work.git");
    let tree = work.repo.add_worktree(&sandbox.path("trees"), "fix/one", None).unwrap();
    let inside = sandbox.git.repo(&tree.path);
    let new = inside.standing().unwrap();
    assert_eq!(
        (new.branch.as_deref(), new.base.as_deref(), new.size),
        (Some("fix/one"), Some("main"), Change::default())
    );

    fs::write(tree.path.join("a.txt"), "one\ntwo\n").unwrap();
    inside.commit(&strings(&["a.txt"]), "one line less").unwrap();
    fs::write(tree.path.join("new.txt"), "x\ny\n").unwrap();
    work.write("b.txt", "b\n");
    work.commit("main moves");
    work.run(&["push", "--quiet", "origin", "main"]);
    let now = inside.standing().unwrap();
    assert_eq!((now.ahead, now.behind, now.dirty, now.loose), (1, 1, 1, false));
    assert_eq!(now.size, Change { files: 2, added: 2, removed: 1 });
    let start = inside.branch_start().unwrap();
    assert_eq!(inside.working_diff(start.as_deref(), None).unwrap().len(), 2);

    assert_eq!(inside.bring_base().unwrap(), "main");
    assert!(tree.path.join("b.txt").exists() && tree.path.join("new.txt").exists());
    assert_eq!(inside.standing().unwrap().behind, 0);
}

#[test]
fn a_merge_that_conflicts_changes_no_file() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let tree = work.repo.add_worktree(&sandbox.path("trees"), "one", None).unwrap();
    let inside = sandbox.git.repo(&tree.path);
    fs::write(tree.path.join("a.txt"), "mine\n").unwrap();
    inside.commit(&strings(&["a.txt"]), "mine").unwrap();
    work.write("a.txt", "theirs\n");
    work.commit("theirs");
    let error = inside.bring_base().unwrap_err();
    assert!(matches!(&error, Error::Conflicts { base, files } if base == "main" && files == &["a.txt"]), "{error}");
    assert_eq!(fs::read_to_string(tree.path.join("a.txt")).unwrap(), "mine\n");
}

#[test]
fn a_removed_worktree_comes_back_on_its_branch() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let under = sandbox.path("trees");
    let tree = work.repo.add_worktree(&under, "fix/one", None).unwrap();
    work.repo.remove_worktree(&tree.path, false).unwrap();
    assert!(work.repo.has_branch("fix/one").unwrap() && !work.repo.has_branch("fix/two").unwrap());
    assert_eq!(work.repo.worktree_on(&under, "fix/one").unwrap().path, tree.path);
    assert!(work.repo.worktree_on(&under, "fix/one").is_err(), "the branch has its folder");

    let loose = work.repo.detached_worktree(&sandbox.path("trees/loose"), &work.head()).unwrap();
    let inside = sandbox.git.repo(&loose.path);
    assert!(!inside.standing().unwrap().loose, "main has the commit");
    fs::write(loose.path.join("a.txt"), "x\n").unwrap();
    inside.commit(&strings(&["a.txt"]), "on no branch").unwrap();
    assert!(inside.standing().unwrap().loose);
}

#[test]
fn a_worktree_comes_back_at_its_place_from_the_name_of_its_folder() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let tree = work.repo.add_worktree(&sandbox.path("trees"), "fix/the-total", None).unwrap();
    let inside = sandbox.git.repo(&tree.path);
    fs::write(tree.path.join("a.txt"), "of the thread\n").unwrap();
    inside.commit(&strings(&["a.txt"]), "the work").unwrap();
    let back = |other: &str| {
        work.repo.worktree_again(&tree.path, other).unwrap();
        (inside.status().unwrap().branch, fs::read_to_string(tree.path.join("a.txt")).unwrap())
    };

    work.repo.remove_worktree(&tree.path, false).unwrap();
    assert_eq!(back("other"), (Some("fix/the-total".into()), "of the thread\n".into()));
    fs::remove_dir_all(&tree.path).unwrap();
    assert_eq!(back("other").0.as_deref(), Some("fix/the-total"), "someone deleted the folder by hand");

    work.repo.remove_worktree(&tree.path, false).unwrap();
    work.run(&["checkout", "-q", "fix/the-total"]);
    assert_eq!(back("again/1"), (Some("again/1".into()), "of the thread\n".into()), "the clone has the branch");

    work.repo.remove_worktree(&tree.path, false).unwrap();
    work.run(&["checkout", "-q", "main"]);
    work.run(&["branch", "-q", "-D", "fix/the-total"]);
    assert_eq!(back("again/2").0.as_deref(), Some("again/2"), "the branch is gone");
}

#[test]
fn a_branch_goes_to_a_later_commit_and_keeps_the_work_of_the_user() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let first = work.head();
    work.write("b.txt", "b\n");
    let second = work.commit("second");
    let tree = work.repo.add_worktree(&sandbox.path("trees"), "fix/one", Some(&first)).unwrap();
    let inside = sandbox.git.repo(&tree.path);
    fs::write(tree.path.join("a.txt"), "not committed\n").unwrap();
    inside.fast_forward(&second).unwrap();
    assert_eq!(inside.head().unwrap(), Some(second.clone()));
    assert_eq!(fs::read_to_string(tree.path.join("a.txt")).unwrap(), "not committed\n");
    inside.fast_forward(&first).unwrap();
    assert_eq!(inside.head().unwrap(), Some(second), "it never goes back");

    let other = work.repo.add_worktree(&sandbox.path("trees"), "fix/two", Some(&first)).unwrap();
    let other = sandbox.git.repo(&other.path);
    fs::write(other.root().join("a.txt"), "mine\n").unwrap();
    other.commit(&strings(&["a.txt"]), "a commit of its own").unwrap();
    let own = other.head().unwrap();
    assert!(other.fast_forward("fix/one").is_err());
    assert_eq!(other.head().unwrap(), own);
}
