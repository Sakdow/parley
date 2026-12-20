//! The workspaces, their repositories and the folders where the app looks for them.

use super::{Renaming, SettingsPage, row::Line};
use crate::{client::Ask as _, go, words};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{Command, Workspace, WorkspaceId};
use std::path::PathBuf;
use ui::prelude::*;

impl SettingsPage {
    pub(super) fn places(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut workspaces: Vec<_> = cx.replica().workspaces.values().cloned().collect();
        workspaces.sort_by_key(|workspace| workspace.name.to_lowercase());
        let roots = self.settings(cx).roots;
        let add = cx.listener(|this, _: &ClickEvent, _, cx| this.add_root(cx));
        let mut rows: Vec<_> =
            workspaces.iter().enumerate().map(|(at, known)| self.workspace(at, known, cx).into_any_element()).collect();
        rows.push(
            Line::new("Another workspace", "Groups repos and their threads. One per window.")
                .control(Button::new("new-workspace", "New workspace").on_click(go::go(go::Target::Workspace(None))))
                .into_any_element(),
        );
        rows.push(
            Line::new("Repo folders", "Where the app finds repos to suggest.")
                .control(Button::new("add-root", "Add folder").on_click(add))
                .when(!roots.is_empty(), |line| {
                    line.child(div().row().flex_wrap().gap(px(6.)).children(roots.iter().enumerate().map(
                        |(at, root)| {
                            let gone = root.clone();
                            let remove = cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.change(|settings| settings.roots.retain(|root| *root != gone), cx);
                            });
                            super::row::chip(("root", at), words::path(root), remove, cx)
                        },
                    )))
                })
                .into_any_element(),
        );
        rows
    }

    fn workspace(&self, at: usize, known: &Workspace, cx: &mut Context<Self>) -> Line {
        let c = *cx.colors();
        let replica = cx.replica();
        let threads = replica.threads.values().filter(|thread| thread.workspace == known.id).count();
        let repos: Vec<_> = known.repos.iter().filter_map(|repo| replica.repos.get(repo)).cloned().collect();
        let detail = words::join([words::count(repos.len(), "repo"), words::count(threads, "thread")]);
        let id = known.id.clone();
        let rename = {
            let id = id.clone();
            cx.listener(move |this, _: &ClickEvent, window, cx| this.rename(id.clone(), window, cx))
        };
        let add = {
            let id = id.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| this.add_repo(id.clone(), cx))
        };
        let style = {
            let id = id.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.styling = (this.styling.as_ref() != Some(&id)).then(|| id.clone());
                cx.notify();
            })
        };
        let ask = {
            let id = id.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.removing = Some(id.clone());
                cx.notify();
            })
        };
        let renaming = self.renaming.as_ref().filter(|renaming| renaming.workspace == id);
        let line = match renaming {
            Some(renaming) => {
                Line::new("", "").child(div().w(px(320.)).child(Field::new(&renaming.input, "Workspace name")))
            }
            None => Line::new(known.name.clone(), detail)
                .lead(Emblem::new(&crate::sign::of(known)).size(size::EMBLEM))
                .control(
                    div()
                        .row()
                        .gap(px(2.))
                        .child(
                            Button::new(("look", at), "Look")
                                .quiet()
                                .selected(self.styling.as_ref() == Some(&id))
                                .on_click(style),
                        )
                        .child(Button::new(("add-repo", at), "Add repo").quiet().on_click(add))
                        .child(Button::icon(("rename", at), Icon::Edit, "Rename workspace").on_click(rename))
                        .child(Button::icon(("remove", at), Icon::Trash, "Delete workspace").on_click(ask)),
                ),
        };
        let repos = repos.into_iter().enumerate().map(|(index, repo)| {
            let (workspace, id) = (known.id.clone(), repo.id.clone());
            let remove = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                cx.command(Command::RemoveRepo { workspace: workspace.clone(), repo: id.clone() });
            };
            div()
                .row()
                .gap(px(8.))
                .h(px(size::NAV_ROW))
                .child(icon(Icon::Repo).size(px(size::ICON_SMALL)).text_color(c.text_faint))
                .child(div().flex_none().max_w(px(220.)).truncate().child(repo.name.clone()))
                .child(
                    div()
                        .fill()
                        .truncate()
                        .text_ellipsis_start()
                        .text_color(c.text_faint)
                        .child(words::path(&repo.path)),
                )
                .child(
                    Button::icon(("remove-repo", at * 1_000 + index), Icon::Close, format!("Remove {}", repo.name))
                        .small()
                        .tip("Remove from the workspace. The folder stays on disk")
                        .on_click(remove),
                )
        });
        let look = (self.styling.as_ref() == Some(&id)).then(|| self.sign_editor(known, cx));
        line.children(look).child(div().col().children(repos)).when(self.removing.as_ref() == Some(&id), |line| {
            let keep = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.removing = None;
                cx.notify();
            });
            let remove = cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.removing = None;
                cx.command(Command::RemoveWorkspace { workspace: id.clone() });
                cx.notify();
            });
            let what = match threads {
                0 => "No threads.".to_string(),
                count => format!("Deletes {}.", words::count(count, "thread")),
            };
            line.child(
                div()
                    .row()
                    .gap(px(8.))
                    .child(div().fill().text_color(c.text_soft).child(format!("{what} Folders stay on disk.")))
                    .child(Button::new("keep", "Keep").quiet().on_click(keep))
                    .child(Button::new("remove-now", "Delete").on_click(remove)),
            )
        })
    }

    fn rename(&mut self, workspace: WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.replica().workspaces.get(&workspace).map(|known| known.name.clone()).unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        input.update(cx, |input, cx| input.focus(window, cx));
        let typed = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                return;
            }
            let Some(Renaming { workspace, .. }) = this.renaming.take() else { return };
            let name = input.read(cx).value().trim().to_string();
            let old = cx.replica().workspaces.get(&workspace).map(|known| known.name.clone());
            if !name.is_empty() && old.as_ref() != Some(&name) {
                cx.command(Command::RenameWorkspace { workspace, name });
            }
            cx.notify();
        });
        self.renaming = Some(Renaming { workspace, input, _typed: typed });
        cx.notify();
    }

    fn pick(cx: &mut Context<Self>, then: impl Fn(&mut Self, Vec<PathBuf>, &mut Context<Self>) + 'static) {
        let paths =
            cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: true, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let _ = this.update(cx, |this, cx| then(this, paths, cx));
        })
        .detach();
    }

    fn add_repo(&mut self, workspace: WorkspaceId, cx: &mut Context<Self>) {
        Self::pick(cx, move |_, paths, cx| {
            for path in paths {
                cx.command(Command::AddRepo { workspace: workspace.clone(), path });
            }
        });
    }

    fn add_root(&mut self, cx: &mut Context<Self>) {
        Self::pick(cx, |this, paths, cx| {
            this.change(
                |settings| {
                    let new = paths.into_iter().filter(|path| !settings.roots.contains(path)).collect::<Vec<_>>();
                    settings.roots.extend(new);
                },
                cx,
            );
        });
    }
}
