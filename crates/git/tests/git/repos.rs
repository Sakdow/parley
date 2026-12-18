use crate::sandbox::Sandbox;
use protocol::RepoStatus;
use std::fs;

#[test]
fn discovery_finds_clones_and_submodules_the_most_recent_first() {
    let sandbox = Sandbox::new();
    let (parent, module) = sandbox.with_submodule();
    let old = sandbox.empty_repo("group/old");
    old.write("a", "a");
    old.run(&["add", "a"]);
    old.run(&["-c", "user.name=x", "commit", "--quiet", "-m", "old"]);
    sandbox.empty_repo("new");
    sandbox.repo("node_modules/hidden");
    parent.run(&["worktree", "add", "--quiet", "../linked"]);

    let root = sandbox.path("");
    let found = sandbox.git.discover(&[root.clone(), root.join("group"), root.join("missing")]);
    let mut paths: Vec<_> = found.iter().map(|r| r.path.strip_prefix(&root).unwrap().display().to_string()).collect();
    assert!(found.iter().all(|repo| repo.last_commit.is_some() == (repo.name != "new")), "{found:?}");
    assert_eq!(paths.last().map(String::as_str), Some("new"));
    paths.sort();
    assert_eq!(paths, ["group/old", "module", "new", "parent", "parent/libs/module"]);
    assert!(module.exists("a.txt"));
}

#[test]
fn the_clones_of_a_pull_request_are_found_by_their_remote() {
    let sandbox = Sandbox::new();
    for (name, url) in [
        ("work/front", "ssh://forge.test:7991/Team/front.git"),
        ("copy/front", "git@forge.test:team/front"),
        ("work/back", "git@forge.test:team/back.git"),
    ] {
        sandbox.empty_repo(name).run(&["remote", "add", "origin", url]);
    }
    sandbox.empty_repo("bare");

    let root = sandbox.path("");
    let found = sandbox.git.clones_of(std::slice::from_ref(&root), "team/front");
    let found: Vec<_> = found.iter().map(|path| path.strip_prefix(&root).unwrap().display().to_string()).collect();
    assert_eq!(found, ["copy/front", "work/front"]);
    assert!(sandbox.git.clones_of(&[root], "team/other").is_empty());
}

#[test]
fn opening_a_folder_gives_the_top_the_slug_and_the_parent() {
    let sandbox = Sandbox::new();
    let (parent, module) = sandbox.with_submodule();
    let info = sandbox.git.open(&parent.root.join("src")).unwrap();
    assert_eq!((info.name.as_str(), &info.path), ("parent", &parent.root));
    assert_eq!((info.slug, info.parent), (None, None));

    module.run(&["remote", "set-url", "origin", "ssh://git@forge.test:2222/team/module.git"]);
    let info = sandbox.git.open(&module.root).unwrap();
    assert_eq!(info.slug.as_deref(), Some("team/module"));
    assert_eq!(info.parent.as_ref(), Some(&parent.root));
    let repo = info.into_repo("r1".into(), Some("r0".into()));
    assert_eq!((repo.name.as_str(), repo.parent), ("module", Some("r0".into())));

    fs::create_dir(sandbox.path("plain-folder")).unwrap();
    for folder in ["plain-folder", "missing"] {
        let error = sandbox.git.open(&sandbox.path(folder)).unwrap_err();
        assert!(matches!(error, git::Error::NotRepo { .. }), "{error}");
    }
}

#[test]
fn the_status_counts_every_changed_file() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write(".gitignore", "*.log\n");
    work.commit("ignore");
    assert_eq!(
        work.repo.status().unwrap(),
        RepoStatus { branch: Some("main".into()), default_branch: Some("main".into()), ..RepoStatus::default() }
    );
    work.write("a.txt", "staged\n");
    work.run(&["add", "a.txt"]);
    work.write("a.txt", "staged and changed\n");
    work.remove("src/lib.rs");
    work.write("new/one", "1");
    work.write("new/two", "2");
    work.write("skip.log", "x");
    sandbox.repo("work/another repository");
    assert_eq!(work.repo.status().unwrap().dirty, 4);
    assert_eq!(work.repo.working_diff(None, None).unwrap().len(), 4);
}

