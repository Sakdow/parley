//! What the user changes in the tree: a new file, a new folder, a new name, the trash.

use super::{Explorer, Key, Stop, Wish};
use crate::{
    client::Ask as _,
    panel::code::tree::{moved, parent, parents},
    shell::NOTICE,
    words,
};
use gpui_kit::{
    AsyncApp,
    component::input::{InputEvent, InputState},
};
use protocol::{Command, Query, Refusal, RefusalCode, RepoId};
use ui::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Making {
    File,
    Folder,
    Name,
}

/// The field under a row, with the name that the user writes.
pub(super) struct Naming {
    /// The row that holds the field.
    pub(super) stop: Stop,
    making: Making,
    /// Where the entry goes.
    folder: Key,
    pub(super) field: Entity<InputState>,
    refusal: Option<SharedString>,
    is_running: bool,
    work: Task<()>,
    _events: Subscription,
}

impl Naming {
    /// What the field does, or why the last name does not work.
    pub(super) fn note(&self, root: &str) -> (bool, SharedString) {
        if let Some(refusal) = &self.refusal {
            return (true, refusal.clone());
        }
        let folder = if self.folder.1.is_empty() { root } else { &self.folder.1 };
        let note = match self.making {
            Making::File => format!("New file in {folder}"),
            Making::Folder => format!("New folder in {folder}"),
            Making::Name => format!("Enter renames {}", words::file_name(&self.stop.key().1)),
        };
        (false, note.into())
    }

    pub(super) fn is_running(&self) -> bool {
        self.is_running
    }
}

/// An entry that went to the trash.
pub(super) struct Notice {
    pub(super) text: SharedString,
    key: Key,
}

/// The trash of macOS does not say where a file comes from, so only the Finder puts it back.
pub(super) const TAKES_BACK: bool = cfg!(not(target_os = "macos"));

/// The name without its end, so the user keeps the type of the file.
fn stem(name: &str) -> usize {
    name.rfind('.').filter(|at| *at > 0).unwrap_or(name.len())
}

fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.into() } else { format!("{folder}/{name}") }
}

fn is_name(path: &str) -> bool {
    let mut parts = path.split('/');
    path.split('/').next() != Some(".git") && parts.all(|part| !matches!(part, "" | "." | ".."))
}

const TAKEN: &str = "Name already taken";
const WRONG: &str = "Invalid name";

fn reason(refusal: &Refusal) -> SharedString {
    match refusal.code {
        RefusalCode::WrongState => TAKEN.into(),
        RefusalCode::Invalid => WRONG.into(),
        _ => {
            let (advice, detail) = words::refusal(refusal);
            words::join([advice.to_string(), detail]).into()
        }
    }
}

/// The engine merges a text with the file that it finds, so a file that exists is not a new one.
async fn create_file(repo: RepoId, path: String, cx: &mut AsyncApp) -> Result<(), Refusal> {
    let known = cx.update(|cx| cx.ask(Query::File { repo: repo.clone(), path: path.clone(), rev: None }));
    match known.await {
        Err(refusal) if refusal.code == RefusalCode::NotFound => {}
        Ok(_) | Err(Refusal { code: RefusalCode::TooLarge, .. }) => {
            return Err(Refusal::new(RefusalCode::WrongState, String::new()));
        }
        Err(refusal) => return Err(refusal),
    }
    let write = Command::WriteFile { repo, path, text: String::new(), base: String::new() };
    cx.update(|cx| cx.attempt(write)).await
}

