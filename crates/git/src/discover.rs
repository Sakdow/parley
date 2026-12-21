use crate::{
    Git,
    error::{Error, Result},
    folder_name, git_dir,
    limits::{DISCOVER_DEPTH, DISCOVER_NESTED_DEPTH},
    slug,
};
use protocol::{FoundRepo, RepoId, Timestamp};
use std::{
    collections::HashSet,
    fs,
    path::{Component, Path, PathBuf},
    thread,
};

const SKIPPED: &[&str] = &[
    "node_modules",
    "bower_components",
    "vendor",
    "target",
    "dist",
    "build",
    "out",
    "pkg",
    "venv",
    "__pycache__",
    "site-packages",
    "snap",
    "Library",
];

/// What a folder says about its repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoInfo {
    pub name: String,
    /// The top folder of the working tree.
    pub path: PathBuf,
    /// `owner/name` from the address of `origin`.
    pub slug: Option<String>,
    /// The top folder of the repository that holds this one as a submodule.
    pub parent: Option<PathBuf>,
    /// The first commit. `None` before the first commit.
    pub root: Option<String>,
}

impl RepoInfo {
    pub fn into_repo(self, id: RepoId, parent: Option<RepoId>) -> protocol::Repo {
        protocol::Repo { id, name: self.name, path: self.path, slug: self.slug, parent, root: self.root }
    }
}

impl Git {
    /// The repository that holds `path`, which can be any folder inside it.
    #[tracing::instrument(skip_all)]
    pub fn open(&self, path: &Path) -> Result<RepoInfo> {
        let output = self.read(path, "rev-parse").args(["--show-toplevel", "--show-superproject-working-tree"]).text();
        let output = match output {
            Err(Error::Failed { output, .. }) if !output.contains("dubious ownership") => {
                return Err(Error::NotRepo { path: path.into() });
            }
            other => other?,
        };
        let mut lines = output.lines().map(PathBuf::from);
        let path = lines.next().ok_or_else(|| Error::NotRepo { path: path.into() })?;
        let slug = self.slug(&path)?;
        let root = self.first_commit(&path);
        Ok(RepoInfo { name: folder_name(&path), path, slug, parent: lines.next(), root })
    }

    /// `owner/name` on the forge, from the `origin` remote. A repository without this remote has none.
    pub fn slug(&self, path: &Path) -> Result<Option<String>> {
        let mut origin = self.read(path, "remote").args(["get-url", "origin"]);
        let origin = origin.run()?;
        Ok((origin.code == Some(0)).then(|| slug::parse(&String::from_utf8_lossy(&origin.stdout))).flatten())
    }

    /// The oldest commit of `HEAD`. A history with many first commits gives the smallest one, so the answer is stable.
    pub fn first_commit(&self, path: &Path) -> Option<String> {
        let roots = self.read(path, "rev-list").args(["--max-parents=0", "HEAD"]).text().ok()?;
        roots.lines().map(str::trim).filter(|root| !root.is_empty()).min().map(String::from)
    }

    /// The repositories under `roots`, the most recent commit first. Submodules are in the list. Linked worktrees
    /// are not, because they are a second folder of a repository that is already there.
    #[tracing::instrument(skip_all, fields(roots = roots.len(), repos))]
    pub fn discover(&self, roots: &[PathBuf]) -> Vec<FoundRepo> {
        let paths = find(roots);
        tracing::Span::current().record("repos", paths.len());
        let mut repos = in_parallel(&paths, |path| {
            let time = self.read(path, "log").args(["-1", "--format=%ct"]).text().ok();
            let last_commit = time.and_then(|time| time.parse().ok()).map(Timestamp::from_secs);
            vec![FoundRepo { name: folder_name(path), path: path.clone(), last_commit }]
        });
        repos.sort_by(|a, b| b.last_commit.cmp(&a.last_commit).then_with(|| a.path.cmp(&b.path)));
        repos
    }

    /// The repositories under `roots` whose `origin` remote is `slug`, in path order. Case does not count, as on the
    /// forge.
    #[tracing::instrument(skip_all, fields(roots = roots.len(), found))]
    pub fn clones_of(&self, roots: &[PathBuf], slug: &str) -> Vec<PathBuf> {
        let paths = find(roots);
        let mut clones = in_parallel(&paths, |path| {
            let origin = self.read(path, "remote").args(["get-url", "origin"]).text().ok();
            let same = origin.and_then(|url| slug::parse(&url)).is_some_and(|found| found.eq_ignore_ascii_case(slug));
            if same { vec![path.clone()] } else { Vec::new() }
        });
        clones.sort();
        tracing::Span::current().record("found", clones.len());
        clones
    }

    /// The repositories under `roots` whose first commit is `root`, in path order. A folder that moved is one of them.
    #[tracing::instrument(skip_all, fields(roots = roots.len(), found))]
    pub fn copies_of(&self, roots: &[PathBuf], root: &str) -> Vec<PathBuf> {
        let paths = find(roots);
        let mut copies = in_parallel(&paths, |path| {
            if self.first_commit(path).as_deref() == Some(root) { vec![path.clone()] } else { Vec::new() }
        });
        copies.sort();
        tracing::Span::current().record("found", copies.len());
        copies
    }
}

struct Folder {
    path: PathBuf,
    /// Levels that remain under this folder.
    depth: u8,
}

