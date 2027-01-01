//! The workspace of the window, its repositories, the other workspaces and the folders where the app looks for repos.

use super::{
    Part, SettingsPage,
    fields::give,
    row::{Group, Line, group},
};
use crate::{
    client::Ask as _,
    go::{self, Then},
    words,
};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{Command, Repo, Workspace, WorkspaceId};
use std::path::{Path, PathBuf};
use ui::prelude::*;

/// The field of the name, for one workspace.
pub struct Naming {
    workspace: WorkspaceId,
    input: Entity<InputState>,
    /// The name that the field got last.
    given: String,
    _typed: Subscription,
}

impl SettingsPage {
    /// The workspace that the section shows: the one that the user picked, else the one of the window.
    fn shown_place(&self, cx: &App) -> Option<Workspace> {
        let known = &cx.replica().workspaces;
        let picked = self.place.iter().chain(&self.here).find_map(|id| known.get(id));
        picked.or_else(|| known.values().min_by_key(|known| known.name.to_lowercase())).cloned()
    }

    pub(super) fn show_place(&mut self, place: Option<WorkspaceId>, window: &mut Window, cx: &mut Context<Self>) {
        (self.place, self.removing) = (place, None);
        self.fill_name(window, cx);
        cx.notify();
    }

    /// Writes the name of the workspace in its field, except while the user writes there.
    pub(super) fn fill_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(known) = self.shown_place(cx) else {
            self.naming = None;
            return;
        };
        if let Some(naming) = self.naming.as_mut().filter(|naming| naming.workspace == known.id) {
            return give(&naming.input, &mut naming.given, known.name, window, cx);
        }
        let input = cx.new(|cx| InputState::new(window, cx).default_value(known.name.clone()));
        let typed = cx.subscribe_in(&input, window, |this: &mut Self, input, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.rename(&input.clone(), window, cx);
            }
        });
        self.naming = Some(Naming { workspace: known.id, input, given: known.name, _typed: typed });
    }

    fn rename(&mut self, input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.naming.as_ref().map(|naming| naming.workspace.clone()) else { return };
        let Some(old) = cx.replica().workspaces.get(&workspace).map(|known| known.name.clone()) else { return };
        let name = input.read(cx).value().trim().to_string();
        if name.is_empty() {
            input.update(cx, |input, cx| input.set_value(old, window, cx));
        } else if name != old {
            cx.command(Command::RenameWorkspace { workspace, name });
        }
    }

    pub(super) fn places(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let mut groups = Vec::new();
        let shown = self.shown_place(cx);
        if let Some(known) = &shown {
            groups.push(self.workspace(known, cx));
            groups.push(group("Repos", self.repos(known, cx)));
        }
        groups.push(self.add(shown.as_ref(), cx));
        let mut others: Vec<_> = cx.replica().workspaces.values().cloned().collect();
        others.retain(|other| shown.as_ref().is_none_or(|shown| shown.id != other.id));
        others.sort_by_key(|other| other.name.to_lowercase());
        let delete = shown.as_ref().map(|known| self.delete(known, cx));
        if !others.is_empty() {
            let rows = others.iter().enumerate().map(|(at, other)| {
                let id = other.id.clone();
                let show = cx.listener(move |this, _: &ClickEvent, window, cx| {
                    if this.wanted(cx).is_some() {
                        this.leave_search(Part::Places, window, cx);
                    }
                    this.scroll.set_offset(Point::default());
                    this.show_place(Some(id.clone()), window, cx);
                });
                Line::new(other.name.clone(), self.size_of(other, cx))
                    .lead(Emblem::new(&crate::sign::of(other)).size(size::EMBLEM_SMALL))
                    .control(Button::new(("place", at), "Change").on_click(show))
            });
            groups.push(group("Other workspaces", rows.collect::<Vec<_>>()));
        }
        // At the end, far from what the user changes often.
        groups.extend(delete.map(|delete| group("", [delete])));
        groups
    }

    fn size_of(&self, known: &Workspace, cx: &App) -> String {
        let threads = cx.replica().threads.values().filter(|thread| thread.workspace == known.id).count();
        format!("{}, {}", words::count(known.repos.len(), "repo"), words::count(threads, "conversation"))
    }

    fn workspace(&self, known: &Workspace, cx: &mut Context<Self>) -> Group {
        let is_here = self.here.as_ref() == Some(&known.id);
        let field = self.naming.as_ref().filter(|naming| naming.workspace == known.id);
        let name = Line::new("Name", if is_here { "" } else { "Not the workspace of this window" });
        let name = match field {
            Some(naming) => name.control(setting_field(Field::new(&naming.input, "Workspace name"))),
            None => name,
        };
        let rows = std::iter::once(name).chain(self.look_lines(known, cx));
        group(if is_here { "This workspace" } else { "Another workspace" }, rows.collect::<Vec<_>>())
    }

    /// A workspace goes away with a second click, under the text that says what goes with it.
    fn delete(&self, known: &Workspace, cx: &mut Context<Self>) -> Line {
        let ask = |removing: Option<WorkspaceId>| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                this.removing.clone_from(&removing);
                cx.notify();
            })
        };
        let threads = cx.replica().threads.values().filter(|thread| thread.workspace == known.id).count();
        let what = match threads {
            0 => "Its folders stay on your disk".to_string(),
            count => format!("Its {} go too. The folders stay on your disk.", words::count(count, "conversation")),
        };
        let line = Line::new(format!("Delete {}", known.name), what).words("remove workspace");
        if self.removing.as_ref() != Some(&known.id) {
            return line.control(Button::new("remove", "Delete").on_one_click(ask(Some(known.id.clone()))));
        }
        let id = known.id.clone();
        let remove = cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.command(Command::RemoveWorkspace { workspace: id.clone() });
            // The page now has another workspace, and its own button to delete must not come under the pointer.
            this.scroll.set_offset(Point::default());
            this.show_place(None, window, cx);
        });
        line.control(setting_buttons([
            Button::new("keep", "Keep").quiet().on_click(ask(None)),
            Button::new("remove-now", "Delete now").on_one_click(remove),
        ]))
    }

    fn repos(&self, known: &Workspace, cx: &mut Context<Self>) -> Vec<Line> {
        let repos: Vec<Repo> = known.repos.iter().filter_map(|id| cx.replica().repos.get(id)).cloned().collect();
        let row = |(at, repo): (usize, Repo)| {
            let branch = cx.replica().status.get(&repo.id).and_then(|status| status.default_branch.clone());
            let place = words::path(&repo.path);
            let detail = branch.map_or_else(|| place.clone(), |branch| format!("{place}, main branch {branch}"));
            let workspace = known.id.clone();
            let name = repo.name.clone();
            let remove = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                cx.command(Command::RemoveRepo { workspace: workspace.clone(), repo: repo.id.clone() });
                let back = Command::PutRepoBack { workspace: workspace.clone(), repo: repo.id.clone(), at };
                let said = format!("{} leaves the workspace. Its files stay.", repo.name);
                go::tell(said, Some(("Undo", Then::send(back))), window, cx);
            };
            let mark = RepoMark::new(name.clone());
            Line::new(name, detail).lead(mark).control(Button::new(("remove-repo", at), "Remove").on_one_click(remove))
        };
        repos.into_iter().enumerate().map(row).collect()
    }

    fn add(&self, known: Option<&Workspace>, cx: &mut Context<Self>) -> Group {
        let repo = known.map(|known| {
            let id = known.id.clone();
            let add = cx.listener(move |this, _: &ClickEvent, _, cx| this.add_repo(id.clone(), cx));
            Line::new("Another repo", "A folder on your disk")
                .control(Button::new("add-repo", "Add repo").on_click(add))
        });
        let new = Button::new("new-workspace", "Create").on_click(go::go(go::Target::Workspace(None)));
        let new = Line::new("Another workspace", "With its own repos and conversations").control(new);
        let roots = self.settings(cx).roots;
        let add = cx.listener(|this, _: &ClickEvent, _, cx| this.add_root(cx));
        let chips: Vec<Div> = roots.iter().enumerate().map(|(at, root)| self.root(at, root, cx)).collect();
        let folders = Line::new("Repo folders", "Where the app finds repos to suggest")
            .control(Button::new("add-root", "Add folder").on_click(add))
            .children((!chips.is_empty()).then(|| setting_words(chips)));
        group("Add", repo.into_iter().chain([new, folders]))
    }

    fn root(&self, at: usize, root: &Path, cx: &mut Context<Self>) -> Div {
        let (gone, name) = (root.to_path_buf(), words::path(root));
        let remove = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.change(|settings| settings.roots.retain(|root| *root != gone), cx);
        });
        setting_chip(
            name.clone(),
            Button::icon(("root", at), Icon::Close, format!("Remove {name}")).on_one_click(remove),
            cx,
        )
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
