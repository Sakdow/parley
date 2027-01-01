use crate::sandbox::{Sandbox, Work, strings};
use git::{Checkpoints, Error, SkipReason};
use protocol::FileStatus;
use std::{
    collections::HashSet,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
};

fn points(work: &Work) -> Checkpoints<'_> {
    work.repo.checkpoints("refs/checkpoints")
}

fn changes(work: &Work, id: &str) -> Vec<(String, FileStatus)> {
    points(work).preview(id).unwrap().files.into_iter().map(|file| (file.path, file.status)).collect()
}

fn change(path: &str, status: FileStatus) -> (String, FileStatus) {
    (path.into(), status)
}

#[test]
fn a_restore_puts_every_file_back_and_leaves_the_index_the_stash_and_the_branches() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write(".gitignore", "*.log\n");
    work.write("gone.txt", "gone\n");
    work.commit("more");
    work.write("a.txt", "stashed\n");
    work.run(&["stash", "--quiet"]);
    work.write("a.txt", "staged\n");
    work.run(&["add", "a.txt"]);
    work.write("a.txt", "staged, then changed\n");
    work.write("src/lib.rs", "changed\n");
    work.write("notes/my notes é.txt", "notes\n");
    work.write("run.sh", "#!/bin/sh\n");
    fs::set_permissions(work.root.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("a.txt", work.root.join("link")).unwrap();
    work.remove("gone.txt");
    work.write("debug.log", "before\n");
    let state = work.private_state();

    let report = points(&work).save("cp_1").unwrap();
    assert_eq!((report.files, report.skipped.len()), (6, 0));
    assert_eq!(work.private_state(), state);
    assert!(changes(&work, "cp_1").is_empty());

    work.write("a.txt", "by claude\n");
    work.remove("src/lib.rs");
    fs::remove_dir_all(work.root.join("notes")).unwrap();
    fs::set_permissions(work.root.join("run.sh"), fs::Permissions::from_mode(0o644)).unwrap();
    work.remove("link");
    work.write("gone.txt", "back\n");
    work.write("new/deep/file.rs", "new\n");
    work.write("debug.log", "after\n");
    work.write("trace.log", "new\n");

    let expected = [
        change("a.txt", FileStatus::Modified),
        change("gone.txt", FileStatus::Deleted),
        change("link", FileStatus::Added),
        change("new/deep/file.rs", FileStatus::Deleted),
        change("notes/my notes é.txt", FileStatus::Added),
        change("run.sh", FileStatus::Modified),
        change("src/lib.rs", FileStatus::Added),
    ];
    assert_eq!(changes(&work, "cp_1"), expected);
    assert_eq!(work.read("a.txt"), "by claude\n");
    assert_eq!(points(&work).restore("cp_1").unwrap().len(), expected.len());

    assert_eq!(work.read("a.txt"), "staged, then changed\n");
    assert_eq!(work.read("src/lib.rs"), "changed\n");
    assert_eq!(work.read("notes/my notes é.txt"), "notes\n");
    assert_eq!(fs::metadata(work.root.join("run.sh")).unwrap().permissions().mode() & 0o100, 0o100);
    assert_eq!(fs::read_link(work.root.join("link")).unwrap().to_str(), Some("a.txt"));
    assert!(!work.exists("gone.txt") && !work.exists("new"));
    assert_eq!((work.read("debug.log"), work.read("trace.log")), ("after\n".into(), "new\n".into()));
    assert_eq!(work.private_state(), state);
    assert!(changes(&work, "cp_1").is_empty());
    let left: Vec<_> = fs::read_dir(work.root.join(".git")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert!(!left.iter().any(|name| name.to_string_lossy().starts_with("restore-")), "{left:?}");
}

#[test]
fn saving_the_same_identifier_again_keeps_the_first_state() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write("a.txt", "first\n");
    points(&work).save("cp_1").unwrap();
    work.write("a.txt", "second\n");
    let again = points(&work).save("cp_1").unwrap();
    assert_eq!((again.files, again.commit), (1, work.run(&["rev-parse", "refs/checkpoints/cp_1"]).trim().into()));
    points(&work).restore("cp_1").unwrap();
    assert_eq!(work.read("a.txt"), "first\n");
}

