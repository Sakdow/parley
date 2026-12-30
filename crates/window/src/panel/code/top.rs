//! The bar over a file or over its change, and the bar under it, in the page of the code.

use super::{
    CodePanel, Wish,
    changes::Since,
    file::Way,
    nav::Spot,
    tree::{Key, parent},
};
use crate::{
    client::Ask as _,
    go::{self, AddSelection, Overlay, Target, Then},
    keys::of as keys_of,
    words,
};
use protocol::{
    Attachment, Command, FileDiff, FileStatus, Query, RefusalCode, Reply, SymbolKind, ThreadStatus, TreeEntry, Work,
};
use ui::prelude::*;

/// The names that the menu lists around the cursor. A search finds the others.
const NAMES: usize = 200;

#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// A folder of the path, from 0.
    Folder(usize),
    /// The names of the file.
    Names,
    More,
}

/// The menu that is open in the bar.
#[derive(Default)]
pub struct Top {
    open: Option<Part>,
    /// What the folder of the menu has.
    entries: Vec<TreeEntry>,
    asking: Option<Task<()>>,
}

impl Top {
    /// True if a menu was open.
    pub fn close(&mut self) -> bool {
        self.asking = None;
        self.open.take().is_some()
    }
}

fn copy_text(text: String, window: &mut Window, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    go::tell("Path copied", None, window, cx);
}

impl CodePanel {
    pub(super) fn top(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match self.spot.clone() {
            Spot::Folder(_) => None,
            Spot::Diff(_) => self.change_top(cx),
            Spot::File(key, _) => Some(self.file_top(&key, cx)),
        }
    }

    fn change_top(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let key = self.diff.read(cx).current()?;
        let changes = self.changes.read(cx);
        let file = changes.file(&key.0, &key.1)?;
        let (added, removed, gone) = (file.added, file.removed, file.status == FileStatus::Deleted);
        let turn = changes.turn.clone().filter(|_| changes.since == Since::Turn);
        let can_revert = changes.since != Since::Turn && file.status == FileStatus::Modified && !file.binary;
        let revert = turn.map(|checkpoint| self.revert_all(checkpoint, cx));
        let ask = {
            let key = key.clone();
            self.choice(cx, move |this, window, cx| {
                let (repo, path) = key.clone();
                this.scope.attach(Attachment::File { repo, path }, window, cx);
            })
        };
        let mut menu = Menu::new("change-menu").width(250.);
        if can_revert {
            let key = key.clone();
            let back = self.choice(cx, move |this, window, cx| this.revert_file(key.clone(), window, cx));
            menu = menu.item("Revert to the last commit", back).icon(Icon::Undo);
        }
        menu = menu.item("Ask Claude about this change", ask).icon(Icon::Message);
        let copy = self.choice(cx, {
            let path = key.1.clone();
            move |_, window, cx| copy_text(path.clone(), window, cx)
        });
        menu = menu.item("Copy the path", copy).icon(Icon::Copy);
        let bar = file_bar(cx).child(file_title(&key.1, cx)).child(Self::counts(added, removed, cx).mr(px(8.)));
        let bar = bar.children(revert).children(self.pager(cx));
        let bar = bar.children(if gone { None } else { self.switch(true, cx) });
        Some(bar.child(self.more(menu, cx)).into_any_element())
    }

