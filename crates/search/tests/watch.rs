#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod common;

use common::{Folder, no_git};
use search::{Event, FileIndex, WatchOptions, Watcher};
use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(20);
const QUIET: Duration = Duration::from_millis(400);

struct Watch {
    watcher: Watcher,
    events: Receiver<Event>,
}

/// All the events until the expected ones came and then nothing more for some time.
#[derive(Debug, Default)]
struct Seen {
    paths: BTreeSet<String>,
    git: bool,
    events: usize,
}

impl Watch {
    fn new(options: WatchOptions, folders: &[(&str, &Folder)]) -> Self {
        let (send, events) = channel();
        let watcher = Watcher::with_options(options, move |event| drop(send.send(event))).unwrap();
        for (id, folder) in folders {
            watcher.add((*id).into(), folder.path()).unwrap();
        }
        Self { watcher, events }
    }

    fn until(&self, repo: &str, done: impl Fn(&Seen) -> bool) -> Seen {
        let (mut seen, limit) = (Seen::default(), Instant::now() + PATIENCE);
        while !done(&seen) {
            let event = self.events.recv_timeout(limit.saturating_duration_since(Instant::now()));
            let Ok(event) = event else { panic!("the expected event did not come: {seen:?}") };
            self.add(&mut seen, repo, event);
        }
        while let Ok(event) = self.events.recv_timeout(QUIET) {
            self.add(&mut seen, repo, event);
        }
        seen
    }

    fn add(&self, seen: &mut Seen, repo: &str, event: Event) {
        if event.repo.as_str() == repo {
            seen.paths.extend(event.paths);
            seen.git |= event.git;
            seen.events += 1;
        }
    }

    fn until_paths(&self, repo: &str, paths: &[&str]) -> Seen {
        self.until(repo, |seen| paths.iter().all(|path| seen.paths.contains(*path)))
    }

    fn assert_quiet(&self) {
        assert_eq!(self.events.recv_timeout(QUIET).ok(), None);
    }
}

fn list(paths: &BTreeSet<String>) -> Vec<&str> {
    paths.iter().map(String::as_str).collect()
}

#[test]
fn a_batch_has_the_changes_without_the_ignored_files() {
    let folder =
        Folder::new(&[(".gitignore", "target/\n*.log\n"), ("src/a.rs", ""), ("src/b.rs", ""), ("target/x", "")]);
    // A long batch, so that the 50 writes fit in it on a busy computer.
    let options = WatchOptions { batch: Duration::from_secs(1), ..WatchOptions::default() };
    let watch = Watch::new(options, &[("r", &folder)]);
    folder.write("target/y", "");
    folder.write("src/a.log", "");
    std::fs::read_to_string(folder.path().join("src/a.rs")).unwrap();
    watch.assert_quiet();

    for number in 0..50 {
        folder.write("src/a.rs", format!("{number}"));
    }
    std::fs::remove_file(folder.path().join("src/b.rs")).unwrap();
    folder.write("src/c.rs", "");
    let seen = watch.until_paths("r", &["src/a.rs", "src/b.rs", "src/c.rs"]);
    assert_eq!(list(&seen.paths), ["src/a.rs", "src/b.rs", "src/c.rs"]);
    // Without batches, each of the 52 changes is an event. On a busy computer, the writes can take a few batches.
    assert!(!seen.git && seen.events <= 5, "{seen:?}");
}

#[test]
fn new_moved_and_deleted_folders() {
    let folder = Folder::new(&[(".gitignore", "target/\n"), ("a/b/c.rs", "")]);
    let watch = Watch::new(WatchOptions::default(), &[("r", &folder)]);
    folder.write("new/deep/x.rs", "");
    folder.write("new/target/x.rs", "");
    watch.until("r", |seen| seen.paths.contains("new"));
    folder.write("new/deep/y.rs", "");
    folder.write("new/target/y.rs", "");
    assert_eq!(list(&watch.until_paths("r", &["new/deep/y.rs"]).paths), ["new/deep/y.rs"]);

    std::fs::rename(folder.path().join("a"), folder.path().join("moved")).unwrap();
    watch.until_paths("r", &["a", "moved"]);
    folder.write("moved/b/c.rs", "new text");
    assert_eq!(list(&watch.until_paths("r", &["moved/b/c.rs"]).paths), ["moved/b/c.rs"]);

    std::fs::remove_dir_all(folder.path().join("moved")).unwrap();
    folder.write("moved/b/c.rs", "back");
    watch.until_paths("r", &["moved"]);
    folder.write("moved/b/c.rs", "still watched");
    watch.until_paths("r", &["moved/b/c.rs"]);
}