#[test]
fn a_restore_after_a_commit_keeps_the_commit() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write("draft.txt", "draft\n");
    points(&work).save("cp_1").unwrap();
    assert!(!points(&work).preview("cp_1").unwrap().head_moved);
    work.write("a.txt", "committed\n");
    work.write("new.txt", "committed\n");
    let head = work.commit("by claude");
    let preview = points(&work).preview("cp_1").unwrap();
    assert!(preview.head_moved);
    points(&work).restore("cp_1").unwrap();
    assert_eq!((work.read("a.txt"), work.read("draft.txt")), ("one\ntwo\nthree\n".into(), "draft\n".into()));
    assert!(!work.exists("new.txt"));
    assert_eq!(work.head(), head);
}

#[test]
fn large_files_stay_out_and_nothing_touches_them() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let big = git::limits::CHECKPOINT_FILE_BYTES + 1;
    work.write("tracked.bin", "small");
    work.commit("small");
    work.write_large("tracked.bin", big);
    work.write_large("data.bin", big);
    work.write("ok.txt", "ok\n");
    let report = points(&work).save("cp_1").unwrap();
    let skipped: Vec<_> = report.skipped.iter().map(|file| (file.path.as_str(), file.reason)).collect();
    assert_eq!(skipped, [("data.bin", SkipReason::TooLarge), ("tracked.bin", SkipReason::TooLarge)]);
    assert_eq!((report.files, report.skipped[0].bytes), (1, big));

    work.write("tracked.bin", "other");
    work.write("ok.txt", "changed\n");
    let preview = points(&work).preview("cp_1").unwrap();
    assert_eq!((preview.files.len(), &preview.skipped), (1, &report.skipped));
    assert_eq!(points(&work).changes_since("cp_1", None).unwrap().len(), 1);
    points(&work).restore("cp_1").unwrap();
    assert_eq!((work.read("ok.txt"), work.read("tracked.bin")), ("ok\n".into(), "other".into()));
    assert_eq!(fs::metadata(work.root.join("data.bin")).unwrap().len(), big);
}

#[test]
fn an_incomplete_checkpoint_changes_no_file() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write("a.txt", "saved\n");
    work.write("b.txt", "saved too\n");
    points(&work).save("cp_1").unwrap();
    let blob = work.run(&["rev-parse", "refs/checkpoints/cp_1:a.txt"]);
    let (folder, file) = blob.trim().split_at(2);
    let object = work.root.join(".git/objects").join(folder).join(file);
    let content = fs::read(&object).unwrap();
    fs::remove_file(&object).unwrap();
    work.write("a.txt", "claude\n");
    work.write("b.txt", "claude\n");
    work.write("c.txt", "claude\n");

    for error in [points(&work).preview("cp_1").unwrap_err(), points(&work).restore("cp_1").unwrap_err()] {
        assert!(matches!(error, Error::IncompleteCheckpoint { .. }), "{error}");
    }
    let untouched = || (work.read("a.txt"), work.read("b.txt"), work.read("c.txt"));
    assert_eq!(untouched(), ("claude\n".into(), "claude\n".into(), "claude\n".into()));

    let mut damaged = content.clone();
    let middle = damaged.len() / 2;
    damaged[middle] ^= 0xff;
    fs::write(&object, damaged).unwrap();
    let error = points(&work).restore("cp_1").unwrap_err();
    assert!(matches!(error, Error::IncompleteCheckpoint { .. }), "{error}");
    assert_eq!(untouched(), ("claude\n".into(), "claude\n".into(), "claude\n".into()));

    fs::write(&object, content).unwrap();
    points(&work).restore("cp_1").unwrap();
    assert_eq!(work.read("a.txt"), "saved\n");
    for id in ["cp_2", "", "../heads/main", "a b"] {
        assert!(matches!(points(&work).restore(id), Err(Error::NoCheckpoint { .. })), "{id}");
    }
}

#[test]
fn files_that_the_checkpoint_ignored_stay_even_if_the_rules_change() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write(".gitignore", ".env\nbuild/\n");
    work.write("sub/.gitignore", "*.key\n");
    work.commit("rules");
    work.write(".env", "precious\n");
    work.write("sub/my.key", "precious\n");
    work.write("notes.txt", "before\n");
    points(&work).save("cp_1").unwrap();

    work.write(".gitignore", "build/\nnotes.txt\n");
    work.remove("sub/.gitignore");
    work.write("notes.txt", "after\n");
    work.write("new.txt", "new\n");
    let expected = [
        change(".gitignore", FileStatus::Modified),
        change("new.txt", FileStatus::Deleted),
        change("notes.txt", FileStatus::Modified),
        change("sub/.gitignore", FileStatus::Added),
    ];
    assert_eq!(changes(&work, "cp_1"), expected);
    points(&work).restore("cp_1").unwrap();
    assert_eq!((work.read(".env"), work.read("sub/my.key")), ("precious\n".into(), "precious\n".into()));
    assert_eq!(work.read("notes.txt"), "before\n");
    assert!(!work.exists("new.txt"));
}

