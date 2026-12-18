use crate::{
    Repo,
    error::{Error, Result, clean_output},
    run::{Call, check_rev, items, lossy},
    temp_index::TempIndex,
};
use std::{fs, path::Path, thread, time::Duration};

impl Repo {
    /// Commits the content on the disk of `files` only. What the user staged for other files stays staged.
    ///
    /// A deleted file or the two names of a rename must be in `files`. The hooks run. Gives the new commit.
    #[tracing::instrument(skip_all, fields(repo = %self.name(), files = files.len()))]
    pub fn commit(&self, files: &[String], message: &str) -> Result<String> {
        for file in files {
            self.inside(file)?;
        }
        self.commit_with(message, |index| {
            self.write("update-index")
                .index(index)
                .args(["--add", "--remove", "--replace", "-z", "--stdin"])
                .input(files.join("\0"))
                .done()
        })
    }

    /// Makes a commit in this repository that moves its submodule `path` to `commit`. Nothing else goes in it.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn bump_submodule(&self, path: &str, commit: &str, message: &str) -> Result<String> {
        let folder = self.inside(path)?;
        let path = path.trim_end_matches('/');
        if !self.read("ls-tree").args(["HEAD", "--", path]).text()?.starts_with("160000 ") {
            return Err(Error::NotSubmodule { path: path.into() });
        }
        let module = self.git.repo(folder);
        let object = format!("{}^{{commit}}", check_rev(commit)?);
        let mut full = module.read("rev-parse").args(["--verify", "--quiet", &object]);
        let full = full.run()?;
        if full.code != Some(0) {
            return Err(Error::InvalidRev { rev: commit.into() });
        }
        let sha = lossy(full.stdout.trim_ascii_end());
        self.commit_with(message, |index| {
            self.write("update-index").index(index).args(["--cacheinfo", &format!("160000,{sha},{path}")]).done()
        })
    }

    /// Makes a branch at `HEAD` and puts `HEAD` on it. The files and the index do not change.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn create_branch(&self, name: &str) -> Result<()> {
        self.write("switch").args(["--quiet", "--no-track", "--create", check_rev(name)?]).done()
    }

    /// Sends a branch to `origin` and sets its upstream. It never forces. Gives what the remote says.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn push(&self, branch: &str) -> Result<String> {
        let reference = format!("refs/heads/{}", check_rev(branch)?);
        let call = self.hooked("push").args([
            "--porcelain",
            "--no-force",
            "--set-upstream",
            // A parent repository must not point to a commit that nobody else can get.
            "--recurse-submodules=check",
            "origin",
            &format!("{reference}:{reference}"),
        ]);
        let output = run_with_hooks(self.network(call))?;
        Ok(clean_output(&[&output]))
    }

    /// Commits from an index that holds `HEAD` and what `change` adds. The index of the user follows after a success.
    fn commit_with(&self, message: &str, change: impl FnOnce(&TempIndex) -> Result<()>) -> Result<String> {
        if message.trim().is_empty() {
            return Err(Error::NoMessage);
        }
        self.make_sure_nothing_is_in_progress()?;
        let has_commit = self.has_commit("HEAD")?;
        let index = if has_commit { self.temp_index()? } else { TempIndex::empty()? };
        if has_commit {
            self.write("read-tree").index(&index).args(["--reset", "HEAD"]).done()?;
        }
        change(&index)?;
        if self.is_empty_commit(&index, has_commit)? {
            return Err(Error::NothingToCommit);
        }
        let call = self.hooked("commit").index(&index).args(["--quiet", "--cleanup=whitespace", "--file=-"]);
        match run_with_hooks(call.input(message)) {
            Err(Error::Failed { .. }) if !self.has_identity()? => return Err(Error::NoIdentity),
            other => other?,
        };
        let commit = self.read("rev-parse").arg("HEAD").text()?;
        if let Err(error) = self.follow_commit(&commit) {
            // The commit exists, so a failure here must not make the caller commit again.
            tracing::warn!(%error, "the index does not follow the commit");
        }
        Ok(commit)
    }

    fn is_empty_commit(&self, index: &TempIndex, has_commit: bool) -> Result<bool> {
        if has_commit {
            self.read("diff-index")
                .index(index)
                .args(["--cached", "--quiet", "--ignore-submodules=none", "HEAD", "--"])
                .check()
        } else {
            Ok(self.read("ls-files").index(index).bytes()?.is_empty())
        }
    }

    /// Puts the files of the commit in the index of the user. A hook can add files, so the commit gives the list.
    fn follow_commit(&self, commit: &str) -> Result<()> {
        let output = self
            .read("diff-tree")
            .args(["-r", "-z", "--root", "--raw", "--no-commit-id", "--no-renames", "--no-abbrev"])
            .args(["--ignore-submodules=none", commit])
            .bytes()?;
        let mut entries = Vec::new();
        let mut fields = items(&output);
        while let (Some(change), Some(path)) = (fields.next(), fields.next()) {
            let change = lossy(change);
            let mut change = change.split(' ');
            if let (Some(mode), Some(object)) = (change.nth(1), change.nth(1)) {
                entries.extend_from_slice(format!("{mode} {object}\t").as_bytes());
                entries.extend_from_slice(path);
                entries.push(0);
            }
        }
        let mut tries = 0;
        loop {
            let call = self.write("update-index").args(["--replace", "-z", "--index-info"]).input(entries.clone());
            match call.done() {
                // Another command of the user holds the lock.
                Err(Error::Failed { output, .. }) if output.contains("index.lock") && tries < 20 => {
                    tries += 1;
                    thread::sleep(Duration::from_millis(50));
                }
                other => break other?,
            }
        }
        // It reads the dates of the files again, so the next status is fast. It exits with 1 if a file is changed.
        self.write("update-index").args(["-q", "--refresh"]).check().map(drop)
    }

    fn has_identity(&self) -> Result<bool> {
        let mut call = self.read("var").config("user.useConfigOnly=true").arg("GIT_COMMITTER_IDENT");
        Ok(call.run()?.code == Some(0))
    }

    /// A commit during a merge takes the other branch as a parent, with only a part of its files.
    fn make_sure_nothing_is_in_progress(&self) -> Result<()> {
        let dir = self.git_dir()?;
        let operations = [
            ("MERGE_HEAD", "merge"),
            ("CHERRY_PICK_HEAD", "cherry-pick"),
            ("REVERT_HEAD", "revert"),
            ("rebase-merge", "rebase"),
            ("rebase-apply", "rebase"),
        ];
        match operations.iter().find(|(file, _)| dir.join(file).exists()) {
            Some((_, operation)) => Err(Error::Busy { operation }),
            None => Ok(()),
        }
    }
}