#[test]
fn new_ignore_rules_apply_immediately() {
    let folder = Folder::new(&[("out/a", ""), (".gitignore", "cache\n"), ("cache/a", "")]);
    let watch = Watch::new(WatchOptions::default(), &[("r", &folder)]);
    folder.write(".gitignore", "out\n");
    assert_eq!(list(&watch.until_paths("r", &[".gitignore"]).paths), [".gitignore"]);
    folder.write("out/b", "");
    watch.assert_quiet();
    folder.write("cache/b", "");
    assert_eq!(list(&watch.until_paths("r", &["cache/b"]).paths), ["cache/b"]);
}

#[test]
fn git_commands_change_the_status() {
    if no_git() {
        return;
    }
    let folder = Folder::new(&[("a", "1")]);
    folder.git(&["init", "-q"]);
    folder.git(&["add", "."]);
    folder.git(&["commit", "-qm", "one"]);
    let watch = Watch::new(WatchOptions::default(), &[("r", &folder)]);
    let only_git = |watch: &Watch| {
        let seen = watch.until("r", |seen| seen.git);
        assert!(seen.paths.is_empty(), "{seen:?}");
    };

    folder.git(&["branch", "feature/one"]);
    only_git(&watch);
    folder.git(&["branch", "feature/two"]);
    only_git(&watch);
    folder.git(&["switch", "-q", "feature/two"]);
    only_git(&watch);
    folder.git(&["commit", "-q", "--allow-empty", "-m", "two"]);
    only_git(&watch);
    folder.git(&["update-ref", "refs/checkpoints/1", "HEAD"]);
    folder.git(&["--no-optional-locks", "status"]);
    watch.assert_quiet();
}

#[test]
fn a_branch_switch_with_many_files_is_a_few_events() {
    if no_git() {
        return;
    }
    let folder = Folder::new(&[("base", "")]);
    folder.git(&["init", "-q"]);
    folder.git(&["add", "."]);
    folder.git(&["commit", "-qm", "base"]);
    folder.git(&["switch", "-qc", "many"]);
    for number in 0..5_000 {
        folder.write(&format!("src/{:02}/{:02}/{number}.rs", number % 10, number % 100), "text");
    }
    folder.git(&["add", "."]);
    folder.git(&["commit", "-qm", "many"]);
    let mut index = FileIndex::read("r".into(), folder.path()).unwrap();
    let watch = Watch::new(WatchOptions::default(), &[("r", &folder)]);

    for (branch, files) in [("main", 1), ("many", 5_001)] {
        let start = Instant::now();
        folder.git(&["switch", "-q", branch]);
        let command = start.elapsed();
        let seen = watch.until("r", |seen| seen.git && !seen.paths.is_empty());
        println!("switch to {branch} in {command:?}: {} events, {} paths", seen.events, seen.paths.len());
        assert!(seen.events <= 4 + command.as_millis() as usize / 100, "{}", seen.events);
        index.update(&seen.paths.into_iter().collect::<Vec<_>>());
        assert_eq!(index.len(), files, "the index follows the events");
    }
}

#[test]
fn an_install_in_an_ignored_folder_gives_no_event() {
    let folder = Folder::new(&[(".gitignore", "node_modules\n"), ("package.json", "")]);
    let watch = Watch::new(WatchOptions::default(), &[("r", &folder)]);
    for number in 0..3_000 {
        folder.write(&format!("node_modules/p{}/lib/{number}.js", number % 300), "");
    }
    watch.assert_quiet();
}

#[test]
fn a_burst_of_new_files_keeps_the_number_of_paths_small() {
    let folder = Folder::new(&[("a", "")]);
    let mut index = FileIndex::read("r".into(), folder.path()).unwrap();
    let options = WatchOptions { batch: Duration::from_millis(500), ..Default::default() };
    let watch = Watch::new(options, &[("r", &folder)]);
    for number in 0..4_000 {
        folder.write(&format!("gen/{}/{number}", number % 7), "");
    }
    let limit = Instant::now() + PATIENCE;
    while index.len() < 4_001 {
        let event = watch.events.recv_timeout(limit.saturating_duration_since(Instant::now())).unwrap();
        assert!(event.paths.len() <= 1_000, "{}", event.paths.len());
        index.update(&event.paths);
    }
}

