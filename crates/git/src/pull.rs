use crate::{
    Repo,
    error::{Error, Result},
    run::{Call, check_rev},
};
use std::{
    collections::HashSet,
    path::Path,
    sync::{Condvar, Mutex, PoisonError},
};

/// Hidden references, so Git keeps the commits and no branch of the user moves.
const PULL_REFS: &str = "refs/forge-pulls";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedPull {
    /// The commit that the forge shows now. It can be newer than the commit that the caller asked for.
    pub head: String,
    /// The last commit of the base branch.
    pub base: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullCommit {
    pub sha: String,
    pub author: String,
    /// In seconds since the Unix epoch.
    pub at: i64,
    /// The whole message.
    pub message: String,
}

impl Repo {
    /// Gets the commits of a pull request from `origin`. `head_sha` is present after a success.
    ///
    /// It always calls the remote. If [`Repo::has_commit`] is true for both sides, this call is not necessary.
    #[tracing::instrument(skip_all, fields(repo = %self.name(), number))]
    pub fn fetch_pull(&self, number: u32, head_sha: &str, base_branch: &str) -> Result<FetchedPull> {
        let (head_ref, base_ref) = pull_refs(number);
        check_rev(head_sha)?;
        self.fetch(&[
            &format!("+refs/pull/{number}/head:{head_ref}"),
            &format!("+refs/heads/{}:{base_ref}", check_rev(base_branch)?),
        ])?;
        if !self.has_commit(head_sha)? {
            // A forced push removed this commit from the pull request. The forge can still have it.
            let gone = |error| match error {
                Error::Failed { .. } => Error::NoCommit { sha: head_sha.into() },
                other => other,
            };
            self.fetch(&[head_sha]).map_err(gone)?;
        }
        let shas = self.read("rev-parse").args([&head_ref, &base_ref]).text()?;
        let (head, base) = shas.split_once('\n').unwrap_or((&shas, ""));
        Ok(FetchedPull { head: head.into(), base: base.into() })
    }

    /// The commits that `head` has and `base` does not have, from the oldest. The list has the `max` newest ones, and the
    /// number counts all of them.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn commits_between(&self, base: &str, head: &str, max: usize) -> Result<(Vec<PullCommit>, usize)> {
        let range = format!("{}..{}", check_rev(base)?, check_rev(head)?);
        let count = self.read("rev-list").args(["--count", &range, "--"]).text()?;
        let max = format!("--max-count={max}");
        let text = self.read("log").args(["-z", "--format=%H%x1f%an%x1f%ct%x1f%B", &max, &range, "--"]).text()?;
        let commit = |item: &str| {
            let mut parts = item.splitn(4, '\x1f');
            let mut next = || parts.next().map(str::trim);
            let (sha, author, at, message) = (next()?, next()?, next()?, next()?);
            Some(PullCommit {
                sha: sha.into(),
                author: author.into(),
                at: at.parse().unwrap_or_default(),
                message: message.into(),
            })
        };
        let mut commits: Vec<PullCommit> = text.split('\0').filter_map(commit).collect();
        commits.reverse();
        Ok((commits, count.trim().parse().unwrap_or_default()))
    }

    /// Removes the references of a pull request that is closed. Git deletes the commits later.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn forget_pull(&self, number: u32) -> Result<()> {
        let (head, base) = pull_refs(number);
        self.write("update-ref").arg("--stdin").input(format!("delete {head}\ndelete {base}\n")).done()
    }

    /// Moves `origin/{name}` to the last commit of the remote.
    pub(crate) fn fetch_branch(&self, name: &str) -> Result<()> {
        let name = check_rev(name)?;
        self.fetch(&[&format!("+refs/heads/{name}:refs/remotes/origin/{name}")])
    }

    fn fetch(&self, refs: &[&str]) -> Result<()> {
        let _turn = self.git.fetches.take(&self.root, refs);
        let call = self.write("fetch").args([
            "--quiet",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            "--no-auto-maintenance",
            // Without this, `origin/main` moves as after a fetch of the user.
            "--refmap=",
            "origin",
        ]);
        self.network(call.args(refs)).done()
    }

    /// A remote that does not answer or that asks a question must fail, because nobody can answer.
    pub(crate) fn network<'a>(&self, call: Call<'a>) -> Call<'a> {
        let call = call.config("http.lowSpeedLimit=1000").config("http.lowSpeedTime=30");
        let own_ssh = call.var("GIT_SSH_COMMAND").is_some()
            || call.var("GIT_SSH").is_some()
            || self.read("config").args(["--get", "core.sshCommand"]).check().unwrap_or(false);
        if own_ssh {
            return call;
        }
        let ssh = "ssh -o BatchMode=yes -o ConnectTimeout=15 -o ServerAliveInterval=15 -o ServerAliveCountMax=3";
        call.env("GIT_SSH_COMMAND", ssh)
    }
}

/// The fetches that run. Git refuses the second of two fetches that move the same reference at the same time.
#[derive(Debug, Default)]
pub(crate) struct Fetches {
    running: Mutex<HashSet<String>>,
    end: Condvar,
}

struct FetchTurn<'a> {
    fetches: &'a Fetches,
    key: String,
}

impl Fetches {
    fn take(&self, root: &Path, refs: &[&str]) -> FetchTurn<'_> {
        let key = format!("{} {}", root.display(), refs.join(" "));
        let running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        let wait = self.end.wait_while(running, |running| running.contains(&key));
        wait.unwrap_or_else(PoisonError::into_inner).insert(key.clone());
        FetchTurn { fetches: self, key }
    }
}

impl Drop for FetchTurn<'_> {
    fn drop(&mut self) {
        self.fetches.running.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.key);
        self.fetches.end.notify_all();
    }
}

fn pull_refs(number: u32) -> (String, String) {
    (format!("{PULL_REFS}/{number}/head"), format!("{PULL_REFS}/{number}/base"))
}
