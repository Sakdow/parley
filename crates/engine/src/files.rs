//! The files of the repositories: read, write and the conflicts between the user and Claude.

use crate::{Engine, Shared, blocking, failed, not_found, previews};
use core_logic::Fact;
use git::limits::SHOW_BYTES;
use protocol::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    io::{self, Write as _},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// The texts that a window read. One of them is the common base of a merge.
const KEPT: usize = 64;
const KEPT_BYTES: usize = 32 * 1024 * 1024;
const RECENT: usize = 50;

#[derive(Default)]
pub struct Files {
    inner: Mutex<Inner>,
    /// Two writes at the same time lose one of the two.
    gate: Mutex<()>,
}

#[derive(Default)]
struct Inner {
    texts: VecDeque<(String, Arc<str>)>,
    /// The last opened files, from the newest.
    recent: VecDeque<(RepoId, String)>,
    /// Files outside the repositories that a definition leads to, such as a standard library. They are read-only.
    outside: HashSet<String>,
}

/// The two versions of a file, for the time of the question to the user.
#[derive(Serialize, Deserialize)]
struct Sides {
    yours: String,
    claude: String,
}

impl Files {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn recent(&self) -> Vec<(RepoId, String)> {
        self.inner().recent.iter().cloned().collect()
    }

    /// The window can read the absolute paths among these places.
    pub fn allow(&self, places: &[Place]) {
        let outside = places.iter().map(|place| &place.path).filter(|path| Path::new(path).is_absolute());
        self.inner().outside.extend(outside.cloned());
    }

    fn keep(&self, hash: &str, text: &str) {
        let mut inner = self.inner();
        inner.texts.retain(|(known, _)| known != hash);
        inner.texts.push_front((hash.into(), text.into()));
        while inner.texts.len() > KEPT || inner.texts.iter().map(|(_, text)| text.len()).sum::<usize>() > KEPT_BYTES {
            inner.texts.pop_back();
        }
    }

    fn text(&self, hash: &str) -> Option<Arc<str>> {
        self.inner().texts.iter().find(|(known, _)| known == hash).map(|(_, text)| text.clone())
    }

    fn opened(&self, repo: &RepoId, path: &str) {
        let mut inner = self.inner();
        inner.recent.retain(|known| (&known.0, known.1.as_str()) != (repo, path));
        inner.recent.push_front((repo.base(), path.into()));
        inner.recent.truncate(RECENT);
    }
}

/// The file on the disk. It is in the repository, also through a symbolic link, and it is not in `.git`.
pub fn inside(root: &Path, path: &str) -> Result<PathBuf, Refusal> {
    let refuse = || Refusal::new(RefusalCode::Invalid, format!("{path} is not a file of this repository"));
    let relative = Path::new(path);
    let mut parts = relative.components();
    let first = parts.clone().next().ok_or_else(refuse)?;
    if first.as_os_str() == ".git" || !parts.all(|part| matches!(part, Component::Normal(_))) {
        return Err(refuse());
    }
    let root = root.canonicalize().map_err(failed)?;
    let full = root.join(relative);
    let known = full.ancestors().find(|path| path.exists()).ok_or_else(refuse)?;
    let real = known.canonicalize().map_err(failed)?;
    if !real.starts_with(&root) {
        return Err(refuse());
    }
    Ok(if known == full { real } else { full })
}

/// Writes a file in one move, so a reader never sees a half.
pub fn replace(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = file.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(folder)?;
    let mut draft = tempfile::Builder::new().prefix(".save-").tempfile_in(folder)?;
    draft.write_all(bytes)?;
    match std::fs::metadata(file) {
        Ok(old) => std::fs::set_permissions(draft.path(), old.permissions())?,
        Err(_) => new_permissions(draft.path())?,
    }
    draft.as_file().sync_all()?;
    draft.persist(file).map_err(|error| error.error)?;
    Ok(())
}

/// A temporary file is only for its owner. A source file is for all the users.
#[cfg(unix)]
fn new_permissions(file: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o644))
}

#[cfg(not(unix))]
fn new_permissions(_: &Path) -> io::Result<()> {
    Ok(())
}

/// A text as the window shows it: each line ends with one character.
struct Content {
    text: String,
    hash: String,
    /// The file ends its lines in the way of Windows.
    crlf: bool,
}

