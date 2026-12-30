use super::{
    CodePanel, Wish,
    changes::Since,
    file::Way,
    keys::{self, *},
    nav::Spot,
    tree::Key,
};
use crate::{client::Ask as _, go, keys::of as keys_of, words};
use protocol::{CheckpointId, Command, DebugAction};
use ui::prelude::*;

const EXPLORER: f32 = 248.;
/// The files of the menu of the path.
const RECENT: usize = 10;

/// What the panel can show of a file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Face {
    Diff,
    File,
    Way(Way),
}

impl Face {
    fn label(self) -> &'static str {
        match self {
            Self::Diff => "Diff",
            Self::File => "File",
            Self::Way(Way::Preview) => "Preview",
            Self::Way(Way::Source) => "Source",
        }
    }
}

impl CodePanel {
    /// `+29 −2`, without the part that is zero.
    pub(super) fn counts(added: u32, removed: u32, cx: &App) -> Div {
        let c = cx.colors();
        let part = |sign: &str, count: u32, color: Hsla| {
            (count > 0).then(|| div().text_color(color).child(format!("{sign}{count}")))
        };
        let parts = [part("+", added, c.added), part("−", removed, c.removed)];
        div().row().flex_none().gap(px(4.)).type_small().children(parts.into_iter().flatten())
    }

    /// The faces of a file, if it has more than one. A file that did not change has no diff.
    pub(super) fn switch(&self, has_diff: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let way = self.file().and_then(|file| file.read(cx).way());
        let ways: &[Face] =
            if way.is_some() { &[Face::Way(Way::Preview), Face::Way(Way::Source)] } else { &[Face::File] };
        let faces: Vec<Face> = has_diff.then_some(Face::Diff).into_iter().chain(ways.iter().copied()).collect();
        let now = match self.spot {
            Spot::File(..) => way.map_or(Face::File, Face::Way),
            _ => Face::Diff,
        };
        if faces.len() < 2 {
            return None;
        }
        let selected = faces.iter().position(|face| *face == now).unwrap_or_default();
        let options = faces.iter().fold(Segmented::new("view", selected).slim(), |all, face| all.option(face.label()));
        let this = cx.weak_entity();
        let pick = move |index: usize, window: &mut Window, cx: &mut App| {
            let Some(face) = faces.get(index).copied() else { return };
            let _ = this.update(cx, |this, cx| this.switch_to(face, window, cx));
        };
        Some(options.on_pick(pick).into_any_element())
    }

    fn switch_to(&mut self, face: Face, window: &mut Window, cx: &mut Context<Self>) {
        let key = match &self.spot {
            Spot::File(key, _) => Some(key.clone()),
            _ => self.diff.read(cx).current(),
        };
        let wish = match (face, key) {
            (Face::Way(way), _) => {
                return self.on_file(window, cx, |file, window, cx| file.show_as(way, window, cx));
            }
            (Face::Diff, Some((repo, path))) => Wish::Diff { repo, path: Some(path) },
            (Face::File, Some((repo, path))) => Wish::File { repo, path, at: None },
            (_, None) => return,
        };
        self.wish(&wish, window, cx);
    }

