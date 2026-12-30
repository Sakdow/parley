//! The texts that the user did not save. A view that closes leaves its text here, and the next view of the file takes it.

use super::FileView;
use crate::{
    client::Ask as _,
    go::{Go, Target},
    panel::code::{
        text,
        tree::{Key, moved},
    },
};
use gpui_kit::{AnyWindowHandle, App, AsyncApp, Global, Task, WeakEntity, component::input::Rope};
use protocol::{Command, Query, Refusal, Reply, RepoId};
use std::collections::HashMap;

pub struct Draft {
    pub text: Rope,
    /// The hash of the file that the user changed.
    pub base: String,
    pub page: Target,
}

#[derive(Default)]
pub struct Drafts {
    kept: HashMap<Key, Draft>,
    views: Vec<(AnyWindowHandle, WeakEntity<FileView>)>,
}

impl Global for Drafts {}

impl Drafts {
    pub fn watch(view: WeakEntity<FileView>, window: AnyWindowHandle, cx: &mut App) {
        let views = &mut cx.default_global::<Self>().views;
        views.retain(|(_, view)| view.is_upgradable());
        views.push((window, view));
    }

    pub fn keep(key: Key, draft: Draft, cx: &mut App) {
        cx.default_global::<Self>().kept.insert(key, draft);
    }

    pub fn take(key: &Key, cx: &mut App) -> Option<Draft> {
        cx.default_global::<Self>().kept.remove(key)
    }

    pub fn has(key: &Key, cx: &App) -> bool {
        cx.try_global::<Self>().is_some_and(|drafts| drafts.kept.contains_key(key))
    }

    pub fn rename(repo: &RepoId, from: &str, to: &str, cx: &mut App) {
        let kept = &mut cx.default_global::<Self>().kept;
        let old: Vec<Key> = kept.keys().filter(|key| key.0 == *repo).cloned().collect();
        for key in old {
            if let Some(path) = moved(&key.1, from, to)
                && let Some(draft) = kept.remove(&key)
            {
                kept.insert((key.0, path), draft);
            }
        }
    }

    /// What goes away with the app, in the order of the paths.
    pub fn unsaved(cx: &App) -> Vec<Unsaved> {
        let Some(drafts) = cx.try_global::<Self>() else { return Vec::new() };
        let kept =
            drafts.kept.iter().map(|(key, draft)| Unsaved { key: key.clone(), page: draft.page.clone(), view: None });
        let open = drafts.views.iter().filter_map(|(window, view)| {
            let file = view.upgrade()?;
            let file = file.read(cx);
            let page = file.scope.page.clone();
            file.dirty.then(|| Unsaved { key: file.key(), page, view: Some((*window, view.clone())) })
        });
        let mut all: Vec<_> = kept.chain(open).collect();
        all.sort_by(|a, b| a.key.1.cmp(&b.key.1));
        all
    }
}

/// One text that only the app has.
#[derive(Clone)]
pub struct Unsaved {
    key: Key,
    /// Where the user wrote it.
    page: Target,
    view: Option<(AnyWindowHandle, WeakEntity<FileView>)>,
}

impl Unsaved {
    pub fn repo(&self) -> &RepoId {
        &self.key.0
    }

    pub fn path(&self) -> &str {
        &self.key.1
    }

    /// Goes to the text, in the window that has it.
    pub fn show(&self, here: AnyWindowHandle, cx: &mut App) {
        let window = self.view.as_ref().map_or(here, |(window, _)| *window);
        let file = Target::File { repo: self.key.0.clone(), path: self.key.1.clone(), line: None };
        let targets = [self.page.clone(), file];
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                window.activate_window();
                for target in targets {
                    window.dispatch_action(Box::new(Go(target)), cx);
                }
            });
        });
    }

    /// Writes the text. An open view does it, so its marks and its conflict stay right. No window can be in use.
    pub fn save(&self, cx: &mut App) -> Task<Result<(), Refusal>> {
        if let Some((window, view)) = &self.view {
            let saved = window.update(cx, |_, window, cx| view.update(cx, |view, cx| view.save_last(window, cx)));
            if let Ok(Ok(saved)) = saved {
                return saved;
            }
        }
        let key = self.key.clone();
        let Some(draft) = cx.default_global::<Drafts>().kept.get(&key) else { return Task::ready(Ok(())) };
        let (text, base) = (draft.text.to_string(), draft.base.clone());
        cx.spawn(async move |cx| {
            let text = format(&key, text, cx).await;
            let (repo, path) = key.clone();
            cx.update(|cx| cx.attempt(Command::WriteFile { repo, path, text, base })).await?;
            cx.update(|cx| drop(Drafts::take(&key, cx)));
            Ok(())
        })
    }
}

async fn format((repo, path): &Key, mut text: String, cx: &mut AsyncApp) -> String {
    if !cx.update(|cx| cx.replica().settings.format_on_save) {
        return text;
    }
    let format = Query::Format { repo: repo.clone(), path: path.clone(), text: text.clone() };
    if let Ok(Reply::Edits(mut edits)) = cx.update(|cx| cx.ask(format)).await {
        edits.retain(|edit| edit.path == *path);
        for (range, new) in text::ranges(&Rope::from(text.as_str()), &edits) {
            text.replace_range(range, &new);
        }
    }
    text
}
