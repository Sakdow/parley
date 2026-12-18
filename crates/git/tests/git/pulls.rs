use crate::sandbox::Sandbox;
use git::{Error, Merge};

#[test]
fn a_pull_request_arrives_without_touching_the_work_of_the_user() {
    let sandbox = Sandbox::new();
    let author = sandbox.repo("author");
    let remote = sandbox.remote(&author, "team/work.git");
    author.run(&["clone", "--quiet", remote.to_str().unwrap(), sandbox.path("work").to_str().unwrap()]);
    let work = sandbox.work("work");
    work.write("a.txt", "my work\n");
    work.run(&["add", "a.txt"]);

    author.write("base.txt", "base\n");
    let base = author.commit("base moves");
    author.run(&["push", "--quiet", "origin", "main"]);
    author.run(&["switch", "--quiet", "--create", "feature", "HEAD~1"]);
    author.write("pull.txt", "pull\n");
    let first = author.commit("pull");
    author.run(&["push", "--quiet", "origin", "HEAD:refs/pull/7/head"]);
    let state = |refs: &str| (work.run(&["for-each-ref", refs]), work.run(&["status", "--porcelain=v2"]));
    let before = (state("refs/heads"), state("refs/remotes"));

    assert!(!work.repo.has_commit(&first).unwrap());
    let pull = work.repo.fetch_pull(7, &first, "main").unwrap();
    assert_eq!((&pull.head, &pull.base), (&first, &base));
    assert!(work.repo.has_commit(&first).unwrap());
    assert_eq!((state("refs/heads"), state("refs/remotes")), before);
    assert!(!work.root.join(".git/FETCH_HEAD").exists());
    let diff = work.repo.range_diff(&pull.base, &pull.head).unwrap();
    assert_eq!((diff.len(), diff[0].path.as_str()), (1, "pull.txt"));

    author.run(&["commit", "--quiet", "--amend", "-m", "forced"]);
    let second = author.head();
    author.run(&["push", "--quiet", "--force", "origin", "HEAD:refs/pull/7/head"]);
    let pull = work.repo.fetch_pull(7, &first, "main").unwrap();
    assert_eq!(pull.head, second);

    work.repo.forget_pull(7).unwrap();
    work.repo.forget_pull(7).unwrap();
    assert_eq!(work.run(&["for-each-ref", "refs/forge-pulls"]), "");
}

#[test]
fn a_pull_request_that_is_not_there_is_an_error() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    sandbox.remote(&work, "team/work.git");
    let head = work.head();
    assert!(matches!(work.repo.fetch_pull(9, &head, "main"), Err(Error::Failed { .. })));
    work.run(&["push", "--quiet", "origin", "HEAD:refs/pull/9/head"]);
    let gone = "1".repeat(40);
    assert!(matches!(work.repo.fetch_pull(9, &gone, "main"), Err(Error::NoCommit { sha }) if sha == gone));
    assert!(matches!(work.repo.fetch_pull(9, &head, "gone"), Err(Error::Failed { .. })));
    assert!(matches!(work.repo.fetch_pull(9, &head, "--x"), Err(Error::InvalidRev { .. })));
}

#[test]
fn the_conflict_check_changes_nothing() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.run(&["switch", "--quiet", "--create", "clean"]);
    work.write("new.txt", "x\n");
    work.commit("clean");
    work.run(&["switch", "--quiet", "--create", "dirty", "main"]);
    work.write("a.txt", "theirs\n");
    work.write("src/lib.rs", "theirs\n");
    work.commit("dirty");
    work.run(&["switch", "--quiet", "main"]);
    work.write("a.txt", "mine\n");
    work.remove("src/lib.rs");
    work.commit("main");
    let state = work.private_state();
    assert!(work.repo.conflicts("main", "clean").unwrap().is_empty());
    assert_eq!(work.repo.conflicts("main", "dirty").unwrap(), ["a.txt", "src/lib.rs"]);
    assert!(work.repo.conflicts("main", "nope").is_err());
    assert_eq!(work.private_state(), state);
}

#[test]
fn two_versions_of_a_text_merge_or_show_both_sides() {
    let sandbox = Sandbox::new();
    let merge = |base: &str, yours: &str, theirs: &str| sandbox.git.merge3(base, yours, theirs).unwrap();
    let base = "1\n2\n3\n4\n5\n6\n7\n";
    assert_eq!(merge(base, base, "x\n"), Merge::Clean("x\n".into()));
    assert_eq!(merge(base, "x\n", base), Merge::Clean("x\n".into()));
    assert_eq!(merge(base, "x\n", "x\n"), Merge::Clean("x\n".into()));
    let (yours, theirs) = (base.replace('1', "one"), base.replace('7', "é"));
    assert_eq!(merge(base, &yours, &theirs), Merge::Clean("one\n2\n3\n4\n5\n6\né\n".into()));

    let both = merge(base, &base.replace('4', "mine"), &base.replace('4', "claude"));
    let text = "1\n2\n3\n<<<<<<< yours\nmine\n=======\nclaude\n>>>>>>> theirs\n5\n6\n7\n";
    assert_eq!(both, Merge::Conflict { text: text.into(), count: 1 });
    assert_eq!(
        merge("", "a", "a\n"),
        Merge::Conflict { text: "<<<<<<< yours\na\n=======\na\n>>>>>>> theirs\n".into(), count: 1 }
    );
}
