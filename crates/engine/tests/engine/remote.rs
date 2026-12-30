//! The forge of a test: the API of the false Gitea and a bare repository that the local clone reads with `ssh`.

use crate::app::{App, Window};
use fake_gitea::{FakeGitea, PullSpec, token};
use protocol::*;
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};
use tokio::runtime::Runtime;

pub const ME: &str = "wren";
pub const OTHER: &str = "heron";
pub const SLUG: &str = "team/app";

/// The last argument of `ssh` is the command of the other side.
const SSH: &str = "#!/bin/sh\nfor last; do :; done\ncd \"$(dirname \"$0\")/../forge\" && exec sh -c \"$last\"\n";

pub struct Remote {
    runtime: Runtime,
    pub gitea: FakeGitea,
    bare: PathBuf,
    /// Where the other people work.
    desk: PathBuf,
    /// The clone of the user.
    pub clone: PathBuf,
}

impl Remote {
    pub fn new(app: &App, files: &[(&str, &str)]) -> Self {
        let ssh = app.path("bin/ssh");
        fs::write(&ssh, SSH).unwrap();
        fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
        let desk = app.repo("desk", files);
        let bare = app.path("forge").join(format!("{SLUG}.git"));
        fs::create_dir_all(&bare).unwrap();
        app.git(&bare, &["init", "-q", "--bare"]);
        app.git(&desk, &["remote", "add", "origin", &format!("git@forge.test:{SLUG}.git")]);
        app.git(&desk, &["push", "-q", "origin", "main"]);
        app.git(&app.path("repos"), &["clone", "-q", &format!("git@forge.test:{SLUG}.git"), "app"]);
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let gitea = runtime.block_on(FakeGitea::builder().user(ME).user(OTHER).repo(SLUG).start()).unwrap();
        Self { runtime, gitea, bare, desk, clone: app.path("repos/app") }
    }

    /// The commit at the end of a branch on the forge.
    pub fn tip(&self, app: &App, branch: &str) -> String {
        app.git(&self.bare, &["rev-parse", branch])
    }

    /// Another person writes a commit on this branch of the pull request. It gives the commit and its difference.
    fn commit(&self, app: &App, number: u32, branch: &str, files: &[(&str, &str)]) -> (String, String) {
        let known = !app.git(&self.desk, &["branch", "--list", branch]).is_empty();
        let checkout: &[&str] =
            if known { &["checkout", "-q", branch] } else { &["checkout", "-q", "-b", branch, "main"] };
        app.git(&self.desk, checkout);
        for (path, text) in files {
            fs::write(self.desk.join(path), text).unwrap();
        }
        app.git(&self.desk, &["add", "-A"]);
        app.git(&self.desk, &["commit", "-q", "-m", "feat: next"]);
        app.git(&self.desk, &["push", "-q", "origin", branch, &format!("+HEAD:refs/pull/{number}/head")]);
        let diff = app.git(&self.desk, &["diff", "main", branch]);
        (app.git(&self.desk, &["rev-parse", "HEAD"]), format!("{diff}\n"))
    }

    /// A pull request of another person that asks the user for a review.
    pub fn pull(&self, app: &App, number: u32, title: &str, files: &[(&str, &str)]) -> String {
        self.pull_with(app, number, title, files, |spec| spec)
    }

    pub fn pull_with(
        &self,
        app: &App,
        number: u32,
        title: &str,
        files: &[(&str, &str)],
        more: impl FnOnce(PullSpec) -> PullSpec,
    ) -> String {
        self.add(app, number, files, |branch, diff| {
            more(PullSpec::new(SLUG, number, title, OTHER).branches(branch, "main").diff(diff).ask(ME))
        });
        self.gitea.pull_url(SLUG, number)
    }

    /// A pull request of the user.
    pub fn mine(&self, app: &App, number: u32, files: &[(&str, &str)], more: impl FnOnce(PullSpec) -> PullSpec) {
        self.add(app, number, files, |branch, diff| {
            more(PullSpec::new(SLUG, number, "feat: mine", ME).branches(branch, "main").diff(diff))
        });
    }

    fn add(&self, app: &App, number: u32, files: &[(&str, &str)], spec: impl FnOnce(&str, String) -> PullSpec) {
        let branch = format!("topic-{number}");
        let (head, diff) = self.commit(app, number, &branch, files);
        self.gitea.add_pull(spec(&branch, diff).shas(&head, &self.tip(app, "main")));
    }

    pub fn push(&self, app: &App, number: u32, files: &[(&str, &str)]) {
        let (head, diff) = self.commit(app, number, &format!("topic-{number}"), files);
        self.gitea.push_commit(SLUG, number, &diff, &head);
    }

    /// The author writes the whole branch again from the base, so the old commits leave it.
    pub fn write_again(&self, app: &App, number: u32, files: &[(&str, &str)]) {
        let branch = format!("topic-{number}");
        app.git(&self.desk, &["checkout", "-q", "main"]);
        app.git(&self.desk, &["branch", "-q", "-D", &branch]);
        app.git(&self.desk, &["push", "-q", "origin", &format!(":{branch}")]);
        self.push(app, number, files);
    }

    /// Another person merges a change in the base.
    pub fn write_base(&self, app: &App, files: &[(&str, &str)]) {
        app.git(&self.desk, &["checkout", "-q", "main"]);
        for (path, text) in files {
            fs::write(self.desk.join(path), text).unwrap();
        }
        app.git(&self.desk, &["commit", "-q", "-a", "-m", "feat: other"]);
        app.git(&self.desk, &["push", "-q", "origin", "main"]);
    }

    /// The state of each review of the user, its general message and its remarks.
    pub fn reviews(&self, number: u32) -> Vec<(String, String, Vec<String>)> {
        self.gitea.reviews(SLUG, number, ME)
    }

    /// Writes the address and the token in the settings, as the user does.
    pub fn connect(&self, window: &mut Window, hold_secs: u32) {
        let _context = self.runtime.enter();
        let mut settings = window.replica.settings.clone();
        settings.forge.url = Some(self.gitea.url().into());
        settings.review.hold_secs = hold_secs;
        window.command(Command::UpdateSettings(settings.into())).unwrap();
        self.poll(window);
        window.until("the token", |window| window.replica.settings.forge.has_token.then_some(()));
    }

    /// A new token starts a read of the forge now.
    pub fn poll(&self, window: &mut Window) {
        window.command(Command::SetForgeToken { token: token(ME) }).unwrap();
    }
}
