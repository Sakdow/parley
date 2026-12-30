//! The menus of the page: which copy to read, a new worktree, and what a copy can do.

use super::{CodePage, RepoCopy, RepoId, Tab, Used};
use crate::{
    client::Ask as _,
    go::{self, Target, Then},
    panel::code::Drafts,
    words,
};
use protocol::{Command, Query, Reply};
use ui::prelude::*;

/// The menu that is open.
#[derive(Clone, PartialEq)]
pub(super) enum Shown {
    Pick,
    New,
    More(RepoId),
    /// What goes away with a copy, before it goes.
    Remove(RepoId),
}

/// The branch of a copy, or the pull request that Claude reads there.
pub(super) fn name_of(copy: &RepoCopy, cx: &App) -> String {
    let number = || Some(cx.replica().pulls.get(copy.review.as_ref()?)?.number);
    let branch = copy.branch.clone().or_else(|| number().map(|number| format!("PR #{number}")));
    branch.unwrap_or_else(|| "No branch".into())
}

fn say_refusal(refusal: &protocol::Refusal, window: &mut Window, cx: &mut App) {
    go::tell(words::refusal_line(refusal), None, window, cx);
}

/// Makes a worktree again on a branch that is still there.
fn add_again(copies: Vec<(RepoId, String)>) -> Option<(&'static str, Then)> {
    let back = move |_: &mut Window, cx: &mut App| {
        for (repo, branch) in &copies {
            cx.command(Command::AddCopy { repo: repo.clone(), branch: Some(branch.clone()) });
        }
    };
    Some(("Undo", Then::run(back)))
}

impl CodePage {
    pub(super) fn toggle(&mut self, menu: Shown, cx: &mut Context<Self>) {
        self.menu = (self.menu.as_ref() != Some(&menu)).then_some(menu);
        cx.notify();
    }

    fn opens(menu: Shown, cx: &Context<Self>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> + 'static {
        let this = cx.weak_entity();
        move |_, _, cx| drop(this.update(cx, |this, cx| this.toggle(menu.clone(), cx)))
    }

    /// The menu closes, then the action runs.
    pub(super) fn choice<F: Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static>(
        cx: &Context<Self>,
        act: F,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<F> + 'static {
        let this = cx.weak_entity();
        move |_, window, cx| {
            let _ = this.update(cx, |this, cx| {
                this.menu = None;
                // The item that has the keyboard goes away with its menu.
                this.focus.focus(window, cx);
                act(this, window, cx);
                cx.notify();
            });
        }
    }