#[test]
fn a_file_and_a_folder_can_trade_places() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write("item", "a file\n");
    work.write("box/inside", "a folder\n");
    work.commit("both");
    points(&work).save("cp_1").unwrap();
    work.remove("item");
    work.write("item/one/two", "x");
    fs::create_dir_all(work.root.join("item/empty")).unwrap();
    fs::remove_dir_all(work.root.join("box")).unwrap();
    symlink("/tmp", work.root.join("box")).unwrap();
    points(&work).restore("cp_1").unwrap();
    assert_eq!((work.read("item"), work.read("box/inside")), ("a file\n".into(), "a folder\n".into()));
    assert!(!fs::symlink_metadata(work.root.join("box")).unwrap().is_symlink());
}

#[test]
fn an_ignored_file_in_the_way_stops_the_restore_before_it_starts() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write(".gitignore", "*.log\nhidden\n");
    work.write("item", "a file\n");
    work.write("hidden-by-rule/x", "x\n");
    work.commit("item");
    points(&work).save("cp_1").unwrap();
    work.write("a.txt", "claude\n");
    work.remove("item");
    work.write("item/run.log", "precious\n");
    let error = points(&work).restore("cp_1").unwrap_err();
    assert!(matches!(&error, Error::Blocked { path } if path == "item"), "{error}");
    assert_eq!((work.read("a.txt"), work.read("item/run.log")), ("claude\n".into(), "precious\n".into()));
}

#[test]
fn a_restore_never_writes_through_a_link() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write("data/x", "x\n");
    work.commit("data");
    points(&work).save("cp_1").unwrap();
    fs::create_dir(sandbox.path("outside")).unwrap();
    fs::remove_dir_all(work.root.join("data")).unwrap();
    symlink(sandbox.path("outside"), work.root.join("data")).unwrap();
    fs::write(work.root.join(".git/info/exclude"), "/data\n").unwrap();
    assert!(matches!(points(&work).restore("cp_1"), Err(Error::Blocked { .. })));
    assert_eq!(fs::read_dir(sandbox.path("outside")).unwrap().count(), 0);
}

#[test]
fn nested_repositories_and_submodules_stay_as_they_are() {
    let sandbox = Sandbox::new();
    let (parent, module) = sandbox.with_submodule();
    points(&parent).save("cp_1").unwrap();
    module.write("a.txt", "in the module\n");
    let head = module.commit("module moves");
    let nested = sandbox.repo("parent/nested");
    parent.write("a.txt", "claude\n");
    assert_eq!(changes(&parent, "cp_1"), [change("a.txt", FileStatus::Modified)]);
    points(&parent).restore("cp_1").unwrap();
    assert_eq!((module.head(), module.read("a.txt")), (head, "in the module\n".into()));
    assert_eq!(nested.read("a.txt"), "one\ntwo\nthree\n");

    let state = module.private_state();
    points(&module).save("cp_1").unwrap();
    module.write("a.txt", "claude\n");
    points(&module).restore("cp_1").unwrap();
    assert_eq!(module.read("a.txt"), "in the module\n");
    assert_eq!(module.private_state(), state);
}

#[test]
fn a_checkpoint_works_without_a_commit_on_a_detached_head_and_during_a_merge() {
    let sandbox = Sandbox::new();
    let empty = sandbox.empty_repo("empty");
    empty.write("a.txt", "first\n");
    points(&empty).save("cp_1").unwrap();
    empty.write("a.txt", "second\n");
    empty.write("b.txt", "new\n");
    points(&empty).restore("cp_1").unwrap();
    assert!(empty.read("a.txt") == "first\n" && !empty.exists("b.txt") && !empty.root.join(".git/index").exists());
    assert!(points(&empty).size().unwrap() > 0);

    let work = sandbox.repo("work");
    work.run(&["switch", "--quiet", "--create", "other"]);
    work.write("a.txt", "other\n");
    work.commit("other");
    work.run(&["switch", "--quiet", "--detach", "main"]);
    work.write("a.txt", "mine\n");
    work.commit("mine");
    assert!(!work.try_run(&["merge", "other"]).0);
    let (conflict, state) = (work.read("a.txt"), work.private_state());
    points(&work).save("cp_1").unwrap();
    work.write("a.txt", "resolved\n");
    points(&work).restore("cp_1").unwrap();
    assert_eq!(work.read("a.txt"), conflict);
    assert_eq!(work.private_state(), state);
}

