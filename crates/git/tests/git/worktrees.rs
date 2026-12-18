use crate::sandbox::{Sandbox, strings};
use git::Error;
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
