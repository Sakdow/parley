use crate::{
    Git, Repo,
    error::{Error, Result},
    run::{check_rev, items, lossy},
};
use std::fs;

/// The labels on the marks around a conflict.
pub const YOURS: &str = "yours";
pub const THEIRS: &str = "theirs";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Merge {
    Clean(String),
    /// Both sides of each conflict are in the text, between `<<<<<<< yours`, `=======` and `>>>>>>> theirs`.
    Conflict {
        text: String,
        count: u32,
    },
}

impl Git {
    /// Merges two versions of a text that started from `base`.
    #[tracing::instrument(skip_all, fields(bytes = yours.len()))]
    pub fn merge3(&self, base: &str, yours: &str, theirs: &str) -> Result<Merge> {
        if yours == theirs || theirs == base {
            return Ok(Merge::Clean(yours.into()));
        }
        if yours == base {
            return Ok(Merge::Clean(theirs.into()));
        }
        let folder = tempfile::tempdir().map_err(Error::io("make a temporary folder"))?;
        for (name, text) in [("yours", yours), ("base", base), ("theirs", theirs)] {
            fs::write(folder.path().join(name), text).map_err(Error::io("write a temporary file"))?;
        }
        // Outside a repository, Git reads the configuration files of the user and ignores each `-c` value.
        let mut call = self
            .read(folder.path(), "merge-file")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-p", "--quiet", "-L", YOURS, "-L", "base", "-L", THEIRS, "yours", "base", "theirs"]);
        let output = call.run()?;
        let text = lossy(&output.stdout);
        match output.code {
            Some(0) => Ok(Merge::Clean(text)),
            Some(count @ 1..=127) => Ok(Merge::Conflict { text, count: count as u32 }),
            _ => Err(call.failed(&output)),
        }
    }
}

impl Repo {
    /// The files that conflict if Git merges `head` into `base`. Empty if the merge is clean.
    ///
    /// Nothing changes in the working tree, the index or the branches.
    #[tracing::instrument(skip_all, fields(repo = %self.name(), files))]
    pub fn conflicts(&self, base: &str, head: &str) -> Result<Vec<String>> {
        let mut call = self
            .read("merge-tree")
            .args(["--write-tree", "--name-only", "--no-messages", "-z"])
            .args([check_rev(base)?, check_rev(head)?]);
        let output = call.run()?;
        // The first item is the tree of the merge.
        let files: Vec<_> = items(&output.stdout).skip(1).map(lossy).collect();
        tracing::Span::current().record("files", files.len());
        match output.code {
            Some(0) => Ok(Vec::new()),
            // An unknown revision gives this code too, without an output.
            Some(1) if !output.stdout.is_empty() => Ok(files),
            _ => Err(call.failed(&output)),
        }
    }
}