impl Content {
    fn of(bytes: &[u8]) -> Self {
        let text = String::from_utf8_lossy(bytes);
        let crlf = text.contains("\r\n");
        let text = if crlf { text.replace("\r\n", "\n") } else { text.into_owned() };
        Self { text, hash: context::rule::hash(bytes), crlf }
    }

    fn bytes(&self, text: &str) -> Vec<u8> {
        if self.crlf { text.replace('\n', "\r\n").into_bytes() } else { text.into() }
    }
}

fn too_large(limit: u64) -> Refusal {
    Refusal::new(RefusalCode::TooLarge, format!("this file has more than {} MB", limit >> 20))
}

fn read_limited(file: &Path, limit: u64) -> Result<Vec<u8>, Refusal> {
    let meta = std::fs::metadata(file).map_err(|_| not_found("this file does not exist any more"))?;
    if meta.is_dir() {
        return Err(Refusal::new(RefusalCode::Invalid, "this path is a folder"));
    }
    if meta.len() > limit {
        return Err(too_large(limit));
    }
    std::fs::read(file).map_err(failed)
}

pub async fn read(engine: &Shared, id: &RepoId, path: String, rev: Option<String>) -> Result<FileText, Refusal> {
    let repo = engine.place(id)?;
    let engine = engine.clone();
    blocking(move || {
        let git = engine.git.repo(&repo.path);
        let outside = engine.files.inner().outside.contains(&path);
        let place = match (&rev, outside) {
            (Some(_), _) => None,
            (None, true) => Some(PathBuf::from(&path)),
            (None, false) => Some(inside(&repo.path, &path)?),
        };
        let bytes = match (&rev, &place) {
            (Some(rev), _) => git.show(rev, &path).map_err(failed)?,
            (None, Some(place)) => read_limited(place, previews::largest(&path))?,
            (None, None) => Vec::new(),
        };
        let hash = context::rule::hash(&bytes);
        let copies = previews::folder(&engine.options.folder);
        let image = place.map(|place| previews::describe(&place, &bytes, &hash, &copies)).transpose()?.flatten();
        let is_picture = image.as_ref().is_some_and(|image| image.kind != ImageKind::Svg);
        if !is_picture && rev.is_none() && bytes.len() as u64 > SHOW_BYTES {
            return Err(too_large(SHOW_BYTES));
        }
        let binary = is_picture || git::is_binary(&bytes);
        let text = if binary { String::new() } else { Content::of(&bytes).text };
        let (repo_id, changed) = (repo.id.clone(), Vec::new());
        let mut file = FileText { repo: repo_id, path: path.clone(), text, hash, changed, binary, image };
        if rev.is_some() || outside {
            return Ok(file);
        }
        if !file.binary {
            file.changed = git.changed_lines(&path).unwrap_or_default();
            engine.files.keep(&file.hash, &file.text);
            engine.code.opened(&engine, &repo, &path, &file.text);
        }
        if !file.binary || is_picture {
            engine.files.opened(&repo.id, &path);
        }
        Ok(file)
    })
    .await
}

enum Written {
    Done { hash: String, merged: bool },
    Conflict,
}

/// Saves what the user wrote. `base` is the hash of the text that the user started from. If Claude changed other lines
/// since, the two changes stay. If they changed the same lines, the user chooses.
pub async fn write(engine: &Shared, id: &RepoId, path: String, text: String, base: String) -> Result<(), Refusal> {
    let repo = engine.place(id)?;
    let written = {
        let (engine, repo, path) = (engine.clone(), repo.clone(), path.clone());
        blocking(move || {
            let written = save(&engine, &repo, &path, &text, &base)?;
            let saved = matches!(written, Written::Done { .. });
            let changed = saved.then(|| engine.git.repo(&repo.path).changed_lines(&path).unwrap_or_default());
            Ok::<_, Refusal>((written, changed.unwrap_or_default()))
        })
        .await?
    };
    match written {
        (Written::Done { hash, merged }, changed) => {
            engine.live(Live::FileSaved { repo: id.clone(), path: path.clone(), hash, changed, merged });
            engine.repos.touched(id, vec![path]);
            Ok(())
        }
        (Written::Conflict, _) => {
            let (workspace, thread) = owner(engine, id);
            if let Some(workspace) = workspace {
                let fact = Fact::Conflicted { workspace, thread, repo: id.clone(), path: path.clone() };
                engine.brain.told(fact).await?;
            }
            Err(Refusal::new(RefusalCode::Changed, format!("{path} changed on the same lines")))
        }
    }
}

