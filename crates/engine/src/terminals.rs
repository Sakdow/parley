//! The shells of the Terminal drawer. They belong to the engine, so a server that runs in one survives its window.

use crate::{Engine, Shared, failed, not_found};
use protocol::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
};
use terminal::{Event, Options, Shell, Terminal};

#[derive(Default)]
pub struct Terminals(Mutex<HashMap<TerminalId, Known>>);

#[derive(Clone)]
struct Known {
    terminal: Arc<Terminal>,
    repo: RepoId,
    opened_at: Timestamp,
    /// The exit code of the shell, after its end.
    end: Arc<OnceLock<Option<i32>>>,
}

impl Terminals {
    fn all(&self) -> MutexGuard<'_, HashMap<TerminalId, Known>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self, id: &TerminalId) -> Result<Arc<Terminal>, Refusal> {
        let known = self.all().get(id).map(|known| known.terminal.clone());
        known.ok_or_else(|| not_found("this terminal is closed"))
    }

    pub fn list(&self) -> Vec<OpenTerminal> {
        let all: Vec<_> = self.all().iter().map(|(id, known)| (id.clone(), known.clone())).collect();
        let describe = |(terminal, known): (TerminalId, Known)| {
            let TerminalFrame { title, cols, rows, .. } = known.terminal.full_frame();
            let (repo, opened_at, end) = (known.repo, known.opened_at, known.end.get());
            let (ended, code) = (end.is_some(), end.copied().flatten());
            OpenTerminal { terminal, repo, title, cols, rows, opened_at, ended, code }
        };
        let mut list: Vec<OpenTerminal> = all.into_iter().map(describe).collect();
        list.sort_by(|a, b| (a.opened_at, &a.terminal).cmp(&(b.opened_at, &b.terminal)));
        list
    }

    /// `None` if the command is not about a terminal.
    pub fn command(&self, engine: &Shared, command: &Command) -> Option<Result<(), Refusal>> {
        Some(match command {
            Command::OpenTerminal { terminal, repo, cols, rows } => self.open(engine, terminal, repo, *cols, *rows),
            Command::TypeTerminal { terminal, bytes } => self.get(terminal).map(|t| t.type_bytes(bytes.clone())),
            Command::ResizeTerminal { terminal, cols, rows } => self.get(terminal).map(|t| t.resize(*cols, *rows)),
            Command::ScrollTerminal { terminal, lines } => self.get(terminal).map(|t| t.scroll(*lines)),
            Command::CloseTerminal { terminal } => {
                let closed = self.all().remove(terminal);
                // The end of a shell can take two seconds.
                engine.tasks.spawn_blocking(move || drop(closed));
                Ok(())
            }
            _ => return None,
        })
    }

    /// A second call with the same identifier shows the shell that runs.
    fn open(&self, engine: &Shared, id: &TerminalId, repo: &RepoId, cols: u16, rows: u16) -> Result<(), Refusal> {
        if let Ok(terminal) = self.get(id) {
            terminal.resize(cols, rows);
            engine.live(Live::Terminal { terminal: id.clone(), frame: terminal.full_frame() });
            return Ok(());
        }
        let code = engine.state().settings.code.clone();
        if self.all().len() >= code.terminals as usize {
            let detail = format!("{} terminals are open. Close one", code.terminals);
            return Err(Refusal::new(RefusalCode::WrongState, detail));
        }
        let cwd = engine.place(repo)?.path;
        let (env, history) = (engine.options.env.clone(), code.scrollback as usize);
        let shell = code.shell.map(|path| Shell { program: path.display().to_string(), args: Vec::new() });
        let group = engine.memory.open(Heavy::Terminal { terminal: id.clone() });
        let options = Options { cwd, shell, env, cols, rows, history, group };
        let (shared, terminal) = (Arc::downgrade(engine), id.clone());
        let (opened_at, end) = (Timestamp::now(), Arc::<OnceLock<_>>::default());
        let told = end.clone();
        let on_event = move |event| {
            let Some(engine) = shared.upgrade() else { return };
            match event {
                Event::Frame(frame) => engine.live(Live::Terminal { terminal: terminal.clone(), frame }),
                Event::Exited(code) => {
                    let _ = told.set(code);
                    engine.live(Live::TerminalClosed { terminal: terminal.clone(), code });
                }
                Event::Title(_) | Event::Bell | Event::Clipboard(_) => {}
            }
        };
        let terminal = Arc::new(Terminal::open(options, on_event).map_err(failed)?);
        self.all().insert(id.clone(), Known { terminal, repo: repo.clone(), opened_at, end });
        Ok(())
    }

    pub fn frame(&self, id: &TerminalId) -> Result<TerminalFrame, Refusal> {
        Ok(self.get(id)?.full_frame())
    }

    pub fn text(&self, id: &TerminalId, from: (u16, i32), to: (u16, i32)) -> Result<String, Refusal> {
        Ok(self.get(id)?.selection_text(from, to))
    }

    pub fn count(&self) -> usize {
        self.all().len()
    }

    /// Stops all the shells. It blocks for some seconds at most.
    pub fn close_all(&self) {
        let all: Vec<_> = self.all().drain().collect();
        std::thread::scope(|scope| {
            for (_, terminal) in all {
                scope.spawn(move || drop(terminal));
            }
        });
    }
}

/// A drop of the engine stops its shells.
impl Drop for Engine {
    fn drop(&mut self) {
        self.terminals.close_all();
    }
}