/// Runs a command and tells apart a hook that refuses and another failure. Gives both outputs after a success.
fn run_with_hooks(call: Call<'_>) -> Result<Vec<u8>> {
    let folder = tempfile::tempdir().map_err(Error::io("make a temporary folder"))?;
    let trace = folder.path().join("trace");
    let mut call = call.env("GIT_TRACE2_EVENT", &trace);
    let output = call.run_to_files(folder.path())?;
    if output.code == Some(0) {
        return Ok([output.stderr, output.stdout].join(&b'\n'));
    }
    let text = clean_output(&[&output.stderr, &output.stdout]);
    if let Some(hook) = failed_hook(&trace) {
        return Err(Error::Hook { hook, output: text });
    }
    let rejected = output.stdout.split(|byte| *byte == b'\n').any(|line| {
        line.starts_with(b"!") && [&b"(fetch first)"[..], b"(non-fast-forward)"].iter().any(|why| line.ends_with(why))
    });
    if rejected { Err(Error::Rejected { output: text }) } else { Err(call.failed(&output)) }
}

/// Reads the events that `git` writes about its own processes. A `git` inside a hook has a `/` in its session.
fn failed_hook(trace: &Path) -> Option<String> {
    let text = fs::read_to_string(trace).ok()?;
    let mut hooks: Vec<(u64, String)> = Vec::new();
    for line in text.lines() {
        let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        if event["sid"].as_str().is_none_or(|sid| sid.contains('/')) {
            continue;
        }
        let Some(child) = event["child_id"].as_u64() else { continue };
        match (event["event"].as_str(), event["hook_name"].as_str()) {
            (Some("child_start"), Some(name)) => hooks.push((child, name.into())),
            (Some("child_exit"), _) if event["code"].as_i64() != Some(0) => {
                if let Some((_, name)) = hooks.iter().find(|(id, _)| *id == child) {
                    return Some(name.clone());
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hook_of(events: &str) -> Option<String> {
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(file.path(), events).unwrap();
        failed_hook(file.path())
    }

    #[test]
    fn the_trace_gives_the_hook_that_failed() {
        let start = |sid: &str, id: u32, hook: &str| {
            format!("{{\"event\":\"child_start\",\"sid\":\"{sid}\",\"child_id\":{id},\"hook_name\":\"{hook}\"}}\n")
        };
        let exit = |sid: &str, id: u32, code: i32| {
            format!("{{\"event\":\"child_exit\",\"sid\":\"{sid}\",\"child_id\":{id},\"code\":{code}}}\n")
        };
        let passed = start("a", 0, "pre-commit") + &exit("a", 0, 0);
        assert_eq!(hook_of(&passed), None);
        assert_eq!(
            hook_of(&(passed.clone() + &start("a", 1, "commit-msg") + &exit("a", 1, 2))),
            Some("commit-msg".into())
        );
        let other = "{\"event\":\"child_start\",\"sid\":\"a\",\"child_id\":1}\n".to_string() + &exit("a", 1, 1);
        assert_eq!(hook_of(&other), None);
        assert_eq!(hook_of(&(start("a/b", 0, "post-checkout") + &exit("a/b", 0, 1))), None);
        assert_eq!(hook_of("not json\n"), None);
    }
}