fn save(engine: &Engine, repo: &Repo, path: &str, text: &str, base: &str) -> Result<Written, Refusal> {
    let file = inside(&repo.path, path)?;
    let _gate = engine.files.gate.lock().unwrap_or_else(PoisonError::into_inner);
    let current = if file.exists() { Content::of(&read_limited(&file, SHOW_BYTES)?) } else { Content::of(b"") };
    let text = text.replace("\r\n", "\n");
    let mut merged = false;
    let saved = if current.hash == base || current.text.is_empty() || current.text == text {
        text
    } else {
        let start = engine.files.text(base);
        // Without the common start, all the lines count as changed on the two sides.
        let start = start.as_deref().unwrap_or_default();
        match engine.git.merge3(start, &text, &current.text).map_err(failed)? {
            git::Merge::Clean(both) => {
                merged = both != text;
                both
            }
            git::Merge::Conflict { .. } => {
                keep_sides(engine, &repo.id, path, &Sides { yours: text, claude: current.text })?;
                return Ok(Written::Conflict);
            }
        }
    };
    let bytes = current.bytes(&saved);
    replace(&file, &bytes).map_err(failed)?;
    let hash = context::rule::hash(&bytes);
    engine.files.keep(&hash, &saved);
    engine.code.saved(repo, path, &saved);
    Ok(Written::Done { hash, merged })
}

fn sides_file(engine: &Engine, repo: &RepoId, path: &str) -> PathBuf {
    let name = context::rule::hash(format!("{repo}\n{path}").as_bytes());
    engine.options.folder.join("conflicts").join(format!("{name}.json"))
}

fn keep_sides(engine: &Engine, repo: &RepoId, path: &str, sides: &Sides) -> Result<(), Refusal> {
    let bytes = serde_json::to_vec(sides).map_err(failed)?;
    replace(&sides_file(engine, repo, path), &bytes).map_err(failed)
}

/// Applies the choice of the user after a conflict.
pub async fn resolve(engine: &Shared, id: &RepoId, path: String, side: Side) -> Result<(), Refusal> {
    let repo = engine.place(id)?;
    let file = sides_file(engine, id, &path);
    let shared = engine.clone();
    let name = path.clone();
    blocking(move || {
        let bytes = std::fs::read(&file).map_err(|_| not_found("the two versions are gone. Open the file again"))?;
        let sides: Sides = serde_json::from_slice(&bytes).map_err(failed)?;
        if side == Side::Yours {
            let target = inside(&repo.path, &name)?;
            let _gate = shared.files.gate.lock().unwrap_or_else(PoisonError::into_inner);
            let current = std::fs::read(&target).map(|bytes| Content::of(&bytes)).unwrap_or_else(|_| Content::of(b""));
            if current.text != sides.claude && current.text != sides.yours {
                let detail = format!("{name} changed again since the question");
                return Err(Refusal::new(RefusalCode::Changed, detail));
            }
            replace(&target, &current.bytes(&sides.yours)).map_err(failed)?;
        }
        std::fs::remove_file(&file).map_err(failed)
    })
    .await?;
    engine.repos.touched(id, vec![path]);
    Ok(())
}

/// Who wrote in this folder at the same time as the user.
fn owner(engine: &Engine, id: &RepoId) -> (Option<WorkspaceId>, Option<ThreadId>) {
    let state = engine.state();
    let working = |thread: &&Thread| {
        matches!(thread.status, ThreadStatus::Working | ThreadStatus::Waiting)
            && thread.repos().any(|r| *r == id.base())
    };
    let thread = match id.worktree() {
        Some(thread) => state.threads.get(&thread),
        None => state.threads.values().find(working),
    };
    let workspace = thread.map(|thread| thread.workspace.clone()).or_else(|| {
        state.workspaces.values().find(|workspace| workspace.repos.contains(&id.base())).map(|w| w.id.clone())
    });
    (workspace, thread.map(|thread| thread.id.clone()))
}

