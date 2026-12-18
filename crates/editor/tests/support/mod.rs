#![allow(dead_code, reason = "each test file uses a part of it")]
#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use editor::{Root, Toolbox, lsp::Event};
use protocol::{Place as At, RepoId};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::TempDir;
use tokio::sync::mpsc::UnboundedReceiver;

pub const LONG: Duration = Duration::from_secs(60);

/// A repository in `app`, next to the private folder of the tools and a folder `bin` that is alone in `PATH`.
pub struct Place {
    folder: TempDir,
    pub root: Root,
}

impl Place {
    pub fn new(files: &[(&str, &str)]) -> Self {
        let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        for name in ["app", "bin", "private"] {
            fs::create_dir_all(folder.path().join(name)).unwrap();
        }
        let place = Self { root: Root::new(RepoId::from("repo_1"), folder.path().join("app")), folder };
        files.iter().for_each(|(name, text)| place.write(name, text));
        place
    }

    pub fn base(&self) -> &Path {
        self.root.path().parent().unwrap()
    }

    pub fn write(&self, name: &str, text: &str) {
        let path = self.root.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.root.path().join(name)).unwrap()
    }

    /// Puts the false tool at `name`, from the folder above the repository.
    pub fn link(&self, name: &str) {
        let path = self.base().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_fake-tool"), path).unwrap();
    }

    pub fn tools(&self) -> Toolbox {
        Toolbox::with_path(self.base().join("private"), self.base().join("bin"))
    }

    pub fn at(&self, path: &str, line: u32, column: u32) -> At {
        At { repo: self.root.repo().clone(), path: path.into(), line, column, text: String::new() }
    }

    /// The place of `word` in a file of the repository.
    pub fn find(&self, path: &str, word: &str) -> At {
        let text = self.read(path);
        let (index, line) = text.lines().enumerate().find(|(_, line)| line.contains(word)).unwrap();
        let column = line[..line.find(word).unwrap()].encode_utf16().count() as u32 + 1;
        self.at(path, index as u32 + 1, column)
    }

    /// What the false servers received.
    pub fn log(&self) -> Vec<Value> {
        let text = fs::read_to_string(self.root.path().join("fake.log")).unwrap_or_default();
        text.lines().filter_map(|line| Some(serde_json::from_str::<Value>(line).ok()?["message"].clone())).collect()
    }

    pub fn received(&self, method: &str) -> Vec<Value> {
        self.log()
            .into_iter()
            .filter(|message| message["method"] == method)
            .map(|message| message["params"].clone())
            .collect()
    }

    pub fn starts(&self) -> Vec<u64> {
        self.log().iter().filter_map(|message| message["start"].as_u64()).collect()
    }
}

pub fn runs(pid: u64) -> bool {
    let state = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    !state.is_empty() && !state.contains(") Z ")
}

pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = std::time::Instant::now();
    while !done() {
        assert!(start.elapsed() < LONG, "this never happened: {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The first event that `pick` wants.
pub async fn event<T>(events: &mut UnboundedReceiver<Event>, mut pick: impl FnMut(Event) -> Option<T>) -> T {
    let search = async {
        loop {
            if let Some(found) = pick(events.recv().await.expect("the events ended")) {
                return found;
            }
        }
    };
    tokio::time::timeout(LONG, search).await.expect("the event never came")
}

pub async fn problems(events: &mut UnboundedReceiver<Event>, wanted: &str) -> Vec<String> {
    event(events, |event| match event {
        Event::Problems { path, problems, .. } if path == wanted => {
            Some(problems.into_iter().map(|problem| problem.text).collect())
        }
        _ => None,
    })
    .await
}

/// A program of this computer, or a message that says why the test does nothing.
pub fn real(name: &str) -> Option<PathBuf> {
    let home = std::env::home_dir().unwrap_or_default();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut folders: Vec<_> = std::env::split_paths(&path).collect();
    folders.extend([home.join(".cargo/bin"), home.join("go/bin"), PathBuf::from("/usr/local/go/bin")]);
    let found = folders.into_iter().map(|folder| folder.join(name)).find(|path| path.exists());
    if found.is_none() {
        println!("skipped: `{name}` is not installed");
    }
    found
}

/// The real tools, with their caches in the target folder and without the settings of the user.
pub fn real_tools(private: &Path) -> Toolbox {
    let cache = |name: &str| Path::new(env!("CARGO_TARGET_TMPDIR")).join("caches").join(name);
    Toolbox::new(private)
        .with_variable("GOCACHE", cache("go-build"))
        .with_variable("GOMODCACHE", cache("go-mod"))
        .with_variable("GOPATH", cache("go"))
        .with_variable("GOFLAGS", "-modcacherw")
        .with_variable("GOTELEMETRY", "off")
        .with_variable("GOENV", "off")
        .with_variable("XDG_CACHE_HOME", cache("xdg"))
        .with_variable("npm_config_cache", cache("npm"))
        .with_variable("npm_config_userconfig", cache("npmrc"))
        .with_variable("PIP_CACHE_DIR", cache("pip"))
        .with_variable("PIP_CONFIG_FILE", "/dev/null")
}