#[test]
fn the_changes_of_a_turn_are_the_diff_against_its_checkpoint() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write("mine.txt", "by the user\n");
    work.write("a.txt", "by the user\n");
    points(&work).save("cp_1").unwrap();
    assert!(points(&work).changes_since("cp_1", None).unwrap().is_empty());
    work.write("a.txt", "by the user\nby claude\n");
    work.write("new.txt", "by claude\n");
    work.write(".gitignore", "mine.txt\n");
    let diff = points(&work).changes_since("cp_1", None).unwrap();
    let found: Vec<_> = diff.iter().map(|file| (file.path.as_str(), file.added, file.removed)).collect();
    assert_eq!(found, [(".gitignore", 1, 0), ("a.txt", 1, 0), ("new.txt", 1, 0)]);
    let one = points(&work).changes_since("cp_1", Some(&strings(&["new.txt"]))).unwrap();
    assert_eq!(one.len(), 1);
}

#[test]
fn pruning_keeps_the_given_checkpoints_and_the_size_counts_the_rest() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let noise: String = (0..20_000u32).map(|n| format!("{}\n", n.wrapping_mul(2_654_435_761))).collect();
    assert_eq!(points(&work).size().unwrap(), 0);
    for id in ["cp_1", "cp_2", "cp_3"] {
        work.write("a.txt", format!("{id}\n{noise}"));
        points(&work).save(id).unwrap();
    }
    let full = points(&work).size().unwrap();
    assert!(full > 200_000, "{full}");
    let ids = |work: &Work| points(work).list().unwrap().into_iter().map(|(id, _)| id).collect::<HashSet<_>>();
    assert_eq!(ids(&work).len(), 3);

    let keep = HashSet::from(["cp_2".to_string(), "cp_unknown".to_string()]);
    let mut deleted = points(&work).prune(&keep).unwrap();
    deleted.sort();
    assert_eq!(deleted, ["cp_1", "cp_3"]);
    assert_eq!(ids(&work), HashSet::from(["cp_2".to_string()]));
    assert!(points(&work).size().unwrap() < full / 2);
    assert!(work.repo.checkpoints("refs/other").list().unwrap().is_empty());
    points(&work).restore("cp_2").unwrap();
    assert!(points(&work).prune(&keep).unwrap().is_empty());
}

#[test]
fn a_file_without_the_right_to_read_stays_out() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write("secret", "x");
    work.write("ok", "x");
    let closed = work.root.join("secret");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&closed).is_ok() {
        println!("skipped: this user can read every file");
        return;
    }
    let report = points(&work).save("cp_1").unwrap();
    assert_eq!((report.files, report.skipped[0].reason), (1, SkipReason::Unreadable));
}

#[test]
fn one_block_of_a_turn_goes_out_and_comes_back() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let lines: String = (1..=30).map(|n| format!("line {n}\n")).collect();
    work.write("a.txt", &lines);
    work.write("tail.txt", "one\ntwo");
    points(&work).save("cp_1").unwrap();
    let changed = lines.replace("line 2\n", "line 2\nfirst\n").replace("line 25\n", "second\n");
    work.write("a.txt", &changed);
    work.write("tail.txt", "one\nthree");
    work.write("new.txt", "by claude\n");
    let diff = points(&work).changes_since("cp_1", None).unwrap();
    let starts: Vec<(&str, Vec<u32>)> =
        diff.iter().map(|file| (file.path.as_str(), file.hunks.iter().map(|hunk| hunk.new_start).collect())).collect();
    assert_eq!(starts, [("a.txt", vec![1, 23]), ("new.txt", vec![1]), ("tail.txt", vec![1])]);

    let second = points(&work).hunk("cp_1", &strings(&["a.txt"]), 23).unwrap();
    work.repo.apply(&second, true).unwrap();
    assert_eq!(work.read("a.txt"), lines.replace("line 2\n", "line 2\nfirst\n"));
    work.repo.apply(&second, false).unwrap();
    assert_eq!(work.read("a.txt"), changed);

    let tail = points(&work).hunk("cp_1", &strings(&["tail.txt"]), 1).unwrap();
    work.repo.apply(&tail, true).unwrap();
    assert_eq!(work.read("tail.txt"), "one\ntwo", "the missing last newline stays missing");
    let new = points(&work).hunk("cp_1", &strings(&["new.txt"]), 1).unwrap();
    work.repo.apply(&new, true).unwrap();
    assert!(!work.exists("new.txt"), "a new file goes away with its only block");
}

