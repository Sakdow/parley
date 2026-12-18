//! The terminals of this process, by repository. The panel and the drawer show the same ones.

use crate::client::Ask as _;
use protocol::{Command, RepoId, TerminalId};
use ui::prelude::*;

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub id: TerminalId,
    pub repo: RepoId,
    /// The engine has the terminal.
    pub started: bool,
}

#[derive(Default)]
pub struct Sessions {
    list: Vec<Session>,
}

struct Handle(Entity<Sessions>);
impl Global for Handle {}

impl Sessions {
    pub fn global(cx: &mut App) -> Entity<Self> {
        if !cx.has_global::<Handle>() {
            let sessions = cx.new(|_| Self::default());
            cx.set_global(Handle(sessions));
        }
        cx.global::<Handle>().0.clone()
    }

    pub fn of(&self, repo: &RepoId) -> impl Iterator<Item = &Session> {
        self.list.iter().filter(move |session| session.repo == *repo)
    }

    pub fn get(&self, id: &TerminalId) -> Option<&Session> {
        self.list.iter().find(|session| session.id == *id)
    }

    pub fn add(&mut self, repo: RepoId, cx: &mut Context<Self>) -> TerminalId {
        let id = TerminalId::new();
        self.list.push(Session { id: id.clone(), repo, started: false });
        cx.notify();
        id
    }

    /// A new shell at the place of one that ended.
    pub fn replace(&mut self, old: &TerminalId, cx: &mut Context<Self>) -> TerminalId {
        let id = TerminalId::new();
        if let Some(session) = self.list.iter_mut().find(|session| session.id == *old) {
            session.id = id.clone();
            session.started = false;
        }
        cx.notify();
        id
    }

    pub fn start(&mut self, id: &TerminalId, (cols, rows): (u16, u16), cx: &mut Context<Self>) {
        let Some(session) = self.list.iter_mut().find(|session| session.id == *id) else { return };
        session.started = true;
        let (terminal, repo) = (session.id.clone(), session.repo.clone());
        cx.command(Command::OpenTerminal { terminal, repo, cols, rows });
    }

    pub fn close(&mut self, id: &TerminalId, cx: &mut Context<Self>) {
        self.list.retain(|session| session.id != *id);
        cx.command(Command::CloseTerminal { terminal: id.clone() });
        cx.notify();
    }
}
