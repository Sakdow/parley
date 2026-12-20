//! Language servers, tests and debuggers of the Code tab.

use crate::{Shared, blocking, failed, files, memory::Memory, not_found};
use editor::{
    Language, Root, Toolbox,
    debug::{Debugger, Target},
    format,
    lsp::{self, Servers},
    tests,
};
use protocol::*;
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::sync::mpsc::UnboundedReceiver;

/// The files that the language servers keep open.
const OPEN: usize = 20;

pub struct Code {
    pub servers: Servers,
    events: Mutex<Option<UnboundedReceiver<lsp::Event>>>,
    inner: Mutex<Inner>,
    debuggers: tokio::sync::Mutex<HashMap<RepoId, Debugger>>,
}

#[derive(Default)]
struct Inner {
    /// From the newest.
    open: VecDeque<(Root, String)>,
    /// The open files whose text in the window is not the one of the disk.
    edited: HashSet<(Root, String)>,
    breakpoints: HashMap<RepoId, BTreeMap<String, Vec<u32>>>,
    states: HashMap<(RepoId, Language), LanguageState>,
    /// When the user ran a test of a repository.
    tested: HashMap<RepoId, Timestamp>,
}

impl Code {
    pub fn last_test(&self, repo: &RepoId) -> Option<Timestamp> {
        self.inner().tested.get(&repo.base()).copied()
    }