#[test]
fn a_submodule_and_a_worktree_have_their_own_events() {
    if no_git() {
        return;
    }
    let top = Folder::new(&[("main/a", ""), ("lib/b", "")]);
    for repo in ["main", "lib"] {
        top.git(&["-C", repo, "init", "-q"]);
        top.git(&["-C", repo, "add", "."]);
        top.git(&["-C", repo, "commit", "-qm", "one"]);
    }
    top.git(&["-C", "main", "-c", "protocol.file.allow=always", "submodule", "--quiet", "add", "../lib", "sub"]);
    top.git(&["-C", "main", "worktree", "add", "-q", "../side"]);

    let (send, events) = channel();
    let watcher = Watcher::new(move |event| drop(send.send(event))).unwrap();
    for (id, path) in [("main", "main"), ("sub", "main/sub"), ("side", "side")] {
        watcher.add(id.into(), &top.path().join(path)).unwrap();
    }
    let watch = Watch { watcher, events };
    let next = || {
        let mut all: Vec<Event> = vec![watch.events.recv_timeout(PATIENCE).unwrap()];
        all.extend(std::iter::from_fn(|| watch.events.recv_timeout(QUIET).ok()));
        let mut all: Vec<_> = all.into_iter().map(|e| (e.repo.to_string(), e.paths.join(" "), e.git)).collect();
        all.sort();
        all.dedup();
        all
    };
    let event = |repo: &str, paths: &str, git| (repo.to_owned(), paths.to_owned(), git);

    top.write("main/sub/b", "new");
    assert_eq!(next(), [event("sub", "b", false)]);
    top.git(&["-C", "main/sub", "add", "b"]);
    assert_eq!(next(), [event("sub", "", true)]);
    top.git(&["-C", "side", "commit", "-q", "--allow-empty", "-m", "two"]);
    assert_eq!(next(), [event("main", "", true), event("side", "", true)], "the branches are common");

    watch.watcher.remove(&"side".into());
    top.git(&["-C", "main", "branch", "other"]);
    assert_eq!(next(), [event("main", "", true)], "the references are still watched");
}

#[test]
fn a_repository_over_the_limit_is_polled() {
    let files = [(".gitignore", "out\n"), ("a/b/c/x", ""), ("d/y", ""), ("out/z", ""), (".git/HEAD", "ref: a")];
    let (large, small) = (Folder::new(&files), Folder::new(&[("x", "")]));
    let options = WatchOptions { folders: 3, poll: Duration::from_millis(50), ..Default::default() };
    let watch = Watch::new(options, &[("large", &large), ("small", &small)]);
    assert_eq!(watch.watcher.polled(), ["large".into()], "the others keep their watches");

    large.write("out/new", "");
    watch.assert_quiet();
    large.write("a/b/c/x", "longer");
    large.write("d/new/file", "");
    std::fs::remove_file(large.path().join("d/y")).unwrap();
    let seen = watch.until_paths("large", &["a/b/c/x", "d/new/file", "d/y"]);
    assert_eq!((seen.paths.len(), seen.git), (3, false));
    large.write(".git/HEAD", "ref: longer");
    assert!(watch.until("large", |seen| seen.git).paths.is_empty());
    small.write("x", "new");
    watch.until_paths("small", &["x"]);
}

#[test]
fn a_removed_repository_is_silent() {
    let folder = Folder::new(&[("a", "")]);
    let watch = Watch::new(WatchOptions::default(), &[("r", &folder)]);
    watch.watcher.remove(&"r".into());
    assert!(watch.watcher.polled().is_empty());
    folder.write("a", "new");
    watch.assert_quiet();
    watch.watcher.add("r".into(), folder.path()).unwrap();
    folder.write("a", "newer");
    watch.until_paths("r", &["a"]);
}

#[test]
fn duration_of_the_start_with_5_000_folders() {
    let folder = Folder::new(&[]);
    for number in 0..5_000 {
        folder.write(&format!("{}/{}/{number}/x", number % 10, number % 100), "");
    }
    let watch = Watch::new(WatchOptions::default(), &[]);
    let start = Instant::now();
    watch.watcher.add("r".into(), folder.path()).unwrap();
    println!("watch 5 110 folders: {:?}", start.elapsed());
    folder.write("9/99/4999/x", "new");
    watch.until_paths("r", &["9/99/4999/x"]);
}
