use crate::sandbox::{Sandbox, strings};
use git::{Error, Git};

#[test]
fn a_commit_takes_only_the_given_files() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write("gone.txt", "gone\n");
    work.write("staged.txt", "1\n");
    work.commit("more");
    work.write("staged.txt", "2\n");
    work.run(&["add", "staged.txt"]);
    work.write("a.txt", "half\n");
    work.run(&["add", "a.txt"]);
    work.write("a.txt", "whole\n");
    work.write("src/lib.rs", "not given\n");
    work.write("new file.txt", "new\n");
    work.remove("gone.txt");

    let files = strings(&["a.txt", "new file.txt", "gone.txt"]);
    let commit = work.repo.commit(&files, "fix: a thing\n\n#12 stays in the body\n").unwrap();
    assert_eq!(commit, work.head());
    assert_eq!(
        work.run(&["show", "--format=%an <%ae>%n%B", "--name-status", "HEAD"]),
        "Test Person <test@forge.test>\nfix: a thing\n\n#12 stays in the body\n\n\nM\ta.txt\nD\tgone.txt\nA\tnew file.txt\n"
    );
    assert_eq!(work.run(&["show", "HEAD:a.txt"]), "whole\n");
    assert_eq!(work.run(&["status", "--porcelain"]), " M src/lib.rs\nM  staged.txt\n");
}

#[test]
fn the_first_commit_and_a_commit_on_a_detached_head() {
    let sandbox = Sandbox::new();
    let work = sandbox.empty_repo("work");
    work.write("a.txt", "a\n");
    work.write("b.txt", "b\n");
    work.run(&["add", "b.txt"]);
    work.repo.commit(&strings(&["a.txt"]), "first").unwrap();
    assert_eq!(work.run(&["ls-tree", "--name-only", "HEAD"]), "a.txt\n");
    assert_eq!(work.run(&["status", "--porcelain"]), "A  b.txt\n");

    work.run(&["switch", "--quiet", "--detach"]);
    work.repo.commit(&strings(&["b.txt"]), "second").unwrap();
    assert_eq!(work.run(&["status", "--porcelain"]), "");
    work.repo.create_branch("feature/x").unwrap();
    assert_eq!(work.repo.status().unwrap().branch.as_deref(), Some("feature/x"));
}

#[test]
fn a_hook_that_fails_gives_its_name_and_its_output_and_changes_nothing() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.hook("pre-commit", "echo 'lint: é in a.txt'\necho 'more details' >&2\nexit 1");
    work.write("a.txt", "bad\n");
    work.write("new.txt", "new\n");
    let (state, head) = (work.private_state(), work.head());
    let error = work.repo.commit(&strings(&["a.txt", "new.txt"]), "fix").unwrap_err();
    let Error::Hook { hook, output } = &error else { panic!("{error}") };
    assert_eq!(hook, "pre-commit");
    assert!(output.contains("lint: é in a.txt") && output.contains("more details"), "{output}");
    assert_eq!((work.head(), work.private_state()), (head, state));

    work.hook("pre-commit", "exit 0");
    work.hook("commit-msg", "grep -q '^fix: ' \"$1\" || { echo 'wrong message'; exit 1; }");
    let error = work.repo.commit(&strings(&["a.txt"]), "bad").unwrap_err();
    assert!(
        matches!(&error, Error::Hook { hook, output } if hook == "commit-msg" && output == "wrong message"),
        "{error}"
    );
    work.repo.commit(&strings(&["a.txt"]), "fix: it").unwrap();
}

#[test]
fn a_hook_sees_a_normal_environment_and_can_change_the_commit() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.hook(
        "pre-commit",
        "git diff --cached --name-only -- '*.txt' > seen\necho formatted > a.txt\necho generated > out.txt\ngit add a.txt out.txt",
    );
    work.write("a.txt", "raw\n");
    work.write("other.txt", "other\n");
    work.run(&["add", "other.txt"]);
    work.repo.commit(&strings(&["a.txt"]), "fix").unwrap();
    assert_eq!(work.read("seen"), "a.txt\n");
    assert_eq!(work.run(&["show", "HEAD:a.txt", "HEAD:out.txt"]), "formatted\ngenerated\n");
    assert_eq!(work.run(&["status", "--porcelain"]), "A  other.txt\n?? seen\n");
}

#[test]
fn a_program_that_a_hook_leaves_behind_does_not_block_the_commit() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.hook("pre-commit", "sleep 20 &\necho $! > pid");
    work.write("a.txt", "x\n");
    let start = std::time::Instant::now();
    work.repo.commit(&strings(&["a.txt"]), "fix").unwrap();
    assert!(start.elapsed().as_secs() < 15);
    std::process::Command::new("kill").arg(work.read("pid").trim()).status().unwrap();
}