struct Visit {
    repo: Option<PathBuf>,
    next: Vec<Folder>,
}

fn find(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut level: Vec<_> = roots.iter().map(|path| Folder { path: path.clone(), depth: DISCOVER_DEPTH }).collect();
    let (mut seen, mut repos) = (HashSet::new(), Vec::new());
    while !level.is_empty() {
        let visits = in_parallel(&level, |folder| vec![visit(folder)]);
        level.clear();
        for visit in visits {
            repos
                .extend(visit.repo.filter(|path| seen.insert(fs::canonicalize(path).unwrap_or_else(|_| path.clone()))));
            level.extend(visit.next);
        }
    }
    repos
}

fn visit(folder: &Folder) -> Visit {
    let mut visit = Visit { repo: None, next: Vec::new() };
    let Ok(entries) = fs::read_dir(&folder.path) else { return visit };
    let mut depth = folder.depth.saturating_sub(1);
    for entry in entries.filter_map(std::result::Result::ok) {
        let name = entry.file_name();
        if name == ".git" {
            if is_linked_worktree(&folder.path) {
                return Visit { repo: None, next: Vec::new() };
            }
            visit.repo = git_dir(&folder.path).map(|_| folder.path.clone());
        } else if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let name = name.to_string_lossy();
            if !name.starts_with('.') && !SKIPPED.contains(&&*name) {
                visit.next.push(Folder { path: entry.path(), depth: 0 });
            }
        }
    }
    if visit.repo.is_some() {
        depth = depth.min(DISCOVER_NESTED_DEPTH - 1);
    }
    if folder.depth == 0 {
        visit.next.clear();
    }
    visit.next.iter_mut().for_each(|next| next.depth = depth);
    if visit.repo.is_some() {
        let modules = submodules(&folder.path).into_iter().filter(|path| path.join(".git").exists());
        visit.next.extend(modules.map(|path| Folder { path, depth: DISCOVER_NESTED_DEPTH }));
    }
    visit
}

fn is_linked_worktree(root: &Path) -> bool {
    git_dir(root).is_some_and(|dir| dir.join("commondir").is_file())
}

fn submodules(root: &Path) -> Vec<PathBuf> {
    let text = fs::read_to_string(root.join(".gitmodules")).unwrap_or_default();
    text.lines()
        .filter_map(|line| Some(Path::new(line.trim().strip_prefix("path")?.trim_start().strip_prefix('=')?.trim())))
        .filter(|path| path.components().all(|part| matches!(part, Component::Normal(_))))
        .filter(|path| !path.as_os_str().is_empty())
        .map(|path| root.join(path))
        .collect()
}

/// Keeps the order of the items.
fn in_parallel<T: Sync, R: Send>(items: &[T], run: impl Fn(&T) -> Vec<R> + Sync) -> Vec<R> {
    let threads = thread::available_parallelism().map_or(4, usize::from).min(8);
    if items.len() < 2 {
        return items.iter().flat_map(run).collect();
    }
    thread::scope(|scope| {
        let run = &run;
        let jobs: Vec<_> = items
            .chunks(items.len().div_ceil(threads))
            .map(|chunk| scope.spawn(move || chunk.iter().flat_map(run).collect::<Vec<_>>()))
            .collect();
        jobs.into_iter().flat_map(|job| job.join().unwrap_or_default()).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Enough for `git_dir`, without a process.
    fn repo(path: &Path) {
        fs::create_dir_all(path.join(".git")).unwrap();
        fs::write(path.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    }

    fn found(root: &Path) -> Vec<String> {
        let mut names: Vec<_> =
            find(&[root.into()]).iter().map(|p| p.strip_prefix(root).unwrap().display().to_string()).collect();
        names.sort();
        names
    }

    #[test]
    fn the_walk_skips_heavy_folders_and_stops_at_the_depth() {
        let root = tempfile::tempdir().unwrap();
        for path in
            ["a", "group/b", "node_modules/c", ".cache/d", "1/2/3/4/5/e", "1/2/3/4/5/6/f", "a/x/inner", "a/x/y/deep"]
        {
            repo(&root.path().join(path));
        }
        fs::create_dir_all(root.path().join("broken/.git")).unwrap();
        assert_eq!(found(root.path()), ["1/2/3/4/5/e", "a", "a/x/inner", "group/b"]);
    }

    #[test]
    fn a_declared_submodule_is_found_at_any_depth() {
        let root = tempfile::tempdir().unwrap();
        repo(root.path());
        let module = root.path().join("libs/third/party/deep");
        fs::create_dir_all(root.path().join(".git/modules/deep")).unwrap();
        fs::write(root.path().join(".git/modules/deep/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::create_dir_all(&module).unwrap();
        fs::write(module.join(".git"), "gitdir: ../../../../.git/modules/deep\n").unwrap();
        let text = "[submodule \"deep\"]\n\tpath = libs/third/party/deep\n\turl = x\n[submodule \"none\"]\n\tpath=none\n\tpath = .\n\tpath = ..\n";
        fs::write(root.path().join(".gitmodules"), text).unwrap();
        assert_eq!(found(root.path()), ["", "libs/third/party/deep"]);
    }

    #[test]
    fn the_order_stays_in_parallel() {
        let items: Vec<_> = (0..1000).collect();
        assert_eq!(in_parallel(&items, |n| vec![*n]), items);
    }
}
