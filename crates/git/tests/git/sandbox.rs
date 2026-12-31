use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

/// For the commands of the tests.
const PLAIN: &str = "
[user]
name = Test Person
email = test@forge.test
[init]
defaultBranch = main
[protocol \"file\"]
allow = always
[gc]
autoDetach = false
";

/// For the crate. Each line changes an output or an effect that the crate depends on.
const HOSTILE: &str = "
[color]
ui = always
[core]
quotepath = true
pager = false
safecrlf = true
splitIndex = true
[diff]
external = false
noprefix = true
mnemonicPrefix = true
renames = false
context = 0
interHunkContext = 50
submodule = log
relative = true
suppressBlankEmpty = true
algorithm = patience
orderFile = ORDER_FILE
ignoreSubmodules = all
wsErrorHighlight = all
[status]
short = true
branch = true
showStash = true
showUntrackedFiles = no
relativePaths = true
renames = false
[i18n]
commitEncoding = ISO-8859-1
logOutputEncoding = ISO-8859-1
[log]
showSignature = true
[blame]
ignoreRevsFile = no-such-file
[merge]
conflictStyle = diff3
[submodule]
recurse = true
[push]
default = nothing
followTags = true
recurseSubmodules = on-demand
[commit]
cleanup = strip
verbose = true
[fetch]
prune = true
recurseSubmodules = true
";

pub struct Sandbox {
    folder: TempDir,
    pub git: git::Git,
}

impl Sandbox {
    pub fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("plain"), PLAIN).unwrap();
        let order = folder.path().join("order");
        fs::write(&order, "new*\nsrc/*\n*.txt\n").unwrap();
        let order = order.to_str().unwrap();
        fs::write(folder.path().join("hostile"), format!("{PLAIN}{HOSTILE}").replace("ORDER_FILE", order)).unwrap();
        let git = git::Git::with_env(env(folder.path(), "hostile"));
        Self { folder, git }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().canonicalize().unwrap().join(name)
    }

    /// A repository with one commit: `a.txt` and `src/lib.rs`.
    pub fn repo(&self, name: &str) -> Work {
        let work = self.empty_repo(name);
        work.write("a.txt", "one\ntwo\nthree\n");
        work.write("src/lib.rs", "fn main() {\n    run();\n}\n");
        work.commit("first");
        work
    }

    pub fn empty_repo(&self, name: &str) -> Work {
        fs::create_dir_all(self.path(name)).unwrap();
        let work = self.work(name);
        work.run(&["init", "--quiet"]);
        work
    }

    /// A handle on a folder that is already a repository.
    pub fn work(&self, name: &str) -> Work {
        let root = self.path(name);
        Work { repo: self.git.repo(&root), root, home: self.folder.path().into() }
    }

    /// A bare repository with the branches of `work`, as its `origin`.
    pub fn remote(&self, work: &Work, name: &str) -> PathBuf {
        let path = self.path(name);
        work.run(&["clone", "--quiet", "--bare", ".", path.to_str().unwrap()]);
        work.run(&["remote", "add", "origin", path.to_str().unwrap()]);
        work.run(&["fetch", "--quiet", "origin"]);
        path
    }

    /// `parent` with `module` as a submodule at `libs/module`.
    pub fn with_submodule(&self) -> (Work, Work) {
        let module = self.repo("module");
        self.remote(&module, "team/module.git");
        let parent = self.repo("parent");
        let url = self.path("team/module.git");
        parent.run(&["submodule", "--quiet", "add", url.to_str().unwrap(), "libs/module"]);
        parent.commit("add the module");
        (parent, self.work("parent/libs/module"))
    }
}

fn env(home: &Path, config: &str) -> Vec<(&'static str, PathBuf)> {
    vec![
        ("HOME", home.into()),
        ("XDG_CONFIG_HOME", home.join("xdg")),
        ("GIT_CONFIG_GLOBAL", home.join(config)),
        ("GIT_CONFIG_NOSYSTEM", "1".into()),
    ]
}

/// A working tree, with the crate in `repo` and the plain program in `run`.
pub struct Work {
    pub repo: git::Repo,
    pub root: PathBuf,
    home: PathBuf,
}

impl Work {
    pub fn run(&self, args: &[&str]) -> String {
        let (ok, text) = self.try_run(args);
        assert!(ok, "git {args:?}: {text}");
        text
    }

    /// A commit made at `date`, as one that a pull brings.
    pub fn run_at(&self, date: &str, args: &[&str]) {
        let status = self.git(args).env("GIT_COMMITTER_DATE", date).status().unwrap();
        assert!(status.success(), "git {args:?}");
    }

    pub fn try_run(&self, args: &[&str]) -> (bool, String) {
        let output = self.git(args).output().unwrap();
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        (
            output.status.success(),
            if output.status.success() { text } else { String::from_utf8_lossy(&output.stderr).into() },
        )
    }

    fn git(&self, args: &[&str]) -> Command {
        let mut command = Command::new("git");
        command
            .current_dir(&self.root)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("LC_ALL", "C")
            .envs(env(&self.home, "plain"))
            .args(args);
        command
    }

    pub fn write(&self, path: &str, content: impl AsRef<[u8]>) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// A file of zeros that takes no place on the disk.
    pub fn write_large(&self, path: &str, bytes: u64) {
        fs::File::create(self.root.join(path)).unwrap().set_len(bytes).unwrap();
    }

    pub fn read(&self, path: &str) -> String {
        fs::read_to_string(self.root.join(path)).unwrap()
    }

    pub fn exists(&self, path: &str) -> bool {
        self.root.join(path).symlink_metadata().is_ok()
    }

    pub fn remove(&self, path: &str) {
        fs::remove_file(self.root.join(path)).unwrap();
    }

    pub fn commit(&self, message: &str) -> String {
        self.run(&["add", "--all"]);
        self.run(&["commit", "--quiet", "--allow-empty", "-m", message]);
        self.head()
    }

    pub fn head(&self) -> String {
        self.run(&["rev-parse", "HEAD"]).trim().into()
    }

    pub fn hook(&self, name: &str, script: &str) {
        let path = self.root.join(self.run(&["rev-parse", "--git-path", "hooks"]).trim()).join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// All that belongs to the user and that a checkpoint must not change.
    pub fn private_state(&self) -> PrivateState {
        let index = self.root.join(self.run(&["rev-parse", "--git-path", "index"]).trim());
        PrivateState {
            index: fs::read(index).ok(),
            staged: self.run(&["diff", "--cached", "--raw", "--no-abbrev"]),
            stash: self.run(&["stash", "list"]),
            refs: self.run(&["for-each-ref", "--exclude=refs/checkpoints", "--format=%(refname) %(objectname)"]),
            head: fs::read_to_string(self.root.join(self.run(&["rev-parse", "--git-path", "HEAD"]).trim())).unwrap(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct PrivateState {
    index: Option<Vec<u8>>,
    staged: String,
    stash: String,
    refs: String,
    head: String,
}

pub fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}