#[test]
fn a_commit_without_a_message_a_change_or_an_author_is_refused() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    assert!(matches!(work.repo.commit(&strings(&["a.txt"]), " \n"), Err(Error::NoMessage)));
    assert!(matches!(work.repo.commit(&strings(&["a.txt"]), "fix"), Err(Error::NothingToCommit)));
    assert!(matches!(work.repo.commit(&strings(&["../x"]), "fix"), Err(Error::InvalidPath { .. })));
    work.write("a.txt", "x\n");
    work.run(&["config", "user.name", ""]);
    let error = work.repo.commit(&strings(&["a.txt"]), "fix").unwrap_err();
    assert!(matches!(error, Error::NoIdentity), "{error}");
}

#[test]
fn the_identity_of_the_user_serves_the_repositories_without_their_own() {
    let home = tempfile::tempdir().unwrap();
    let env = [
        ("HOME", home.path().to_path_buf()),
        ("XDG_CONFIG_HOME", home.path().join("xdg")),
        ("GIT_CONFIG_GLOBAL", home.path().join("config")),
        ("GIT_CONFIG_NOSYSTEM", "1".into()),
    ];
    let git = Git::with_env(env);
    assert!(git.version().is_some_and(|version| version.starts_with('2')));
    assert_eq!(git.identity().unwrap(), None);
    git.set_identity("Ada Lovelace", "ada@forge.test").unwrap();
    assert_eq!(git.identity().unwrap().as_deref(), Some("Ada Lovelace <ada@forge.test>"));

    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.run(&["config", "user.name", "Own Name"]);
    assert_eq!(work.repo.identity().unwrap().as_deref(), Some("Own Name <test@forge.test>"));
}

#[test]
fn a_push_sets_the_upstream_and_never_forces() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let remote = sandbox.remote(&work, "team/work.git");
    work.repo.create_branch("feature/x").unwrap();
    work.commit("second");
    work.repo.push("feature/x").unwrap();
    assert_eq!(work.run(&["rev-parse", "--abbrev-ref", "@{upstream}"]), "origin/feature/x\n");
    assert_eq!(work.run(&["ls-remote", remote.to_str().unwrap(), "feature/x"]).split('\t').next(), Some(&*work.head()));
    assert!(work.repo.push("feature/x").is_ok());

    work.run(&["commit", "--quiet", "--amend", "--allow-empty", "-m", "other"]);
    let error = work.repo.push("feature/x").unwrap_err();
    assert!(matches!(&error, Error::Rejected { output } if output.contains("feature/x")), "{error}");
    assert!(matches!(work.repo.push("nope"), Err(Error::Failed { command: "push", .. })));
    work.hook("pre-push", "echo 'tests fail' >&2; exit 1");
    let error = work.repo.push("main").unwrap_err();
    assert!(
        matches!(&error, Error::Hook { hook, output } if hook == "pre-push" && output.contains("tests fail")),
        "{error}"
    );
}

#[test]
fn a_push_to_a_missing_remote_keeps_the_output() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.run(&["remote", "add", "origin", sandbox.path("nowhere.git").to_str().unwrap()]);
    let error = work.repo.push("main").unwrap_err();
    assert!(
        matches!(&error, Error::Failed { output, .. } if output.contains("does not appear to be a git repository")),
        "{error}"
    );
}

#[test]
fn the_parent_moves_to_the_new_commit_of_its_submodule() {
    let sandbox = Sandbox::new();
    let (parent, module) = sandbox.with_submodule();
    sandbox.remote(&parent, "team/parent.git");
    module.write("a.txt", "new\n");
    let pushed = module.repo.commit(&strings(&["a.txt"]), "fix: module").unwrap();
    module.write("a.txt", "later\n");
    module.commit("later");
    parent.write("a.txt", "staged\n");
    parent.run(&["add", "a.txt"]);

    parent.run(&["config", "submodule.libs/module.ignore", "all"]);
    let commit =
        parent.repo.bump_submodule("libs/module", &module.repo, &pushed[..10], "chore: move the module").unwrap();
    parent.run(&["config", "--unset", "submodule.libs/module.ignore"]);
    assert_eq!(parent.head(), commit);
    assert_eq!(parent.run(&["show", "--format=%s", "--name-only", "HEAD"]), "chore: move the module\n\nlibs/module\n");
    assert_eq!(parent.run(&["rev-parse", "HEAD:libs/module"]).trim(), pushed);
    assert_eq!(parent.run(&["diff", "--cached", "--name-only"]), "a.txt\n");

    let again = parent.repo.bump_submodule("libs/module", &module.repo, &pushed, "again");
    assert!(matches!(again, Err(Error::NothingToCommit)));
    assert!(matches!(parent.repo.bump_submodule("src", &module.repo, &pushed, "x"), Err(Error::NotSubmodule { .. })));
    let unknown = parent.repo.bump_submodule("libs/module", &module.repo, &"1".repeat(40), "x");
    assert!(matches!(unknown, Err(Error::InvalidRev { .. })));

    let error = parent.repo.push("main").unwrap_err();
    assert!(matches!(&error, Error::Failed { output, .. } if output.contains("libs/module")), "{error}");
    module.run(&["push", "--quiet", "origin", "HEAD:main"]);
    parent.repo.push("main").unwrap();
}