    /// The size of an image: all of it in its place, or its real one.
    pub(super) fn zoom(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let is_full = self.file()?.read(cx).is_full(cx)?;
        let this = cx.weak_entity();
        let pick = move |index: usize, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.on_file(window, cx, |file, _, cx| file.set_full(index == 1, cx));
            });
        };
        let zoom = Segmented::new("zoom", usize::from(is_full)).option("Fit").option("100 %");
        Some(zoom.on_pick(pick).into_any_element())
    }

    fn header(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.scope.is_page() {
            return self.top(cx).into_iter().collect();
        }
        match self.spot.clone() {
            Spot::Folder(_) => Vec::new(),
            Spot::Diff(_) => {
                let (lead, pager) = (self.tree_toggle(false, cx), self.pager(cx).map(IntoElement::into_any_element));
                let bar = self.diff.update(cx, |diff, cx| diff.bar(lead, pager, cx));
                bar.or_else(|| self.no_change_bar(cx)).into_iter().chain(self.part_line(cx)).collect()
            }
            Spot::File(key, _) => {
                let changes = self.changes.read(cx);
                let who = changes.writer(&key.0, &key.1);
                let change = changes.file(&key.0, &key.1).map(|file| (file.added, file.removed));
                let counts = change.map(|(added, removed)| Self::counts(added, removed, cx));
                let bar = file_bar(cx)
                    .children(self.tree_toggle(false, cx))
                    .child(self.path(&key, change.is_some(), cx))
                    .children(self.save_button(cx))
                    .children(counts)
                    .child(file_say(who, cx).text_right())
                    .children(change.and_then(|_| self.pager(cx)))
                    .children(self.zoom(cx))
                    .children(self.switch(false, cx));
                vec![bar.into_any_element()]
            }
        }
    }

    /// Without a change, the files are the only thing to open here.
    fn no_change_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let named = self.changes.read(cx).loaded;
        Some(file_bar(cx).child(self.tree_toggle(named, cx)?).into_any_element())
    }

    /// The change on the screen is only a part of the one of the thread: which part, and the way to the whole.
    fn part_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let changes = self.changes.read(cx);
        let text = match changes.since {
            Since::Turn => "Only the last turn",
            // The switch of the explorer says it too.
            Since::Commit if !self.tree => "Only what is not in a commit",
            _ => return None,
        };
        let turn = changes.turn.clone().filter(|_| changes.since == Since::Turn && changes.size().0 > 0);
        let revert = turn.map(|checkpoint| self.revert_all(checkpoint, cx));
        let model = self.changes.clone();
        let whole = Button::new("whole-change", "Show the whole change").quiet().small();
        let whole = whole.on_click(move |_, _, cx| model.update(cx, |changes, cx| changes.set_since(Since::Start, cx)));
        let actions = revert.into_iter().chain([whole.into_any_element()]);
        Some(result_bar(text, actions, cx).into_any_element())
    }

    /// Beside a thread, the explorer waits behind this button. The page of the files always has it.
    fn tree_toggle(&self, named: bool, cx: &mut Context<Self>) -> Option<Button> {
        self.scope.thread.as_ref()?;
        let name = if self.tree { "Hide the files" } else { "Show the files" };
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.tree = !this.tree;
            cx.notify();
        });
        let button = match named {
            true => Button::new("toggle-files", name).before(Icon::Rows),
            false => Button::icon("toggle-files", Icon::Rows, name),
        };
        Some(button.small().quiet().selected(self.tree).on_click(toggle))
    }

    /// `‹ 3 of 7 ›` through the changed files.
    pub(super) fn pager(&self, cx: &mut Context<Self>) -> Option<Pager> {
        let (keys, at) = self.changed_place(cx);
        let this = cx.weak_entity();
        let step = move |back: bool, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.walk_changes(back, window, cx));
        };
        let pager = Pager::new("changed-file", "file", at, keys.len());
        let pager = pager.keys(keys_of::<PreviousFile>(cx), keys_of::<NextFile>(cx)).on_step(step);
        (keys.len() > 1).then_some(pager)
    }

    /// Puts the files of the last turn back as they were before it, after a confirmation.
    pub(super) fn revert_all(&self, checkpoint: CheckpointId, cx: &mut Context<Self>) -> AnyElement {
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.reverting = !this.reverting;
            cx.notify();
        });
        let menu = self.reverting.then(|| {
            let this = cx.weak_entity();
            let done = this.clone();
            let close = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.reverting = false;
                    cx.notify();
                });
            };
            let menu = Menu::new("revert-menu")
                .width(330.)
                .title("Files go back to before this turn")
                .item("Revert all", move |_, _, cx| {
                    cx.command(Command::Restore { checkpoint: checkpoint.clone() });
                    let _ = done.update(cx, |this, cx| {
                        this.reverting = false;
                        cx.notify();
                    });
                })
                .icon(Icon::Restore)
                .detail("Conversation stays. Claude gets the file list.");
            floating(Place::BelowRight, menu, close)
        });
        let button = Button::new("revert-turn", "Revert all").small().quiet().on_click(toggle);
        with_menu(button, menu).into_any_element()
    }

    /// The name of the file. It opens the list of the files that the user had before.
    fn path(&self, (repo, path): &Key, has_change: bool, cx: &mut Context<Self>) -> AnyElement {
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.recent = !this.recent;
            cx.notify();
        });
        let name = FilePick::new("path", words::file_name(path).to_string(), format!("{path}. Recent files"))
            .path(path.clone())
            .open(self.recent)
            .on_click(toggle);
        let menu = self.recent.then(|| {
            let this = cx.weak_entity();
            let close = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.recent = false;
                    cx.notify();
                });
            };
            let mut menu = self.recent_menu(cx);
            if has_change {
                let (repo, path) = (repo.clone(), path.clone());
                let see = cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.wish(&Wish::Diff { repo: repo.clone(), path: Some(path.clone()) }, window, cx);
                });
                menu = menu.item("See the change", see).icon(Icon::Code).apart();
            }
            floating(Place::Below, menu, close)
        });
        with_menu(name, menu).min_w_0().into_any_element()
    }

    fn recent_menu(&self, cx: &mut Context<Self>) -> Menu {
        let mut menu = Menu::new("recent").width(300.).title("Recent files");
        for key in self.nav.files().into_iter().take(RECENT) {
            let open = self.files.iter().find(|open| open.key == key);
            let dirty = open.is_some_and(|open| open.view.read(cx).is_dirty());
            let here = matches!(&self.spot, Spot::File(shown, _) if *shown == key);
            let folder = key.1.rsplit_once('/').map_or("", |(folder, _)| folder);
            let state = if dirty { "unsaved" } else { "" };
            let detail = words::join([folder.to_string(), state.to_string()]);
            let name = words::file_name(&key.1).to_string();
            let open = cx.listener(move |this, _: &ClickEvent, window, cx| {
                let (repo, path) = key.clone();
                this.wish(&Wish::File { repo, path, at: None }, window, cx);
            });
            menu = menu.item(name, open).checked(here);
            if !detail.is_empty() {
                menu = menu.detail(detail);
            }
        }
        menu
    }

    /// Only for a text that is not on the disk yet.
    pub(super) fn save_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let file = self.file()?.read(cx);
        if !file.is_dirty() && !file.is_saving() {
            return None;
        }
        let save = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.on_file(window, cx, |file, window, cx| file.save(window, cx));
        });
        let button = Button::new("save", "Save").key(keys_of::<Save>(cx)).disabled(file.is_stuck());
        let button = if self.scope.is_page() { button.primary() } else { button.small() };
        Some(button.on_click(save).into_any_element())
    }

    fn content(&self) -> AnyView {
        match (&self.spot, self.file(), &self.folder) {
            (Spot::File(..), Some(file), _) => file.clone().into(),
            (Spot::Folder(_), _, Some((_, folder, _))) => folder.clone().into(),
            _ => self.diff.clone().into(),
        }
    }

    /// The keys of the panel. They act on the file that shows, wherever the keyboard is.
    pub(super) fn with_keys(&self, root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        macro_rules! file {
            ($root:expr, $on:ident, $($action:ident $method:ident),* $(,)?) => {
                $root$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                    this.$on(window, cx, |file, window, cx| file.$method(window, cx));
                })))*
            };
        }
        macro_rules! debug {
            ($root:expr, $($action:ident $step:ident),* $(,)?) => {
                $root$(.on_action(cx.listener(|this, _: &$action, _, cx| this.debug(DebugAction::$step, cx))))*
            };
        }
        let root = file![root, on_file, Save save, GoLine go_line];
        let root = file![
            root,
            on_text,
            Definition definition,
            About about,
            References references,
            Rename rename,
            Fixes fixes,
            NextProblem next_problem,
            PreviousProblem previous_problem,
            Breakpoint toggle_breakpoint,
            RunTest run_here,
        ];
        let root = debug![
            root,
            DebugPause Pause,
            DebugOver StepOver,
            DebugIn StepIn,
            DebugOut StepOut,
            DebugStop Stop,
        ];
        root.on_action(cx.listener(|this, _: &DebugGo, window, cx| this.debug_go(window, cx)))
            .on_action(cx.listener(|this, _: &go::Close, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &go::Back, window, cx| {
                if !this.step(true, window, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &Forward, window, cx| {
                this.step(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextFile, window, cx| this.walk_changes(false, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousFile, window, cx| this.walk_changes(true, window, cx)))
            .on_action(cx.listener(|this, _: &go::AddSelection, window, cx| {
                this.on_file(window, cx, |file, window, cx| file.attach(window, cx));
            }))
    }
}

impl Render for CodePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.code").entered();
        self.seen = true;
        let c = *cx.colors();
        let full = || StyleRefinement::default().size_full();
        let header = self.header(cx);
        let server = self.server_line(cx);
        let open = self.drawer.read(cx).is_open();
        let has_drawer = open || self.file().is_none_or(|file| file.read(cx).has_lines());
        let drawer = StyleRefinement::default().flex_none().w_full().h(px(self.drawer.read(cx).height()));
        let drawer = AnyView::from(self.drawer.clone()).cached(drawer);
        let explorer = div()
            .flex_none()
            .w(px(EXPLORER))
            .h_full()
            .border_r_1()
            .border_color(c.line)
            .child(AnyView::from(self.explorer.clone()).cached(full()));
        let work = div()
            .col()
            .fill()
            .h_full()
            .children(header)
            .children(server)
            .child(div().flex_1().min_h_0().overflow_hidden().child(self.content().cached(full())));
        if self.scope.is_page() {
            return work.size_full().children(open.then_some(drawer)).children(self.foot(cx)).into_any_element();
        }
        let root = div()
            .id("code")
            .key_context(keys::CONTEXT)
            .track_focus(&self.focus)
            .col()
            .size_full()
            .child(div().flex().flex_1().min_h_0().when(self.tree, |el| el.child(explorer)).child(work))
            .children(has_drawer.then_some(drawer));
        self.with_keys(root, cx).into_any_element()
    }
}