    pub fn new(folder: &Path, env: &[(String, String)], memory: Memory) -> Self {
        let private = folder.join("tools");
        let mut tools = match env.iter().find(|(name, _)| name == "PATH") {
            Some((_, path)) => Toolbox::with_path(private, path),
            None => Toolbox::new(private),
        };
        for (name, value) in env.iter().filter(|(name, _)| name != "PATH") {
            tools = tools.with_variable(name, value);
        }
        let tools = tools.with_groups(Arc::new(move |program| memory.open(program)));
        let (servers, events) = Servers::new(tools);
        Self { servers, events: Mutex::new(Some(events)), inner: Mutex::default(), debuggers: Default::default() }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The window shows this file, so its language server starts.
    pub fn opened(&self, engine: &Shared, repo: &Repo, path: &str, text: &str) {
        let Some(language) = Language::of(path) else { return };
        let known = || self.inner().states.get(&(repo.id.clone(), language)).cloned();
        let before = known();
        self.give(engine, repo, path, text);
        // A window that opens after the start of the server did not hear its state.
        if let Some(state) = before.filter(|state| known().as_ref() == Some(state)) {
            engine.live(Live::Language(LanguageServer {
                repo: repo.id.clone(),
                language: language.name().into(),
                state,
            }));
        }
    }

    fn give(&self, engine: &Shared, repo: &Repo, path: &str, text: &str) {
        let Some(language) = Language::of(path) else { return };
        let root = root_of(repo);
        let closed: Vec<(Root, String)> = {
            let mut inner = self.inner();
            inner.open.retain(|known| (&known.0, known.1.as_str()) != (&root, path));
            inner.open.push_front((root.clone(), path.into()));
            let keep = inner.open.len().min(OPEN);
            let closed: Vec<_> = inner.open.split_off(keep).into();
            inner.edited.remove(&(root.clone(), path.into()));
            inner.edited.retain(|file| !closed.contains(file));
            closed
        };
        for (root, path) in closed {
            self.servers.close(&root, &path);
        }
        // A server starts a program, which needs the tasks of the engine.
        let _tasks = engine.tasks.enter();
        if let Err(lsp::Error::Missing(install)) = self.servers.open(&root, path, text) {
            let state = LanguageState::Missing {
                tool: install.tool,
                command: install.command.join(" "),
                megabytes: install.megabytes,
                private: install.private,
            };
            self.show(engine, &repo.id, language, state);
        }
    }

    /// The window has a text that is not on the disk.
    pub fn edited(&self, engine: &Shared, repo: &Repo, path: &str, text: &str) {
        self.give(engine, repo, path, text);
        self.inner().edited.insert((root_of(repo), path.into()));
    }

    pub fn saved(&self, repo: &Repo, path: &str, text: &str) {
        let root = root_of(repo);
        self.inner().edited.remove(&(root.clone(), path.into()));
        let open = self.inner().open.iter().any(|known| (&known.0, known.1.as_str()) == (&root, path));
        if open {
            let _ = self.servers.change(&root, path, text);
            self.servers.save(&root, path);
        }
    }

    fn show(&self, engine: &Shared, repo: &RepoId, language: Language, state: LanguageState) {
        let old = self.inner().states.insert((repo.clone(), language), state.clone());
        if old.as_ref() != Some(&state) {
            let server = LanguageServer { repo: repo.clone(), language: language.name().into(), state };
            engine.live(Live::Language(server));
        }
    }

    /// Something else than the window changed these files.
    pub async fn files_changed(&self, engine: &Shared, repo: &RepoId, folder: &Path, paths: &[String]) {
        let root = Root::new(repo.clone(), folder);
        let open: Vec<String> = {
            let inner = self.inner();
            let of_root = inner.open.iter().filter(|file| file.0 == root && !inner.edited.contains(*file));
            of_root.map(|(_, path)| path.clone()).filter(|path| paths.contains(path)).collect()
        };
        if !open.is_empty() {
            let (engine, root) = (engine.clone(), root.clone());
            blocking(move || {
                let _tasks = engine.tasks.enter();
                for path in open {
                    match std::fs::read_to_string(root.path().join(&path)) {
                        Ok(text) => drop(engine.code.servers.change(&root, &path, &text)),
                        Err(_) => engine.code.servers.close(&root, &path),
                    }
                }
            })
            .await;
        }
        let paths: Vec<PathBuf> =
            paths.iter().filter(|path| !path.is_empty()).map(|path| root.path().join(path)).collect();
        self.servers.files_changed(&root, paths).await;
    }

    /// The folder is closed, or it goes away.
    pub async fn leave(&self, repo: &RepoId, folder: &Path) {
        let root = Root::new(repo.clone(), folder);
        {
            let mut inner = self.inner();
            inner.open.retain(|(known, _)| *known != root);
            inner.edited.retain(|(known, _)| *known != root);
            inner.states.retain(|(known, _), _| known != repo);
            inner.breakpoints.remove(repo);
        }
        self.servers.stop(&root).await;
        if let Some(debugger) = self.debuggers.lock().await.remove(repo) {
            debugger.stop().await;
        }
    }

    pub async fn stop(&self) {
        let debuggers: Vec<Debugger> = self.debuggers.lock().await.drain().map(|(_, debugger)| debugger).collect();
        for debugger in debuggers {
            debugger.stop().await;
        }
        self.servers.stop_all().await;
    }
}

pub(crate) fn root_of(repo: &Repo) -> Root {
    Root::new(repo.id.clone(), &repo.path)
}

fn root(engine: &Shared, id: &RepoId) -> Result<Root, Refusal> {
    engine.place(id).map(|repo| root_of(&repo))
}

/// Gives the events of the language servers to the windows.
pub async fn run(engine: Shared) {
    let events = engine.code.events.lock().unwrap_or_else(PoisonError::into_inner).take();
    let Some(mut events) = events else { return };
    while let Some(event) = events.recv().await {
        match event {
            lsp::Event::Problems { root, path, problems } => {
                engine.live(Live::Problems { repo: root.repo().clone(), path, problems });
            }
            lsp::Event::State { root, server, state } => {
                let state = match state {
                    lsp::State::Starting => LanguageState::Starting,
                    lsp::State::Loading => LanguageState::Loading { detail: String::new(), percent: None },
                    lsp::State::Ready { warning } => LanguageState::Ready { warning },
                    lsp::State::Stopped => LanguageState::Stopped,
                    lsp::State::Crashed { restarts: true, .. } => LanguageState::Starting,
                    lsp::State::Crashed { reason, .. } => LanguageState::Crashed { reason },
                };
                engine.code.show(&engine, root.repo(), server.language(), state);
            }
            lsp::Event::Progress { root, server, title, detail, percent, done } => {
                let detail = [title, detail].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
                let state = if done {
                    LanguageState::Ready { warning: None }
                } else {
                    LanguageState::Loading { detail, percent }
                };
                engine.code.show(&engine, root.repo(), server.language(), state);
            }
        }
    }
}

fn refused(error: lsp::Error) -> Refusal {
    let code = match &error {
        lsp::Error::Missing(_) | lsp::Error::NoLanguage(_) => RefusalCode::NotConfigured,
        lsp::Error::NotReady(_) => RefusalCode::WrongState,
        _ => RefusalCode::Failed,
    };
    Refusal::new(code, error.to_string())
}

pub async fn hover(engine: &Shared, at: Place, text: Option<String>) -> Result<Option<HoverCard>, Refusal> {
    let root = root(engine, &at.repo)?;
    engine.code.servers.hover(&root, &at, text.as_deref()).await.map_err(refused)
}

/// Gives the text of an open file to its language server. `None` gives the text of the disk.
pub async fn edit(engine: &Shared, id: &RepoId, path: String, text: Option<String>) -> Result<(), Refusal> {
    let repo = engine.place(id)?;
    let engine = engine.clone();
    blocking(move || {
        let file = files::inside(&repo.path, &path)?;
        match text {
            Some(text) => engine.code.edited(&engine, &repo, &path, &text),
            None => {
                let text = std::fs::read_to_string(file).map_err(failed)?;
                engine.code.opened(&engine, &repo, &path, &text);
            }
        }
        Ok(())
    })
    .await
}

pub async fn definition(engine: &Shared, at: Place, text: Option<String>) -> Result<Vec<Place>, Refusal> {
    let root = root(engine, &at.repo)?;
    let places = engine.code.servers.definition(&root, &at, text.as_deref()).await.map_err(refused)?;
    engine.files.allow(&places);
    Ok(places)
}

pub async fn references(engine: &Shared, at: Place, text: Option<String>) -> Result<Vec<Place>, Refusal> {
    let root = root(engine, &at.repo)?;
    let places = engine.code.servers.references(&root, &at, text.as_deref()).await.map_err(refused)?;
    engine.files.allow(&places);
    Ok(places)
}

pub async fn complete(engine: &Shared, at: Place, text: String) -> Result<Vec<Completion>, Refusal> {
    let root = root(engine, &at.repo)?;
    engine.code.servers.complete(&root, &at, &text).await.map_err(refused)
}

pub async fn fixes(engine: &Shared, problem: Problem, text: Option<String>) -> Result<Vec<Fix>, Refusal> {
    let root = root(engine, &problem.place.repo)?;
    engine.code.servers.fixes(&root, &problem, text.as_deref()).await.map_err(refused)
}

pub async fn rename(engine: &Shared, at: Place, name: String, text: Option<String>) -> Result<Vec<TextEdit>, Refusal> {
    let root = root(engine, &at.repo)?;
    engine.code.servers.rename(&root, &at, &name, text.as_deref()).await.map_err(refused)
}

pub async fn format(engine: &Shared, repo: &RepoId, path: String, text: String) -> Result<Vec<TextEdit>, Refusal> {
    let root = root(engine, repo)?;
    let options = format::Options { eslint: true, commands: engine.state().settings.code.formatters.clone() };
    let formatted = format::format(&engine.code.servers, &root, &path, &text, &options).await.map_err(failed)?;
    Ok(formatted.map(|formatted| formatted.edits).unwrap_or_default())
}

pub async fn tests_of(engine: &Shared, repo: &RepoId, path: String) -> Result<Vec<TestCase>, Refusal> {
    let root = root(engine, repo)?;
    blocking(move || {
        let text = std::fs::read_to_string(files::inside(root.path(), &path)?).map_err(failed)?;
        Ok(tests::discover(&root, &path, &text))
    })
    .await
}

/// Answers when the test starts. The windows follow its state.
pub fn run_test(engine: &Shared, repo: &RepoId, test: TestCase) -> Result<(), Refusal> {
    engine.place(repo)?;
    engine.code.inner().tested.insert(repo.base(), Timestamp::now());
    let limit = Duration::from_secs(u64::from(engine.state().settings.code.test_limit_mins) * 60);
    let mut running = tests::run(engine.code.servers.tools(), repo, &test, limit);
    let (engine, repo) = (engine.clone(), repo.clone());
    tokio::spawn(async move {
        while let Some(state) = running.next().await {
            let (path, line) = (test.path.clone(), test.line);
            engine.live(Live::Test { repo: repo.clone(), path, line, state });
        }
    });
    Ok(())
}

/// Installs the language server. If it is there, starts it again, also after too many crashes.
pub async fn install(engine: &Shared, repo: &RepoId, language: &str) -> Result<(), Refusal> {
    let all = [Language::TypeScript, Language::Python, Language::Go, Language::Rust];
    let language = all.into_iter().find(|known| known.name() == language);
    let language = language.ok_or_else(|| not_found("the app does not know this language"))?;
    let root = root(engine, repo)?;
    if engine.code.servers.missing(&root, language).is_none() {
        engine.code.show(engine, repo, language, LanguageState::Starting);
        engine.code.servers.restart(&root, language).await;
        return Ok(());
    }
    let before = engine.code.inner().states.get(&(repo.clone(), language)).cloned();
    engine.code.show(engine, repo, language, LanguageState::Installing);
    match engine.code.servers.install(language).await {
        Ok(()) => {
            engine.code.show(engine, repo, language, LanguageState::Starting);
            Ok(())
        }
        Err(error) => {
            engine.code.show(engine, repo, language, before.unwrap_or(LanguageState::Stopped));
            Err(failed(error))
        }
    }
}

pub async fn debug(engine: &Shared, repo: &RepoId, action: DebugAction) -> Result<(), Refusal> {
    let mut debuggers = engine.code.debuggers.lock().await;
    match action {
        DebugAction::Start { test, program } => {
            let target = match (test, program) {
                (Some(test), _) => Target::Test(test),
                (None, Some(program)) => Target::Program(program),
                (None, None) => return Err(Refusal::new(RefusalCode::Invalid, "choose a test or a file to debug")),
            };
            if let Some(old) = debuggers.remove(repo) {
                old.stop().await;
            }
            let root = root(engine, repo)?;
            let breakpoints = engine.code.inner().breakpoints.get(repo).cloned().unwrap_or_default();
            let (debugger, mut states) =
                Debugger::start(engine.code.servers.tools(), &root, &target, &breakpoints).await.map_err(failed)?;
            debuggers.insert(repo.clone(), debugger);
            let (engine, repo) = (engine.clone(), repo.clone());
            tokio::spawn(async move {
                let mut last = DebugState::default();
                while let Some(state) = states.recv().await {
                    last = state.clone();
                    engine.live(Live::Debug { repo: repo.clone(), state });
                }
                // The program ended. Its output stays on the screen.
                let state = DebugState { output: last.output, ..DebugState::default() };
                engine.live(Live::Debug { repo, state });
            });
            return Ok(());
        }
        DebugAction::Breakpoints { path, lines } => {
            if let Some(debugger) = debuggers.get(repo) {
                debugger.breakpoints(&path, lines.clone());
            }
            let mut inner = engine.code.inner();
            let known = inner.breakpoints.entry(repo.clone()).or_default();
            if lines.is_empty() {
                known.remove(&path);
            } else {
                known.insert(path, lines);
            }
            return Ok(());
        }
        DebugAction::Stop => {
            if let Some(debugger) = debuggers.remove(repo) {
                debugger.stop().await;
            }
            return Ok(());
        }
        _ => {}
    }
    let debugger = debuggers.get(repo).ok_or_else(|| Refusal::new(RefusalCode::WrongState, "no program runs"))?;
    match action {
        DebugAction::Continue => debugger.resume(),
        DebugAction::StepOver => debugger.step_over(),
        DebugAction::StepIn => debugger.step_in(),
        DebugAction::StepOut => debugger.step_out(),
        DebugAction::Pause => debugger.pause(),
        DebugAction::Expand { variable } => drop(debugger.expand(variable).await.map_err(failed)?),
        DebugAction::Start { .. } | DebugAction::Breakpoints { .. } | DebugAction::Stop => {}
    }
    Ok(())
}