impl Explorer {
    /// Opens the field under a row. A new entry goes in the folder of the row.
    pub(super) fn name(&mut self, stop: Stop, making: Making, window: &mut Window, cx: &mut Context<Self>) {
        let (repo, path) = stop.key().clone();
        let is_folder = self.is_folder(&stop);
        if making == Making::Name && path.is_empty() {
            return;
        }
        let folder = if is_folder && making != Making::Name { path.clone() } else { parent(&path).to_string() };
        let old = if making == Making::Name { words::file_name(&path).to_string() } else { String::new() };
        if is_folder && making != Making::Name {
            self.open(&(repo.clone(), folder.clone()), cx);
            self.build(cx);
        }
        let field = cx.new(|cx| {
            let mut field = InputState::new(window, cx);
            let chosen = if is_folder { old.len() } else { stem(&old) };
            field.set_value(old, window, cx);
            field.set_selected_range(0..chosen, cx);
            field
        });
        field.update(cx, |field, cx| field.focus(window, cx));
        let events = cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.send_name(window, cx),
            InputEvent::Change => {
                if let Some(naming) = &mut this.naming {
                    naming.refusal = None;
                    cx.notify();
                }
            }
            InputEvent::Blur if this.naming.as_ref().is_some_and(|naming| !naming.is_running) => {
                this.naming = None;
                cx.notify();
            }
            _ => {}
        });
        self.menu = None;
        self.cursor = Some(stop.clone());
        self.naming = Some(Naming {
            stop,
            making,
            folder: (repo, folder),
            field,
            refusal: None,
            is_running: false,
            work: Task::ready(()),
            _events: events,
        });
        cx.notify();
    }

    fn send_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = &mut self.naming else { return };
        if naming.is_running {
            return;
        }
        let making = naming.making;
        let name = naming.field.read(cx).value().trim().to_string();
        let (repo, folder) = naming.folder.clone();
        let (path, old) = (join(&folder, &name), naming.stop.key().1.clone());
        if making == Making::Name && path == old {
            return self.cancel_name(window, cx);
        }
        let is_same = making == Making::Name && path.eq_ignore_ascii_case(&old);
        let taken = !is_same && self.tree.has(&(repo.clone(), parent(&path).to_string()), words::file_name(&path));
        let wrong = match () {
            () if name.is_empty() => Some("Name required"),
            () if !is_name(&path) => Some(WRONG),
            () if taken => Some(TAKEN),
            () => None,
        };
        if let Some(wrong) = wrong {
            naming.refusal = Some(wrong.into());
            return cx.notify();
        }
        naming.is_running = true;
        naming.work = cx.spawn_in(window, async move |this, cx| {
            let done = match making {
                Making::File => create_file(repo, path.clone(), cx).await,
                Making::Folder | Making::Name => {
                    let command = match making {
                        Making::Name => Command::MoveEntry { repo, from: old, to: path.clone() },
                        _ => Command::CreateFolder { repo, path: path.clone() },
                    };
                    let Ok(done) = cx.update(|_, cx| cx.attempt(command)) else { return };
                    done.await
                }
            };
            let _ = this.update_in(cx, |this, window, cx| this.named(done, path, window, cx));
        });
        cx.notify();
    }

    fn named(&mut self, done: Result<(), Refusal>, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut naming) = self.naming.take() else { return };
        if let Err(refusal) = done {
            naming.is_running = false;
            naming.refusal = Some(reason(&refusal));
            naming.field.update(cx, |field, cx| field.focus(window, cx));
            self.naming = Some(naming);
            return cx.notify();
        }
        self.focus.focus(window, cx);
        let repo = naming.folder.0.clone();
        match naming.making {
            Making::File => cx.emit(Wish::File { repo, path, at: None }),
            Making::Folder => self.seek((repo, path), cx),
            Making::Name => {
                let from = naming.stop.key().1.clone();
                for key in self.tree.rename(&repo, &from, &path) {
                    self.ask(key, cx);
                }
                self.seek((repo.clone(), path.clone()), cx);
                cx.emit(Wish::Moved { repo, from, to: path });
            }
        }
        self.search_again(cx);
        cx.notify();
    }

    pub(super) fn cancel_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.naming = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Puts the cursor on an entry that the tree does not have yet.
    fn seek(&mut self, key: Key, cx: &mut Context<Self>) {
        for folder in parents(&key.1) {
            self.open(&(key.0.clone(), folder), cx);
        }
        self.build(cx);
        self.cursor = Some(Stop::Node(key.clone()));
        self.sought = Some(key);
        self.scroll_to_sought();
    }

    /// Moves an entry to the trash of the system. The notice takes it back.
    pub(super) fn remove(&mut self, stop: &Stop, window: &mut Window, cx: &mut Context<Self>) {
        let (repo, path) = stop.key().clone();
        if path.is_empty() {
            return;
        }
        let stops = self.stops(cx);
        let at = stops.iter().position(|other| other == stop).unwrap_or(0);
        let stays = |other: &&Stop| other.key().0 != repo || moved(&other.key().1, &path, "").is_none();
        let next = stops[at..].iter().find(stays).or_else(|| stops[..at].iter().rev().find(stays)).cloned();
        let done = cx.command_result(Command::RemoveEntry { repo: repo.clone(), path: path.clone() });
        self.telling = cx.spawn_in(window, async move |this, cx| {
            if done.await.is_err() {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                this.cursor = next;
                let text = format!("{} moved to trash", words::file_name(&path)).into();
                this.notice = Some(Notice { text, key: (repo, path) });
                this.search_again(cx);
                cx.notify();
            });
            cx.background_executor().timer(NOTICE).await;
            let _ = this.update(cx, |this, cx| {
                this.notice = None;
                cx.notify();
            });
        });
    }

    /// Takes the entry of the notice out of the trash.
    pub(super) fn take_back(&mut self, cx: &mut Context<Self>) {
        let Some(Notice { key: (repo, path), .. }) = self.notice.take() else { return };
        let done = cx.command_result(Command::RestoreEntry { repo: repo.clone(), path: path.clone() });
        self.telling = cx.spawn(async move |this, cx| {
            if done.await.is_ok() {
                let _ = this.update(cx, |this, cx| {
                    this.seek((repo, path), cx);
                    this.search_again(cx);
                    cx.notify();
                });
            }
        });
        cx.notify();
    }

    fn search_again(&mut self, cx: &mut Context<Self>) {
        if self.found.is_some() {
            self.search(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_stays_in_its_repository() {
        assert!(is_name("a.ts") && is_name("a/b c.ts") && is_name(".env") && is_name("src/.git"));
        for wrong in ["", "/a", "a/", "a//b", "..", "a/../b", ".", ".git", ".git/hooks"] {
            assert!(!is_name(wrong), "{wrong}");
        }
    }

    #[test]
    fn the_type_of_a_file_is_not_selected() {
        assert_eq!((stem("client.test.ts"), stem(".env"), stem("Makefile")), (11, 4, 8));
    }
}