#[test]
fn a_block_that_the_file_lost_changes_nothing() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write("a.txt", "one\ntwo\nthree\n");
    points(&work).save("cp_1").unwrap();
    work.write("a.txt", "one\n2\nthree\n");
    let block = points(&work).hunk("cp_1", &strings(&["a.txt"]), 1).unwrap();
    assert!(matches!(points(&work).hunk("cp_1", &strings(&["a.txt"]), 9), Err(Error::NoHunk { line: 9, .. })));
    work.write("a.txt", "one\nTWO\nthree\n");
    let error = work.repo.apply(&block, true).unwrap_err();
    assert!(matches!(&error, Error::HunkDoesNotFit { path, .. } if path == "a.txt"), "{error}");
    assert_eq!(work.read("a.txt"), "one\nTWO\nthree\n");
}

#[test]
fn a_pull_after_the_checkpoint_is_not_a_change_of_the_turn() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let old = ["-c", "user.name=Other", "commit", "--quiet", "--date=2020-01-01T00:00:00Z", "-m"];
    work.run(&["checkout", "--quiet", "-b", "theirs"]);
    work.write("theirs.txt", "from another person\n");
    work.write("a.txt", "one\ntwo\nthree\nfour\n");
    work.run(&["add", "-A"]);
    work.run_at("2020-01-01T00:00:00Z", &[&old[..], &["theirs"]].concat());
    work.run(&["checkout", "--quiet", "main"]);
    points(&work).save("cp_1").unwrap();
    let found = || -> Vec<(String, u32, u32)> {
        let diff = points(&work).changes_since("cp_1", None).unwrap();
        diff.into_iter().map(|file| (file.path, file.added, file.removed)).collect()
    };
    work.run(&["merge", "--quiet", "--ff-only", "theirs"]);
    assert!(found().is_empty(), "{:?}", found());
    work.write("a.txt", "one\ntwo\nthree\nfour\nfive\n");
    assert_eq!(found(), [("a.txt".into(), 1, 0)], "only what comes after the pull");
    work.write("own.txt", "by claude\n");
    work.run(&["add", "-A"]);
    work.run(&["commit", "--quiet", "-m", "own"]);
    let names: Vec<_> = found().into_iter().map(|(path, ..)| path).collect();
    assert_eq!(names, ["a.txt", "own.txt"], "a commit of the turn stays its work");
}

#[test]
fn a_commit_that_others_push_during_the_turn_is_not_a_change_of_the_turn() {
    let sandbox = Sandbox::new();
    let (work, theirs) = (sandbox.repo("work"), sandbox.repo("theirs"));
    let url = theirs.repo.root().display().to_string();
    work.run(&["remote", "add", "origin", &url]);
    work.run(&["fetch", "--quiet", "origin"]);
    work.run(&["reset", "--quiet", "--hard", "origin/main"]);
    points(&work).save("cp_1").unwrap();
    let names = || -> Vec<String> {
        let diff = points(&work).changes_since("cp_1", None).unwrap();
        diff.into_iter().map(|file| file.path).collect()
    };
    let push = |name: &str| {
        theirs.write(name, "from another person\n");
        theirs.run(&["add", "-A"]);
        theirs.run(&["commit", "--quiet", "-m", name]);
    };
    push("theirs.txt");
    work.run(&["pull", "--quiet", "--ff-only", "origin", "main"]);
    assert!(names().is_empty(), "{:?}", names());

    work.write("own.txt", "by claude\n");
    work.run(&["add", "-A"]);
    work.run(&["commit", "--quiet", "-m", "own"]);
    push("more.txt");
    work.run(&["pull", "--quiet", "--rebase", "origin", "main"]);
    assert_eq!(names(), ["own.txt"], "a commit that the pull puts after the others stays work of the turn");

    work.run(&["push", "--quiet", "origin", "HEAD:refs/heads/own"]);
    work.run(&["fetch", "--quiet", "origin"]);
    assert_eq!(names(), ["own.txt"], "a commit of the turn that is on the remote too");

    work.run(&["checkout", "--quiet", "-b", "helper"]);
    work.write("helper.txt", "by a helper\n");
    work.run(&["add", "-A"]);
    work.run(&["commit", "--quiet", "-m", "helper"]);
    work.run(&["checkout", "--quiet", "main"]);
    work.run(&["merge", "--quiet", "--ff-only", "helper"]);
    work.run(&["push", "--quiet", "origin", "HEAD:refs/heads/own"]);
    assert_eq!(names(), ["helper.txt", "own.txt"], "a merge of a local branch is work of the turn");
}
