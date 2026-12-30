//! Where a folder stands against the branch that a pull request goes to.

use crate::{
    Repo,
    error::{Error, Result},
    run::check_rev,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Standing {
    /// `None` if `HEAD` is on a commit and not on a branch.
    pub branch: Option<String>,
    /// The name of the default branch.
    pub base: Option<String>,
    /// The commits of the folder that the default branch does not have, and the reverse.
    pub ahead: u32,
    pub behind: u32,
    /// The files that no commit has.
    pub dirty: u32,
    /// The change since the folder left the default branch, with the files that no commit has.
    pub size: Change,
    /// No branch and no tag has the commit of the folder.
    pub loose: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Change {
    pub files: u32,
    pub added: u32,
    pub removed: u32,
}

/// The default branch: its name, and the revision that is the most recent on this computer.
struct Base {
    name: String,
    rev: String,
}

impl Repo {
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn standing(&self) -> Result<Standing> {
        let status = self.status()?;
        let mut standing = Standing { branch: status.branch, dirty: status.dirty, ..Standing::default() };
        if !self.has_commit("HEAD")? {
            return Ok(standing);
        }
        standing.loose = standing.branch.is_none() && self.is_loose()?;
        let Some(base) = self.base()? else {
            standing.size = self.change_size(None)?;
            return Ok(standing);
        };
        (standing.ahead, standing.behind) = self.distance(&base.rev)?;
        let start = if standing.ahead == 0 { None } else { self.merge_base("HEAD", &base.rev)? };
        standing.size = match (&start, standing.dirty) {
            (None, 0) => Change::default(),
            _ => self.change_size(start.as_deref())?,
        };
        standing.base = Some(base.name);
        Ok(standing)
    }

    /// The last commit that the folder and the default branch have. `None` without a default branch.
    pub fn branch_start(&self) -> Result<Option<String>> {
        self.base()?.map_or(Ok(None), |base| self.merge_base("HEAD", &base.rev))
    }

    /// The revision where a new branch starts.
    pub fn base_rev(&self) -> Result<Option<String>> {
        Ok(self.base()?.map(|base| base.rev))
    }

    /// The commits of the folder that the default branch does not have.
    pub fn ahead_of_base(&self) -> Result<u32> {
        self.base()?.map_or(Ok(0), |base| Ok(self.distance(&base.rev)?.0))
    }

    /// The default branch has this name.
    pub fn is_base(&self, branch: &str) -> Result<bool> {
        Ok(self.base()?.is_some_and(|base| base.name == branch))
    }

    pub fn has_branch(&self, name: &str) -> Result<bool> {
        self.read("show-ref").args(["--verify", "--quiet", &format!("refs/heads/{}", check_rev(name)?)]).check()
    }

    /// Merges the default branch into the branch of the folder, and gives its name. A conflict changes nothing.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn bring_base(&self) -> Result<String> {
        let base = self.base()?.ok_or(Error::NoBase)?;
        if base.rev != base.name {
            self.fetch_branch(&base.name)?;
        }
        let files = self.conflicts("HEAD", &base.rev)?;
        if !files.is_empty() {
            return Err(Error::Conflicts { base: base.name, files });
        }
        self.write("merge").args(["--quiet", "--no-edit", &base.rev]).done()?;
        Ok(base.name)
    }

    fn base(&self) -> Result<Option<Base>> {
        let refs = self.base_refs()?;
        let Some(name) = crate::status::default_branch(&refs) else { return Ok(None) };
        let remote = format!("refs/remotes/origin/{name}");
        let on_remote = refs.iter().any(|(known, target)| *known == remote || *target == remote);
        let rev = if on_remote { format!("origin/{name}") } else { name.clone() };
        Ok(Some(Base { name, rev }))
    }

    fn distance(&self, rev: &str) -> Result<(u32, u32)> {
        let counts = self.read("rev-list").args(["--left-right", "--count", &format!("HEAD...{rev}"), "--"]).text()?;
        let mut counts = counts.split('\t').map(|count| count.parse().unwrap_or(0));
        Ok((counts.next().unwrap_or(0), counts.next().unwrap_or(0)))
    }

    fn is_loose(&self) -> Result<bool> {
        Ok(self.read("for-each-ref").args(["--count=1", "--contains", "HEAD"]).text()?.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::short_stat;

    #[test]
    fn a_summary_of_git_gives_its_three_numbers() {
        let change = |files, added, removed| Change { files, added, removed };
        assert_eq!(short_stat(" 3 files changed, 344 insertions(+), 90 deletions(-)\n"), change(3, 344, 90));
        assert_eq!(short_stat(" 1 file changed, 1 deletion(-)"), change(1, 0, 1));
        assert_eq!(short_stat(""), change(0, 0, 0));
    }
}