    fn file_top(&mut self, key: &Key, cx: &mut Context<Self>) -> AnyElement {
        let change = self.changes.read(cx).file(&key.0, &key.1).cloned();
        let who = self.who(key, change.as_ref(), cx);
        let shows_page = self.file().is_some_and(|file| file.read(cx).way() == Some(Way::Preview));
        let edit = shows_page.then(|| {
            let edit = cx.listener(|this, _: &ClickEvent, window, cx| {
                this.on_file(window, cx, |file, window, cx| file.show_as(Way::Source, window, cx));
            });
            Button::icon("edit-file", Icon::Edit, "Edit this file").on_click(edit)
        });
        let ask = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.on_file(window, cx, |file, window, cx| file.attach(window, cx));
        });
        let ask = Button::icon("ask-file", Icon::Message, "Ask Claude about this file").on_click(ask);
        let menu = self.file_menu(key, change.as_ref(), cx);
        file_bar(cx)
            .child(self.crumbs(key, cx))
            .child(file_say(who, cx))
            .children(self.zoom(cx))
            .children(self.switch(change.is_some(), cx))
            .children(self.names(cx))
            .children(edit)
            .child(ask.key(keys_of::<AddSelection>(cx)))
            .child(self.more(menu, cx))
            .into_any_element()
    }

    /// Who changed the file, when the list of changes has it.
    fn who(&self, (repo, path): &Key, change: Option<&FileDiff>, cx: &App) -> &'static str {
        let Some(change) = change else { return "" };
        let new = change.status == FileStatus::Added;
        let by_claude = self.changes.read(cx).by_claude(repo, path);
        match (by_claude, new) {
            _ if self.is_dirty(&(repo.clone(), path.clone()), cx) => "You changed it",
            (true, true) => "New, by Claude",
            (true, false) => "Changed by Claude",
            (false, true) => "New",
            (false, false) => "Changed on this branch",
        }
    }

    /// An item of the menu: the menu closes, then the action runs.
    fn choice<F: Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static>(
        &self,
        cx: &Context<Self>,
        act: F,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<F> + 'static {
        let this = cx.weak_entity();
        move |_, window, cx| {
            let _ = this.update(cx, |this, cx| {
                this.top.close();
                act(this, window, cx);
                cx.notify();
            });
        }
    }

    fn open_top(&mut self, part: Part, cx: &mut Context<Self>) {
        let was = self.top.open;
        self.top.close();
        if was != Some(part) {
            self.top.open = Some(part);
        }
        cx.notify();
    }

    fn under(&self, menu: Menu, place: Place, cx: &Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.top.close();
                cx.notify();
            });
        };
        floating(place, menu, close).into_any_element()
    }

    fn more(&self, menu: Menu, cx: &mut Context<Self>) -> Div {
        let open = self.top.open == Some(Part::More);
        let menu = open.then(|| self.under(menu, Place::BelowRight, cx));
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| this.open_top(Part::More, cx));
        with_menu(Button::icon("file-more", Icon::More, "More").selected(open).on_click(toggle), menu)
    }

    /// The function or the type of the cursor. It opens the list of all the names of the file.
    fn names(&self, cx: &mut Context<Self>) -> Option<Div> {
        let file = self.file()?.read(cx);
        let names = file.names();
        if names.is_empty() {
            return None;
        }
        let here = file.name_here();
        let all = if names[0].kind == SymbolKind::Title { "Titles" } else { "Names" };
        let name = here.and_then(|here| names.get(here)).map_or_else(|| all.to_string(), |name| name.name.clone());
        let open = self.top.open == Some(Part::Names);
        let toggle = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.on_file(window, cx, |file, _, cx| {
                if file.is_dirty() {
                    file.find_names(cx);
                }
            });
            this.open_top(Part::Names, cx);
        });
        let button = FilePick::new("file-names", name, format!("{all} of the file")).code().open(open);
        let menu = open.then(|| {
            let first = here.unwrap_or_default().saturating_sub(NAMES / 2).min(names.len().saturating_sub(NAMES));
            let mut menu = Menu::new("names-menu").width(330.);
            for (index, name) in names.iter().enumerate().skip(first).take(NAMES) {
                let go = self.choice(cx, move |this, window, cx| {
                    this.on_file(window, cx, |file, window, cx| file.show_name(index, window, cx));
                });
                let line = line_number(name.line, cx);
                menu = menu.item(name.name.clone(), go).inside(name.depth).end(line).checked(here == Some(index));
            }
            self.under(menu, Place::BelowRight, cx)
        });
        Some(with_menu(button.on_click(toggle), menu).min_w_0().max_w(px(200.)))
    }

    fn file_menu(&self, key: &Key, change: Option<&FileDiff>, cx: &mut Context<Self>) -> Menu {
        let ask = self.choice(cx, |this, window, cx| {
            this.on_file(window, cx, |file, window, cx| file.attach(window, cx));
        });
        let mut menu =
            Menu::new("file-more-menu").width(260.).item("Ask Claude about this file", ask).icon(Icon::Message);
        if change.is_some() {
            let (repo, path) = key.clone();
            let see = self.choice(cx, move |this, window, cx| {
                this.wish(&Wish::Diff { repo: repo.clone(), path: Some(path.clone()) }, window, cx);
            });
            menu = menu.item("See the change", see).icon(Icon::Code);
        }
        let path = key.1.clone();
        let copy = self.choice(cx, move |_, window, cx| copy_text(path.clone(), window, cx));
        menu = menu.item("Copy the path", copy).icon(Icon::Copy);
        let is_new = change.is_some_and(|change| change.status == FileStatus::Added);
        if let Some(page) = self.page_of(key, cx).filter(|_| !is_new) {
            let open = self.choice(cx, move |_, _, cx| cx.open_url(&page));
            menu = menu.item("Open in Gitea", open).icon(Icon::External);
        }
        menu
    }

    /// The page of the file on the forge, on the branch that its folder starts from.
    fn page_of(&self, (repo, path): &Key, cx: &App) -> Option<String> {
        let replica = cx.replica();
        let slug = replica.repos.get(&repo.base())?.slug.as_ref()?;
        let forge = replica.settings.forge.url.as_ref()?;
        let branch = self.explorer.read(cx).copy.as_ref()?.base.clone()?;
        Some(format!("{}/{slug}/src/branch/{branch}/{path}", forge.trim_end_matches('/')))
    }

    /// Each folder of the path opens the list of what it has.
    fn crumbs(&self, key: &Key, cx: &mut Context<Self>) -> Div {
        let this = cx.weak_entity();
        let path = FilePath::new(key.1.clone(), move |index, _, cx| {
            let _ = this.update(cx, |this, cx| this.open_folder(index, cx));
        });
        let open = matches!(self.top.open, Some(Part::Folder(_))) && !self.top.entries.is_empty();
        let menu = open.then(|| {
            let mut menu = Menu::new("folder-menu").width(260.);
            for entry in &self.top.entries {
                let (repo, path, dir) = (key.0.clone(), entry.path.clone(), entry.dir);
                let here = key.1 == entry.path || key.1.starts_with(&format!("{}/", entry.path));
                let pick = self.choice(cx, move |this, window, cx| {
                    let (repo, path) = (repo.clone(), path.clone());
                    if dir {
                        return this.explorer.update(cx, |explorer, cx| explorer.look_in((repo, path), window, cx));
                    }
                    this.wish(&Wish::File { repo, path, at: None }, window, cx);
                });
                let icon = if entry.dir { FileIcon::folder(&entry.name, false) } else { FileIcon::of(&entry.path) };
                menu = menu.item(entry.name.clone(), pick).lead(file_icon(icon, entry.ignored)).checked(here);
            }
            self.under(menu, Place::Below, cx)
        });
        with_menu(path, menu).min_w_0()
    }

    fn open_folder(&mut self, index: usize, cx: &mut Context<Self>) {
        self.open_top(Part::Folder(index), cx);
        let (Spot::File((repo, path), _), true) = (&self.spot, self.top.open.is_some()) else { return };
        let folder = parent(path).split('/').take(index + 1).collect::<Vec<_>>().join("/");
        self.top.entries.clear();
        let answer = cx.ask(Query::Tree { repo: repo.clone(), folder });
        self.top.asking = Some(cx.spawn(async move |this, cx| {
            let Ok(Reply::Tree(entries)) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.top.entries = entries;
                cx.notify();
            });
        }));
    }

    /// Puts a file back as its last commit has it. The text that goes is in the button that takes it back.
    fn revert_file(&mut self, (repo, path): Key, window: &mut Window, cx: &mut Context<Self>) {
        let read = |rev: Option<String>| Query::File { repo: repo.clone(), path: path.clone(), rev };
        let (old, now) = (cx.ask(read(Some("HEAD".into()))), cx.ask(read(None)));
        cx.spawn_in(window, async move |this, cx| {
            let (Ok(Reply::File(old)), Ok(Reply::File(now))) = (old.await, now.await) else { return };
            let name = words::file_name(&path).to_string();
            if old.text == now.text {
                let say = |_: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    go::tell(format!("{name} is as in the last commit"), None, window, cx);
                };
                let _ = this.update_in(cx, say);
                return;
            }
            let write =
                |text: String, base: String| Command::WriteFile { repo: repo.clone(), path: path.clone(), text, base };
            let (back, undo) = (write(old.text, now.hash), write(now.text, old.hash));
            let Ok(done) = this.update(cx, |_, cx| cx.command_result(back)) else { return };
            let done = done.await;
            let _ = this.update_in(cx, |_, window, cx| match done {
                Ok(()) => go::tell(format!("{name} reverted"), Some(("Undo", Then::send(undo))), window, cx),
                Err(refusal) if refusal.code == RefusalCode::Changed => {
                    go::tell(format!("{name} changed at this moment. Try again."), None, window, cx);
                }
                Err(_) => {}
            });
        })
        .detach();
    }

    /// The bar under the code: what opens there, then what ends the work on the file or on the change.
    pub(super) fn foot(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let file = self.file().map(|file| file.read(cx));
        let dirty = file.is_some_and(|file| file.is_dirty() || file.is_saving());
        let has_foot = match &self.spot {
            Spot::Diff(_) => self.changes.read(cx).size().0 > 0,
            Spot::File(..) => dirty || file.is_some_and(|file| file.shows_text()),
            Spot::Folder(_) => false,
        };
        if !has_foot && !self.drawer.read(cx).is_open() {
            return None;
        }
        let tabs = self.drawer.update(cx, |drawer, cx| drawer.tabs(cx));
        let foot = file_foot(cx).children(tabs);
        if dirty {
            return Some(self.write_foot(foot, cx).into_any_element());
        }
        let ship = if matches!(self.spot, Spot::Diff(_)) { self.ship(cx) } else { Vec::new() };
        let language = self.drawer.read(cx).language(cx).filter(|_| ship.is_empty());
        Some(foot.child(file_say("", cx)).children(language).children(ship).into_any_element())
    }

    fn write_foot(&self, foot: Div, cx: &mut Context<Self>) -> Div {
        let branch = self.explorer.read(cx).copy.as_ref().and_then(|copy| copy.branch.clone());
        let branch = branch.unwrap_or_else(|| "a commit without a branch".into());
        let thread = self.scope.thread.as_ref().and_then(|thread| cx.replica().threads.get(thread));
        let is_main = self.scope.copy.as_ref().is_some_and(|copy| copy.base() == *copy);
        let say = match thread {
            _ if is_main => format!("You write on {branch}. A worktree keeps it apart."),
            Some(thread) if thread.status == ThreadStatus::Working => "Claude works in this worktree too.".into(),
            _ => format!("You write on {branch}."),
        };
        let discard = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.on_file(window, cx, |file, window, cx| file.discard(window, cx));
        });
        let discard = Button::new("discard", "Discard").quiet().on_click(discard);
        foot.child(file_say(say, cx).type_body()).child(discard).children(self.save_button(cx))
    }

    /// What sends the change of the worktree of a thread, or the pull request that has it.
    fn ship(&self, cx: &App) -> Vec<AnyElement> {
        let replica = cx.replica();
        let Some(thread) = self.scope.thread.as_ref().and_then(|thread| replica.threads.get(thread)) else {
            return Vec::new();
        };
        let pull = thread.delivered.as_ref().and_then(|pull| replica.pulls.get(pull));
        let has_more = self.explorer.read(cx).copy.as_ref().is_some_and(|copy| copy.dirty > 0);
        let see = pull.map(|pull| {
            let see = Button::new("see-pull", format!("Open PR #{}", pull.number)).quiet();
            see.on_click(go::go(Target::Review(pull.id.clone())))
        });
        let label = if see.is_some() { "Ship again" } else { "Ship" };
        let is_early = replica.work_of(&thread.id).is_some_and(Work::opens_pull_later);
        let ship = (!is_early && (see.is_none() || has_more))
            .then(|| Button::new("deliver", label).primary().on_click(go::open(Overlay::Deliver)));
        see.into_iter().chain(ship).map(IntoElement::into_any_element).collect()
    }
}