#[test]
fn the_status_compares_with_the_upstream_then_with_the_default_branch() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    sandbox.remote(&work, "team/work.git");
    work.run(&["branch", "--quiet", "--set-upstream-to=origin/main"]);
    work.commit("second");
    let status = work.repo.status().unwrap();
    assert_eq!((status.ahead, status.behind), (1, 0));

    work.run(&["push", "--quiet", "origin", "main"]);
    work.run(&["switch", "--quiet", "--create", "feature/x", "--no-track", "HEAD~1"]);
    work.commit("third");
    work.commit("fourth");
    let status = work.repo.status().unwrap();
    assert_eq!((status.branch.as_deref(), status.ahead, status.behind), (Some("feature/x"), 2, 1));
    assert_eq!(status.default_branch.as_deref(), Some("main"));
}

#[test]
fn the_default_branch_comes_from_the_remote() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.run(&["branch", "--move", "develop"]);
    sandbox.remote(&work, "team/work.git");
    work.run(&["remote", "set-head", "origin", "--delete"]);
    assert_eq!(work.repo.default_branch().unwrap(), None);
    work.run(&["remote", "set-head", "origin", "develop"]);
    assert_eq!(work.repo.default_branch().unwrap().as_deref(), Some("develop"));
}

#[test]
fn a_detached_head_has_no_branch() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.run(&["switch", "--quiet", "--detach"]);
    let status = work.repo.status().unwrap();
    assert_eq!((status.branch, status.default_branch.as_deref()), (None, Some("main")));
}

#[test]
fn a_repository_without_a_commit_works() {
    let sandbox = Sandbox::new();
    let work = sandbox.empty_repo("work");
    work.write("a.txt", "one\ntwo\n");
    let status = work.repo.status().unwrap();
    assert_eq!((status.branch.as_deref(), status.default_branch.as_deref()), (Some("main"), Some("main")));
    assert_eq!(status.dirty, 1);
    assert_eq!(work.repo.head().unwrap(), None);
    assert!(!work.repo.has_commit("HEAD").unwrap());

    let diff = work.repo.working_diff(None, None).unwrap();
    assert_eq!((diff[0].path.as_str(), diff[0].added), ("a.txt", 2));
    assert_eq!(work.repo.changed_lines("a.txt").unwrap(), [(1, 2)]);
    assert_eq!(work.repo.list_files(None).unwrap(), ["a.txt"]);
    assert!(work.repo.tree("").unwrap()[0].changed);
    assert!(work.repo.blame("a.txt").unwrap().iter().all(|line| line.sha.is_empty()));
}

#[test]
fn a_repository_with_sha256_works() {
    let sandbox = Sandbox::new();
    std::fs::create_dir(sandbox.path("work")).unwrap();
    let work = sandbox.work("work");
    if !work.try_run(&["init", "--quiet", "--object-format=sha256"]).0 {
        println!("skipped: this version of Git has no SHA-256");
        return;
    }
    work.write("a.txt", "a\n");
    assert_eq!(work.repo.working_diff(None, None).unwrap().len(), 1);
    let commit = work.repo.commit(&["a.txt".into()], "first").unwrap();
    assert_eq!(commit.len(), 64);
    work.write("b.txt", "b\n");
    assert_eq!(work.repo.working_diff(None, None).unwrap()[0].path, "b.txt");
    let points = work.repo.checkpoints("refs/checkpoints");
    points.save("cp_1").unwrap();
    work.remove("b.txt");
    assert_eq!(points.restore("cp_1").unwrap().len(), 1);
    assert_eq!(work.repo.blame("a.txt").unwrap()[0].sha, commit);
}

#[test]
fn a_submodule_does_not_make_its_parent_dirty_until_its_commit_moves() {
    let sandbox = Sandbox::new();
    let (parent, module) = sandbox.with_submodule();
    module.write("a.txt", "changed\n");
    assert_eq!(parent.repo.status().unwrap().dirty, 0);
    assert_eq!(module.repo.status().unwrap().dirty, 1);
    module.commit("move");
    assert_eq!(parent.repo.status().unwrap().dirty, 1);
    let diff = parent.repo.working_diff(None, None).unwrap();
    assert_eq!((diff.len(), diff[0].path.as_str(), diff[0].added), (1, "libs/module", 1));
    assert!(diff[0].hunks[0].lines[1].text.starts_with("Subproject commit "), "{diff:?}");
}
