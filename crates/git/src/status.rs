use crate::{
    Repo,
    error::Result,
    run::{items, lossy},
};
use protocol::RepoStatus;
use std::thread;

/// The flags that make a status list every file and never look inside a submodule.
pub(crate) const FLAGS: &[&str] =
    &["--porcelain=v2", "-z", "--untracked-files=all", "--ignore-submodules=dirty", "--no-show-stash"];

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Report<'a> {
    pub branch: Option<String>,
    pub has_commit: bool,
    /// Commits before and after the upstream branch. `None` without an upstream.
    pub distance: Option<(u32, u32)>,
    pub entries: Vec<Entry<'a>>,
}

impl Report<'_> {
    pub fn changes(&self) -> impl Iterator<Item = &Entry<'_>> {
        self.entries.iter().filter(|entry| entry.kind != Kind::Nested)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Entry<'a> {
    pub path: &'a [u8],
    pub kind: Kind,
    /// The letter of the working tree against the index, `.` if they are equal.
    pub work: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Tracked,
    Unmerged,
    Untracked,
    /// A folder that is another repository and not a submodule. It is not a change of this repository.
    Nested,
}

pub(crate) fn parse(output: &[u8]) -> Report<'_> {
    let mut report = Report::default();
    let mut items = items(output);
    while let Some(item) = items.next() {
        let Some((head, rest)) = item.split_at_checked(2) else { continue };
        match head {
            b"# " => header(&lossy(rest), &mut report),
            b"1 " => report.entries.extend(entry(rest, 8, Kind::Tracked)),
            b"2 " => {
                report.entries.extend(entry(rest, 9, Kind::Tracked));
                items.next();
            }
            b"u " => report.entries.extend(entry(rest, 10, Kind::Unmerged)),
            b"? " => {
                let kind = if rest.ends_with(b"/") { Kind::Nested } else { Kind::Untracked };
                report.entries.push(Entry { path: rest, kind, work: b'?' });
            }
            _ => {}
        }
    }
    report
}

fn header(line: &str, report: &mut Report) {
    match line.split_once(' ') {
        Some(("branch.oid", oid)) => report.has_commit = oid != "(initial)",
        Some(("branch.head", name)) => report.branch = (name != "(detached)").then(|| name.into()),
        Some(("branch.ab", counts)) => {
            report.distance = counts.split_once(' ').and_then(|(ahead, behind)| {
                Some((ahead.strip_prefix('+')?.parse().ok()?, behind.strip_prefix('-')?.parse().ok()?))
            });
        }
        _ => {}
    }
}

fn entry(rest: &[u8], fields: usize, kind: Kind) -> Option<Entry<'_>> {
    let path = rest.splitn(fields, |byte| *byte == b' ').nth(fields - 1)?;
    Some(Entry { path, kind, work: *rest.get(1)? })
}

impl Repo {
    /// `dirty` counts the files that differ from the last commit, new files included.
    ///
    /// Without an upstream, `ahead` and `behind` compare with the default branch of the remote.
    #[tracing::instrument(skip_all, fields(repo = %self.name(), dirty))]
    pub fn status(&self) -> Result<RepoStatus> {
        let (output, refs) = thread::scope(|scope| {
            let refs = scope.spawn(|| self.base_refs());
            let output = self.read("status").args(FLAGS).arg("--branch").config("status.renames=true").bytes();
            (output, refs.join())
        });
        let output = output?;
        let report = parse(&output);
        let refs = refs.unwrap_or_else(|_| Ok(Vec::new()))?;
        let default = default_branch(&refs).or_else(|| report.branch.clone().filter(|_| !report.has_commit));
        let distance = match (report.distance, &default) {
            (Some(distance), _) => distance,
            (None, Some(default)) if report.has_commit => self.distance_to_default(&refs, default)?,
            _ => (0, 0),
        };
        let dirty = report.changes().count() as u32;
        tracing::Span::current().record("dirty", dirty);
        Ok(RepoStatus { branch: report.branch, default_branch: default, ahead: distance.0, behind: distance.1, dirty })
    }