/// Applies the edits of a rename, of a fix or of a format. It writes nothing if one of them does not apply.
pub async fn apply(engine: &Shared, id: &RepoId, edits: Vec<TextEdit>) -> Result<(), Refusal> {
    let repo = engine.place(id)?;
    let shared = engine.clone();
    let paths = blocking(move || {
        let mut by_file: BTreeMap<String, Vec<TextEdit>> = BTreeMap::new();
        for edit in edits {
            by_file.entry(edit.path.clone()).or_default().push(edit);
        }
        let _gate = shared.files.gate.lock().unwrap_or_else(PoisonError::into_inner);
        let mut ready = Vec::new();
        for (path, edits) in by_file {
            let file = inside(&repo.path, &path)?;
            let content = Content::of(&read_limited(&file, SHOW_BYTES)?);
            let text = editor::edits::apply(&content.text, &edits).map_err(failed)?;
            ready.push((path, file, content.bytes(&text), text));
        }
        let mut paths = Vec::new();
        for (path, file, bytes, text) in ready {
            replace(&file, &bytes).map_err(failed)?;
            shared.code.saved(&repo, &path, &text);
            paths.push(path);
        }
        Ok::<_, Refusal>(paths)
    });
    engine.repos.touched(id, paths.await?);
    Ok(())
}

pub async fn tree(engine: &Shared, id: &RepoId, folder: String) -> Result<Vec<TreeEntry>, Refusal> {
    let repo = engine.place(id)?;
    let (git, home, open) = (engine.git.clone(), engine.options.home.clone(), open_decisions(engine));
    let (shared, age) = (engine.clone(), tree_age(engine));
    blocking(move || {
        let mut entries = git.repo(&repo.path).tree(&folder).map_err(failed)?;
        let tree = shared.repos.tree(&repo.id, &repo.path, age);
        let marks = context::marks(&home, &repo, &open, &tree);
        for entry in entries.iter_mut().filter(|entry| entry.dir) {
            entry.rule = marks.get(&entry.path).copied();
        }
        Ok(entries)
    })
    .await
}

pub async fn folder_context(engine: &Shared, id: &RepoId, folder: String) -> Result<FolderContext, Refusal> {
    let repo = engine.place(id)?;
    let (home, open) = (engine.options.home.clone(), open_decisions(engine));
    let (shared, age) = (engine.clone(), tree_age(engine));
    Ok(blocking(move || {
        let tree = shared.repos.tree(&repo.id, &repo.path, age);
        context::folder_context(&home, &repo, &folder, &open, &tree)
    })
    .await)
}

/// How long the engine keeps the tree of a repository.
pub fn tree_age(engine: &Engine) -> std::time::Duration {
    std::time::Duration::from_secs(engine.state().settings.rules.tree_secs.into())
}

fn open_decisions(engine: &Engine) -> Vec<Decision> {
    engine.state().decisions.values().cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_never_leaves_its_repository() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("repo");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.ts"), "a").unwrap();
        std::fs::write(folder.path().join("secret"), "s").unwrap();
        assert!(inside(&root, "src/a.ts").unwrap().ends_with("repo/src/a.ts"));
        assert!(inside(&root, "new/folder/b.ts").unwrap().ends_with("repo/new/folder/b.ts"));
        for path in ["", "../secret", "/etc/passwd", "src/../../secret", ".git/config", "."] {
            assert_eq!(inside(&root, path).unwrap_err().code, RefusalCode::Invalid, "{path}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(folder.path(), root.join("out")).unwrap();
            assert!(inside(&root, "out/secret").is_err());
            assert!(inside(&root, "out/new").is_err());
            std::os::unix::fs::symlink("src/a.ts", root.join("link.ts")).unwrap();
            assert!(inside(&root, "link.ts").unwrap().ends_with("repo/src/a.ts"), "the link stays a link");
        }
    }

    #[test]
    fn the_line_ends_of_a_file_stay() {
        let content = Content::of(b"a\r\nb\r\n");
        assert_eq!(content.text, "a\nb\n");
        assert_eq!(content.bytes("a\nc\n"), b"a\r\nc\r\n");
        assert_eq!(Content::of(b"a\nb").bytes("a\nc"), b"a\nc");
    }

    #[cfg(unix)]
    #[test]
    fn a_write_keeps_the_permissions() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("run.sh");
        std::fs::write(&file, "a").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        replace(&file, b"b").unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o755);
        replace(&folder.path().join("new"), b"b").unwrap();
        assert_eq!(std::fs::metadata(folder.path().join("new")).unwrap().permissions().mode() & 0o777, 0o644);
    }

    #[test]
    fn the_texts_in_memory_have_a_limit() {
        let files = Files::default();
        for number in 0..KEPT + 5 {
            files.keep(&number.to_string(), "text");
        }
        assert_eq!(files.inner().texts.len(), KEPT);
        assert!(files.text("0").is_none() && files.text(&(KEPT + 4).to_string()).is_some());
    }
}
