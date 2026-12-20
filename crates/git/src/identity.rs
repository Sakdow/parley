//! The program itself, and the name and the email that it writes in a commit.

use crate::{Git, Repo, Result};
use std::path::Path;

impl Git {
    /// For example `2.43.0`. `None` if the program does not run.
    pub fn version(&self) -> Option<String> {
        let output = self.read(&std::env::temp_dir(), "version").run().ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        let version = text.trim().strip_prefix("git version ")?;
        (output.code == Some(0)).then(|| version.to_string())
    }

    /// The name and the email of the settings of the user, as `Name <email>`. `None` if one of them is missing.
    pub fn identity(&self) -> Result<Option<String>> {
        identity(self, &std::env::temp_dir())
    }

    /// Writes the name and the email in the settings of the user. A repository that has its own keeps them.
    pub fn set_identity(&self, name: &str, email: &str) -> Result<()> {
        let dir = std::env::temp_dir();
        for (key, value) in [("user.name", name), ("user.email", email)] {
            self.write(&dir, "config").args(["--global", key, value]).done()?;
        }
        Ok(())
    }
}

impl Repo {
    /// The name and the email of a commit in this repository, as `Name <email>`.
    pub fn identity(&self) -> Result<Option<String>> {
        identity(&self.git, &self.root)
    }
}

/// Git guesses a name from the computer when nothing is set. A commit with it fails, so the guess does not count.
fn identity(git: &Git, dir: &Path) -> Result<Option<String>> {
    let output = git.read(dir, "var").config("user.useConfigOnly=true").arg("GIT_COMMITTER_IDENT").run()?;
    if output.code != Some(0) {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    // The line ends with the time and the time zone of the commit.
    Ok(text.trim().rsplitn(3, ' ').nth(2).map(str::to_string))
}