    /// The branch that a pull request goes to: what the remote says, then `main` or `master`.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn default_branch(&self) -> Result<Option<String>> {
        Ok(default_branch(&self.base_refs()?))
    }

    /// Name and target of the references that can tell the default branch.
    pub(crate) fn base_refs(&self) -> Result<Vec<(String, String)>> {
        let names =
            ["remotes/origin/HEAD", "remotes/origin/main", "remotes/origin/master", "heads/main", "heads/master"];
        let output = self
            .read("for-each-ref")
            .arg("--format=%(refname) %(symref)")
            .args(names.map(|name| format!("refs/{name}")))
            .text()?;
        Ok(output.lines().filter_map(|line| line.split_once(' ')).map(|(a, b)| (a.into(), b.into())).collect())
    }

    fn distance_to_default(&self, refs: &[(String, String)], default: &str) -> Result<(u32, u32)> {
        let remote = format!("refs/remotes/origin/{default}");
        if !refs.iter().any(|(name, target)| *name == remote || *target == remote) {
            return Ok((0, 0));
        }
        let counts =
            self.read("rev-list").args(["--left-right", "--count", &format!("HEAD...{remote}"), "--"]).text()?;
        let mut counts = counts.split('\t').map(|count| count.parse().unwrap_or(0));
        Ok((counts.next().unwrap_or(0), counts.next().unwrap_or(0)))
    }
}

pub(crate) fn default_branch(refs: &[(String, String)]) -> Option<String> {
    let head = refs.iter().find(|(name, _)| name == "refs/remotes/origin/HEAD");
    if let Some(branch) = head.and_then(|(_, target)| target.strip_prefix("refs/remotes/origin/")) {
        return Some(branch.into());
    }
    ["refs/remotes/origin/", "refs/heads/"].iter().find_map(|prefix| {
        ["main", "master"]
            .into_iter()
            .find(|branch| refs.iter().any(|(name, _)| name.strip_prefix(prefix) == Some(branch)))
            .map(String::from)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refs(names: &[(&str, &str)]) -> Vec<(String, String)> {
        names
            .iter()
            .map(|(a, b)| (format!("refs/{a}"), if b.is_empty() { String::new() } else { format!("refs/{b}") }))
            .collect()
    }

    #[test]
    fn the_remote_decides_the_default_branch() {
        let all = refs(&[
            ("heads/main", ""),
            ("remotes/origin/HEAD", "remotes/origin/develop"),
            ("remotes/origin/master", ""),
        ]);
        assert_eq!(default_branch(&all).as_deref(), Some("develop"));
        assert_eq!(default_branch(&all[2..]).as_deref(), Some("master"));
        assert_eq!(default_branch(&all[..1]).as_deref(), Some("main"));
        assert_eq!(default_branch(&[]), None);
    }

    #[test]
    fn every_kind_of_entry_gives_its_path() {
        let zero = "0".repeat(40);
        let text = [
            format!("# branch.oid {zero}"),
            "# branch.head a/b c".into(),
            "# branch.upstream origin/a".into(),
            "# branch.ab +3 -12".into(),
            format!("1 .M N... 100644 100644 100644 {zero} {zero} a file.rs"),
            format!("2 R. N... 100644 100644 100644 {zero} {zero} R100 new name"),
            "1 old name that looks like an entry".into(),
            format!("u UU N... 100644 100644 100644 100644 {zero} {zero} {zero} both sides"),
            "? été\n.txt".into(),
            "? other repository/".into(),
        ]
        .join("\0")
            + "\0";
        let report = parse(text.as_bytes());
        assert_eq!(report.branch.as_deref(), Some("a/b c"));
        assert_eq!((report.has_commit, report.distance), (true, Some((3, 12))));
        let found: Vec<_> = report.entries.iter().map(|e| (lossy(e.path), e.kind, e.work as char)).collect();
        assert_eq!(
            found,
            [
                ("a file.rs".to_string(), Kind::Tracked, 'M'),
                ("new name".into(), Kind::Tracked, '.'),
                ("both sides".into(), Kind::Unmerged, 'U'),
                ("été\n.txt".into(), Kind::Untracked, '?'),
                ("other repository/".into(), Kind::Nested, '?'),
            ]
        );
    }

    #[test]
    fn a_detached_head_and_an_empty_repository_have_no_commit_or_branch() {
        let report = parse(b"# branch.oid (initial)\0# branch.head main\0");
        assert_eq!((report.branch.as_deref(), report.has_commit, report.distance), (Some("main"), false, None));
        let report = parse(b"# branch.oid 12\0# branch.head (detached)\0");
        assert_eq!((report.branch, report.has_commit), (None, true));
        assert_eq!(parse(b""), Report::default());
    }
}