    fn under(button: Button, menu: Option<Menu>, cx: &Context<Self>) -> Div {
        let menu = menu.map(|menu| {
            let this = cx.weak_entity();
            let close = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.menu = None;
                    cx.notify();
                });
            };
            floating(Place::BelowRight, menu, close)
        });
        with_menu(button, menu)
    }

    /// The button that says which copy is on the screen.
    pub(super) fn pick(&self, cx: &mut Context<Self>) -> Div {
        let Some(at) = &self.at else { return with_menu(file_say("", cx), None::<Menu>) };
        let name = self.copy(at).map_or_else(|| self.repo_name(at, cx), |copy| name_of(copy, cx));
        let button = CopyPick::new("pick-copy", self.hue(at, cx), name).on_click(Self::opens(Shown::Pick, cx));
        let menu = (self.menu == Some(Shown::Pick)).then(|| {
            let this = cx.weak_entity();
            let close = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.menu = None;
                    cx.notify();
                });
            };
            floating(Place::BelowRight, self.pick_menu(at, cx), close)
        });
        with_menu(button, menu).min_w_0()
    }

    fn pick_menu(&self, at: &RepoId, cx: &mut Context<Self>) -> Menu {
        let mut menu = Menu::new("copies-menu").width(360.).title("Copies of the repos");
        let mut last: Option<RepoId> = None;
        for copy in self.copies.iter().filter(|copy| !copy.is_over() || copy.id == *at) {
            let (id, repo) = (copy.id.clone(), copy.id.base());
            let is_main = copy.main;
            let pick = Self::choice(cx, move |this, window, cx| match this.tab {
                Tab::Changes if !is_main => this.review(&id, window, cx),
                _ => this.browse(&id, window, cx),
            });
            let what = match Used::of(copy, cx) {
                _ if is_main => "your main copy".into(),
                Some(used) => used.name,
                None => "nobody works here".into(),
            };
            let glyph = icon(Icon::Branch).size(px(size::ICON)).mt(px(2.)).text_color(self.hue(&repo, cx));
            menu = menu.item(name_of(copy, cx), pick).lead(glyph).checked(copy.id == *at);
            menu = menu.detail(format!("{}, {what}", self.repo_name(&repo, cx)));
            if last.as_ref().is_some_and(|last| *last != repo) {
                menu = menu.apart();
            }
            last = Some(repo);
        }
        menu
    }

    pub(super) fn new_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let menu = (self.menu == Some(Shown::New)).then(|| {
            let mut menu = Menu::new("new-worktree-menu").width(240.).title("New worktree of");
            for copy in self.copies.iter().filter(|copy| copy.main) {
                let repo = copy.id.clone();
                let add = Self::choice(cx, move |this, window, cx| this.add(repo.clone(), window, cx));
                let glyph = icon(Icon::Branch).size(px(size::ICON)).mt(px(2.)).text_color(self.hue(&copy.id, cx));
                menu = menu.item(self.repo_name(&copy.id, cx), add).lead(glyph);
                if let Some(base) = &copy.base {
                    menu = menu.detail(format!("From {base}"));
                }
            }
            menu
        });
        let button = Button::new("new-worktree", "New worktree").before(Icon::Plus);
        Self::under(button.on_click(Self::opens(Shown::New, cx)), menu, cx).into_any_element()
    }

    /// Makes a worktree, then finds it among the copies to give the way to it.
    fn add(&mut self, repo: RepoId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone() else { return };
        let known: Vec<RepoId> = self.copies.iter().map(|copy| copy.id.clone()).collect();
        let done = cx.attempt(Command::AddCopy { repo: repo.clone(), branch: None });
        cx.spawn_in(window, async move |this, cx| {
            if let Err(refusal) = done.await {
                let _ = this.update_in(cx, |_, window, cx| say_refusal(&refusal, window, cx));
                return;
            }
            let Ok(copies) = this.update(cx, |_, cx| cx.ask(Query::Copies { workspace })) else { return };
            let Ok(Reply::Copies(copies)) = copies.await else { return };
            let new = copies.iter().find(|copy| copy.id.base() == repo && !known.contains(&copy.id));
            let browse = new.map(|copy| Target::File { repo: copy.id.clone(), path: String::new(), line: None });
            let _ = this.update_in(cx, |this, window, cx| {
                this.know(copies, window, cx);
                go::tell("Worktree ready", browse.map(|browse| ("Browse", Then::Go(browse))), window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// What a copy can do, at the end of its row.
    pub(super) fn more(&self, index: usize, copy: &RepoCopy, cx: &mut Context<Self>) -> AnyElement {
        let menu = match &self.menu {
            Some(Shown::More(id)) if *id == copy.id => Some(self.more_menu(copy, cx)),
            Some(Shown::Remove(id)) if *id == copy.id => Some(self.remove_menu(copy, cx)),
            _ => None,
        };
        let button = Button::icon(("copy-more", index), Icon::More, "More").selected(menu.is_some());
        Self::under(button.on_click(Self::opens(Shown::More(copy.id.clone()), cx)), menu, cx).into_any_element()
    }

    fn more_menu(&self, copy: &RepoCopy, cx: &mut Context<Self>) -> Menu {
        let id = copy.id.clone();
        let browse = Self::choice(cx, move |this, window, cx| this.browse(&id, window, cx));
        let mut menu = Menu::new("copy-menu").width(250.).item("Browse", browse).icon(Icon::Folder);
        if let Some(base) = copy.base.as_ref().filter(|_| !copy.main && copy.branch.is_some()) {
            let (id, said) = (copy.id.clone(), format!("{base} is in {}", name_of(copy, cx)));
            let bring = Self::choice(cx, move |_, window, cx| {
                Self::attempt(Command::UpdateCopy { copy: id.clone() }, said.clone(), window, cx);
            });
            menu = menu.item(format!("Bring {base} into it"), bring).icon(Icon::Merge);
        }
        let path = copy.path.display().to_string();
        let copied = Self::choice(cx, move |_, window, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
            go::tell("Path copied", None, window, cx);
        });
        let folder = copy.path.clone();
        let open = Self::choice(cx, move |_, _, cx| cx.open_with_system(&folder));
        menu = menu.item("Copy the path", copied).icon(Icon::Copy).item("Open the folder", open).icon(Icon::External);
        if copy.main {
            return menu;
        }
        let losses = self.losses(copy, cx);
        let asks = !losses.is_empty() || copy.thread.is_some() || copy.review.is_some();
        let id = copy.id.clone();
        let remove = cx.listener(move |this, _: &ClickEvent, window, cx| {
            if asks {
                this.menu = Some(Shown::Remove(id.clone()));
            } else {
                this.menu = None;
                this.remove(&id, window, cx);
            }
            cx.notify();
        });
        let detail = match losses.first() {
            Some(loss) => loss.clone(),
            None if copy.thread.is_some() => "Its thread closes".into(),
            None if copy.review.is_some() => "Its review stops".into(),
            None => "The branch stays".into(),
        };
        menu.item("Remove", remove).icon(Icon::Trash).detail(detail).apart()
    }

    /// The work that no branch has, in a few words for each part.
    fn losses(&self, copy: &RepoCopy, cx: &App) -> Vec<String> {
        let unsaved = Drafts::unsaved(cx).iter().filter(|draft| *draft.repo() == copy.id).count();
        let (dirty, one) = (copy.dirty as usize, copy.dirty == 1);
        let dirty = (dirty > 0).then(|| format!("{} {} not committed", words::count(dirty, "file"), is(one)));
        let unsaved =
            (unsaved > 0).then(|| format!("{} {} not saved", words::count(unsaved, "file"), is(unsaved == 1)));
        let loose = copy.loose.then(|| "Its commits are on no branch".to_string());
        dirty.into_iter().chain(unsaved).chain(loose).collect()
    }

    /// Says what is lost, then removes.
    fn remove_menu(&self, copy: &RepoCopy, cx: &mut Context<Self>) -> Menu {
        let mut losses = self.losses(copy, cx);
        let name = if losses.is_empty() { "Remove it" } else { "Remove and lose this work" };
        if copy.thread.is_some() {
            losses.push("Its thread closes".into());
        }
        if copy.review.is_some() {
            losses.push("Its review stops".into());
        }
        let id = copy.id.clone();
        let remove = Self::choice(cx, move |this, window, cx| this.remove(&id, window, cx));
        let keep = Self::choice(cx, |_, _, _| {});
        Menu::new("remove-menu")
            .width(280.)
            .title(format!("Remove {}?", name_of(copy, cx)))
            .item(name, remove)
            .icon(Icon::Trash)
            .detail(format!("{}.", losses.join(". ")))
            .item("Keep it", keep)
            .icon(Icon::Undo)
    }

    fn remove(&mut self, id: &RepoId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(copy) = self.copy(id).cloned() else { return };
        let undo = copy.branch.clone().filter(|_| copy.thread.is_none() && copy.review.is_none());
        let undo = undo.and_then(|branch| add_again(vec![(id.base(), branch)]));
        let said = if copy.branch.is_some() { "Worktree removed. The branch stays." } else { "Worktree removed." };
        let done = cx.attempt(Command::RemoveCopy { copy: id.clone(), lose: copy.loses() });
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |_, window, cx| match done {
                Ok(()) => go::tell(said, undo.clone(), window, cx),
                Err(refusal) => say_refusal(&refusal, window, cx),
            });
        })
        .detach();
    }

    /// Removes the copies that nobody needs. None of them has work to lose.
    pub(super) fn remove_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let over: Vec<RepoCopy> = self.copies.iter().filter(|copy| copy.is_over()).cloned().collect();
        cx.spawn_in(window, async move |this, cx| {
            let mut gone = Vec::new();
            let mut refused = None;
            for copy in over {
                let remove = Command::RemoveCopy { copy: copy.id.clone(), lose: false };
                let Ok(done) = this.update(cx, |_, cx| cx.attempt(remove)) else { return };
                match done.await {
                    Ok(()) => gone.push(copy),
                    Err(refusal) => refused = Some(refusal),
                }
            }
            let _ = this.update_in(cx, |_, window, cx| {
                if let Some(refusal) = &refused {
                    return say_refusal(refusal, window, cx);
                }
                let back = gone.iter().filter_map(|copy| Some((copy.id.base(), copy.branch.clone()?))).collect();
                go::tell(format!("{} removed", words::count(gone.len(), "worktree")), add_again(back), window, cx);
            });
        })
        .detach();
    }

    fn attempt(command: Command, said: String, window: &mut Window, cx: &mut Context<Self>) {
        let done = cx.attempt(command);
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |_, window, cx| match done {
                Ok(()) => go::tell(said.clone(), None, window, cx),
                Err(refusal) => say_refusal(&refusal, window, cx),
            });
        })
        .detach();
    }
}

fn is(one: bool) -> &'static str {
    if one { "is" } else { "are" }
}
