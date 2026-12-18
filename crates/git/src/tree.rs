use crate::{
    Repo,
    error::{Error, Result},
    natural,
    run::{Call, items, lossy},
    status,
};
use protocol::TreeEntry;
use std::{collections::HashSet, fs, thread};

impl Repo {
    /// One level of the working tree: the folders, then the files. `folder` is empty for the root. A symbolic link to a
    /// folder is a folder.
    ///
    /// `rule` is always `None`. A folder of a submodule shows the state that this submodule gives.
    #[tracing::instrument(skip_all, fields(repo = %self.name(), entries))]
    pub fn tree(&self, folder: &str) -> Result<Vec<TreeEntry>> {
        let folder = folder.trim_matches('/');
        let mut entries = self.read_folder(folder)?;
        if let Some(link) = self.first_link(folder) {
            // Git reads no path past a symbolic link, so the entries under one take the state of the link.
            let ignored = self.is_ignored(link)?;
            entries.iter_mut().for_each(|entry| entry.ignored = ignored);
        } else {
            self.mark(folder, &mut entries)?;
        }
        entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| natural::compare(&a.name, &b.name)));
        tracing::Span::current().record("entries", entries.len());
        Ok(entries)
    }

    fn mark(&self, folder: &str, entries: &mut [TreeEntry]) -> Result<()> {
        let (owner, prefix) = self.owner(folder);
        let inner = folder[prefix.len()..].trim_start_matches('/');
        let path_in_owner = |entry: &TreeEntry| entry.path[prefix.len()..].trim_start_matches('/').to_string();
        let names: Vec<_> = entries.iter().map(path_in_owner).collect();

        let (ignored, changed) = thread::scope(|scope| {
            let ignored = scope.spawn(|| owner.ignored(&names));
            (ignored.join(), owner.changed_under(inner))
        });
        let (ignored, changed) = (ignored.unwrap_or_else(|_| Ok(HashSet::new()))?, changed?);
        for (entry, name) in entries.iter_mut().zip(names) {
            entry.changed = changed.iter().any(|path| covers(&name, path) || covers(path, &name));
            entry.ignored = ignored.contains(&name);
        }
        Ok(())
    }

    /// The first symbolic link on the way to `folder`, the folder included.
    fn first_link<'a>(&self, folder: &'a str) -> Option<&'a str> {
        let parents = folder.match_indices('/').map(|(at, _)| &folder[..at]);
        parents
            .chain([folder])
            .filter(|path| !path.is_empty())
            .find(|path| fs::symlink_metadata(self.root.join(path)).is_ok_and(|meta| meta.file_type().is_symlink()))
    }

    fn is_ignored(&self, path: &str) -> Result<bool> {
        let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
        let (owner, prefix) = self.owner(parent);
        let name = path[prefix.len()..].trim_start_matches('/').to_string();
        Ok(owner.ignored(std::slice::from_ref(&name))?.contains(&name))
    }

    fn read_folder(&self, folder: &str) -> Result<Vec<TreeEntry>> {
        let path = self.inside(folder)?;
        let entries =
            fs::read_dir(&path).map_err(|_| Error::NoFile { path: folder.into(), at: "the folder".into() })?;
        Ok(entries
            .filter_map(std::result::Result::ok)
            .filter(|entry| entry.file_name() != ".git")
            .map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                TreeEntry {
                    path: if folder.is_empty() { name.clone() } else { format!("{folder}/{name}") },
                    name,
                    dir: entry
                        .file_type()
                        .is_ok_and(|kind| kind.is_dir() || kind.is_symlink() && entry.path().is_dir()),
                    ignored: false,
                    rule: None,
                    changed: false,
                }
            })
            .collect())
    }

    /// The deepest repository that holds the folder, and its path in this one.
    fn owner<'a>(&self, folder: &'a str) -> (Repo, &'a str) {
        let mut prefix = folder;
        while !prefix.is_empty() {
            let root = self.root.join(prefix);
            if root.join(".git").exists() {
                return (self.git.repo(root), prefix);
            }
            prefix = prefix.rsplit_once('/').map_or("", |(parent, _)| parent);
        }
        (self.clone(), "")
    }

    fn ignored(&self, paths: &[String]) -> Result<HashSet<String>> {
        let ignored = ignored(self.read("check-ignore"), paths.iter().map(String::as_bytes))?;
        Ok(ignored.iter().map(|path| lossy(path)).collect())
    }

    fn changed_under(&self, folder: &str) -> Result<Vec<String>> {
        let call = self.read("status").args(status::FLAGS).args(["--no-renames", "--"]);
        let output = if folder.is_empty() { call.bytes()? } else { call.arg(folder).bytes()? };
        Ok(status::parse(&output).changes().map(|entry| lossy(entry.path)).collect())
    }
}

/// The paths that Git ignores among `paths`.
pub(crate) fn ignored<'a>(call: Call<'_>, paths: impl Iterator<Item = &'a [u8]>) -> Result<HashSet<Vec<u8>>> {
    // With `./` in front, Git does not read a name such as `:(top)` as a pattern.
    let input: Vec<u8> = paths.flat_map(|path| [b"./", path, b"\0"].concat()).collect();
    if input.is_empty() {
        return Ok(HashSet::new());
    }
    let mut call = call.pathspecs().args(["-z", "--stdin"]).input(input);
    let output = call.run()?;
    match output.code {
        Some(0 | 1) => {
            Ok(items(&output.stdout).filter_map(|path| path.strip_prefix(b"./")).map(<[u8]>::to_vec).collect())
        }
        _ => Err(call.failed(&output)),
    }
}

/// `path` is `folder` or is inside it.
fn covers(folder: &str, path: &str) -> bool {
    let folder = folder.trim_end_matches('/');
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::covers;

    #[test]
    fn a_folder_covers_only_its_own_files() {
        assert!(covers("src", "src/a/b"));
        assert!(covers("src", "src"));
        assert!(covers("nested/", "nested/a"));
        assert!(!covers("src", "src2/a"));
        assert!(!covers("src/a", "src"));
    }
}
