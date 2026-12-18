use protocol::RepoId;
use std::path::{Component, Path, PathBuf};
use url::Url;

/// A repository, or one of its worktrees, on the disk.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Root {
    repo: RepoId,
    path: PathBuf,
}

impl Root {
    /// Follows the symbolic links of `path`, because the tools answer with real paths.
    pub fn new(repo: RepoId, path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        Self { repo, path: path.canonicalize().unwrap_or(path) }
    }

    pub fn repo(&self) -> &RepoId {
        &self.repo
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The path on the disk of a name that [`Root::name`] gives.
    pub fn absolute(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    /// Relative to the repository with `/`. Absolute if the file is outside the repository.
    pub fn name(&self, path: &Path) -> String {
        match path.strip_prefix(&self.path) {
            Ok(inside) => inside
                .components()
                .filter_map(|part| match part {
                    Component::Normal(part) => Some(part.to_string_lossy()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("/"),
            Err(_) => path.to_string_lossy().into_owned(),
        }
    }

    pub(crate) fn folder_of(&self, name: &str) -> PathBuf {
        self.absolute(name).parent().map_or_else(|| self.path.clone(), Path::to_path_buf)
    }

    pub(crate) fn uri(&self, name: &str) -> String {
        uri(&self.absolute(name))
    }

    /// `None` for a document that is not a file, for example a library inside the program of the server.
    pub(crate) fn name_of_uri(&self, uri: &str) -> Option<String> {
        let url = Url::parse(uri).ok().filter(|url| url.scheme() == "file")?;
        Some(self.name(&url.to_file_path().ok()?))
    }
}

pub(crate) fn uri(path: &Path) -> String {
    Url::from_file_path(path).map(String::from).unwrap_or_default()
}

/// The folders from `from` up to `root`, both included. Only `from` if it is outside `root`.
pub(crate) fn folders_up(from: &Path, root: &Path) -> Vec<PathBuf> {
    if !from.starts_with(root) {
        return vec![from.to_path_buf()];
    }
    from.ancestors().take_while(|folder| folder.starts_with(root)).map(Path::to_path_buf).collect()
}

#[cfg(test)]
mod test {
    use super::*;

    fn root() -> Root {
        Root { repo: RepoId::from("repo_1"), path: PathBuf::from("/work/app") }
    }

    #[test]
    fn names_are_relative_inside_and_absolute_outside() {
        assert_eq!(root().name(Path::new("/work/app/src/a.ts")), "src/a.ts");
        assert_eq!(root().name(Path::new("/usr/lib/a.go")), "/usr/lib/a.go");
        assert_eq!(root().name(Path::new("/work/app2/a.go")), "/work/app2/a.go");
        assert_eq!(root().absolute("/usr/lib/a.go"), Path::new("/usr/lib/a.go"));
    }

    #[test]
    fn uris_keep_spaces_accents_and_brackets() {
        for name in ["src/a b.ts", "pages/[id].vue", "é/à#1.py", "100%.go"] {
            assert_eq!(root().name_of_uri(&root().uri(name)).as_deref(), Some(name));
        }
        assert_eq!(root().name_of_uri("file:///work/app/%5Bid%5D.vue").as_deref(), Some("[id].vue"));
    }

    #[test]
    fn a_document_that_is_not_a_file_has_no_name() {
        assert_eq!(root().name_of_uri("bundled:///libs/lib.es5.d.ts"), None);
        assert_eq!(root().name_of_uri("not a uri"), None);
    }

    #[test]
    fn folders_up_stops_at_the_root() {
        let up = folders_up(Path::new("/work/app/a/b"), Path::new("/work/app"));
        assert_eq!(up, ["/work/app/a/b", "/work/app/a", "/work/app"].map(PathBuf::from));
        assert_eq!(folders_up(Path::new("/usr/lib"), Path::new("/work/app")), [PathBuf::from("/usr/lib")]);
    }
}
