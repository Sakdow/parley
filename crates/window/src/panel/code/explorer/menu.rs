//! The menu of a row: what opens, what is new, where the entry is, and its end.

use super::{Explorer, Key, Kind, RowMenu, Stop, Wish, entries::Making};
use crate::{client::Ask as _, go, keys, panel::code::keys::files};
use protocol::Attachment;
use std::path::PathBuf;
use ui::prelude::*;

const SHOW: &str = if cfg!(target_os = "macos") { "Montrer dans le Finder" } else { "Montrer dans le dossier" };

impl Explorer {
    pub(super) fn is_folder(&self, stop: &Stop) -> bool {
        let Stop::Node(key) = stop else { return false };
        self.nodes.iter().any(|node| node.key == *key && matches!(node.kind, Kind::Folder { .. }))
    }

    /// Without a point, the menu is under its row.
    pub(super) fn open_menu(
        &mut self,
        stop: Stop,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.naming = None;
        self.cursor = Some(stop.clone());
        self.menu = Some(RowMenu { stop, at });
        self.menu_focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if self.menu_focus.contains_focused(window, cx) {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    /// The folder of the disk. A worktree has its own.
    fn root(&self, key: &Key, cx: &App) -> PathBuf {
        let replica = cx.replica();
        let worktree = key.0.worktree().and_then(|thread| replica.threads.get(&thread)?.cwd.clone());
        let repo = || replica.repos.get(&key.0.base()).map(|repo| repo.path.clone());
        worktree.or_else(repo).unwrap_or_default()
    }

    pub(super) fn menu_of(&self, menu: &RowMenu, cx: &mut Context<Self>) -> Menu {
        let this = cx.weak_entity();
        let act = |act: fn(&mut Self, Stop, &mut Window, &mut Context<Self>)| {
            let (this, stop) = (this.clone(), menu.stop.clone());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.close_menu(window, cx);
                    act(this, stop.clone(), window, cx);
                });
            }
        };
        let copy = |text: String| {
            let this = this.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                let _ = this.update(cx, |this, cx| this.close_menu(window, cx));
            }
        };
        let key = menu.stop.key();
        let mut items = Menu::new("file-menu").width(280.).keyboard(&self.menu_focus);
        if self.is_folder(&menu.stop) {
            let read = act(|_, stop, _, cx| {
                let (repo, folder) = stop.key().clone();
                cx.emit(Wish::Folder { repo, folder });
            });
            items = items.item("Ce que Claude y lit", read).icon(Icon::Rule);
        } else {
            let open = act(|_, stop, _, cx| {
                let (repo, path) = stop.key().clone();
                cx.emit(Wish::File { repo, path, at: None });
            });
            items = items.item("Ouvrir le fichier", open).icon(Icon::File);
            if self.changes.read(cx).file(&key.0, &key.1).is_some() {
                let diff = act(|_, stop, _, cx| {
                    let (repo, path) = stop.key().clone();
                    cx.emit(Wish::Diff { repo, path: Some(path) });
                });
                items = items.item("Voir le diff", diff).icon(Icon::Changes);
            }
            if self.scope.thread.is_some() {
                let attach = act(|_, stop, window, cx| {
                    let (repo, path) = stop.key().clone();
                    window.dispatch_action(Box::new(go::Attach(Attachment::File { repo, path })), cx);
                });
                items = items.item("Joindre au message", attach).icon(Icon::Attach);
            }
        }
        let file = act(|this, stop, window, cx| this.name(stop, Making::File, window, cx));
        let folder = act(|this, stop, window, cx| this.name(stop, Making::Folder, window, cx));
        items = items.item("Nouveau fichier", file).icon(Icon::Plus).key(keys::of::<files::NewFile>(cx)).apart();
        items = items.item("Nouveau dossier", folder).icon(Icon::Folder).key(keys::of::<files::NewFolder>(cx));
        let full = if key.1.is_empty() { self.root(key, cx) } else { self.root(key, cx).join(&key.1) };
        let path = full.display().to_string();
        if key.1.is_empty() {
            items = items.item("Copier le chemin", copy(path)).icon(Icon::Copy).apart();
        } else {
            items = items.item("Copier le chemin dans le repo", copy(key.1.clone())).icon(Icon::Copy).apart();
            items = items.item("Copier le chemin complet", copy(path)).icon(Icon::Copy);
        }
        let this = cx.weak_entity();
        let reveal = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.close_menu(window, cx));
            cx.reveal_path(&full);
        };
        items = items.item(SHOW, reveal).icon(Icon::External);
        if key.1.is_empty() {
            return items;
        }
        let name = act(|this, stop, window, cx| this.name(stop, Making::Name, window, cx));
        let remove = act(|this, stop, window, cx| this.remove(&stop, window, cx));
        items = items.item("Renommer", name).icon(Icon::Edit).key(keys::of::<files::Rename>(cx)).apart();
        items.item("Mettre à la corbeille", remove).icon(Icon::Trash).key(keys::of::<files::Remove>(cx))
    }
}
