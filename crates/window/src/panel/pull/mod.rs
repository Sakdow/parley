//! A pull request: what the forge says of it, the review that Claude makes with the user, its files and its map. Each
//! one is a tab.

mod card;
mod check;
mod choose;
mod commits;
mod cost;
mod draw;
mod files;
pub mod info;
mod join;
mod kind;
mod launch;
mod map;
mod menu;
mod notes;
mod read;
mod send;
mod tabs;
mod text;
mod writing;

pub use join::{join_menu, other_repos, workspace_of};
pub use launch::words_of;
pub use menu::OpenMenu;
pub use send::{CONTEXT, SendReview};

gpui_kit::actions!(pull, [NextFile, PreviousFile]);

use super::{
    PanelView,
    diff::{DiffEvent, DiffView, Spot},
};
use crate::{
    client::{Ask as _, News},
    go,
    reviews::talks::{Heard, Talks},
    words,
};
use card::Card;
use choose::Choose;
use commits::Commits;
use files::{FilesView, Pick};
use launch::Launch;
use map::{MapEvent, MapView};
use protocol::{
    Command, MessageId, Pull, PullId, Query, Reply, ReviewMessage, ReviewPhase, ReviewStand, SendState, ThreadId,
    replica::Touch,
};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
use tabs::View;
use text::{LiveText, Save};
use ui::prelude::*;
use writing::Writing;

/// A shorter wait shows nothing, so the panel does not blink.
const PATIENCE: Duration = Duration::from_millis(300);
/// More pages than a user goes back.
const TRAIL: usize = 50;

#[derive(Clone, PartialEq)]
enum Load {
    Started,
    Slow,
    Ready,
    Failed(String),
}

/// The menus of the panel itself. The page and each comment have their own.
#[derive(Clone, PartialEq)]
enum Shown {
    Filter,
    /// The thread of a work that takes the review.
    Join,
    /// The person who gets the request, from the facts.
    Reader,
    /// The same from the card at the top.
    FirstReader,
}

/// The user opened a tab or a file of the pull request.
pub struct Visited;

pub struct PullPanel {
    pull: PullId,
    /// The work thread that shows this panel. `None` on the page of the pull request.
    host: Option<ThreadId>,
    view: View,
    /// The user chose a tab, or the comments are here. Until then the panel opens the one where the review is.
    touched: bool,
    load: Load,
    /// Why the files of the last commit did not come. The ones on the screen are older.
    late: Option<String>,
    /// The commit that the diff shows.
    sha: String,
    /// The tabs that the user saw, in order. `at` is the one on the screen.
    trail: Vec<View>,
    at: usize,
    /// The tree of the files. `None` follows the width.
    tree: Option<bool>,
    /// Something else takes the width of the tree.
    narrow: bool,
    /// The file on the screen.
    file: Option<SharedString>,
    choose: Choose,
    /// The card that starts a pass, while the tab of the reading needs it.
    launch: Option<Entity<Launch>>,
    /// The user wants a new pass over a review that Claude read already.
    again: bool,
    /// The lines of the reading that the user opened.
    unfolded: HashSet<usize>,
    menu: OpenMenu<Shown>,
    /// When the review leaves. The clock of the app can be fixed, this one is not.
    leaves: Option<Instant>,
    /// Claude reads or the review leaves, so the times move.
    ticks: bool,
    diff: Entity<DiffView>,
    files: Entity<FilesView>,
    /// Made the first time that the user opens it.
    map: Option<Entity<MapView>>,
    talks: Entity<Talks>,
    commits: Entity<Commits>,
    /// The focus of the tabs that have no list of their own.
    focus: FocusHandle,
    cards: HashMap<MessageId, Entity<Card>>,
    writing: Vec<(Spot, Entity<Writing>)>,
    /// The review leaves once the comments of the open boxes are in it.
    sends: bool,
    /// The request to answer the comments is on its way.
    addressing: bool,
    general: Entity<LiveText>,
    _tick: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Visited> for PullPanel {}

impl PullPanel {
    pub fn new(pull: PullId, host: Option<ThreadId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let general = cx.replica().pulls.get(&pull).map(|pull| pull.review.general.clone()).unwrap_or_default();
        let talks = Talks::new(pull.clone(), window, cx);
        let commits = Commits::new(pull.clone(), window, cx);
        cx.new(|cx| {
            let diff = DiffView::new(draw_note(cx.weak_entity()), cx);
            diff.update(cx, |diff, _| {
                diff.can_write(true);
                diff.set_alone(true);
            });
            let files = FilesView::new(cx);
            let general = LiveText::new("General message", &general, "Nothing on top of the comments", window, cx);
            let client = cx.client();
            let subscriptions = vec![
                cx.subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| match news {
                    News::Loaded => {
                        this.ask_review(window, cx);
                        this.refresh(window, cx);
                    }
                    News::Touch(Touch::Pull(pull)) if pull == &this.pull => this.refresh(window, cx),
                    News::Touch(Touch::Shell) => cx.notify(),
                    // What Claude reads comes through its conversation.
                    News::Touch(Touch::Thread(_)) if this.view == View::Read => cx.notify(),
                    _ => {}
                }),
                cx.subscribe_in(&diff, window, Self::hear_diff),
                // The comments show the lines of the diff, and its colors come later.
                cx.observe(&diff, |this: &mut Self, _, cx| {
                    if this.view == View::Comments {
                        cx.notify();
                    }
                }),
                cx.subscribe(&files, |this: &mut Self, _, pick, cx| this.pick(pick, cx)),
                cx.subscribe_in(&talks, window, |this: &mut Self, _, _: &Heard, window, cx| {
                    this.place_notes(window, cx);
                    this.mark_files(cx);
                    cx.notify();
                }),
                // The discussions draw inside the diff, so a change in one draws the diff again.
                cx.observe(&talks, |this: &mut Self, _, cx| this.diff.update(cx, |_, cx| cx.notify())),
                cx.subscribe(&general, |this: &mut Self, _, Save(text), cx| {
                    let general = Some(text.clone());
                    cx.command(Command::EditReview { pull: this.pull.clone(), general, verdict: None });
                }),
                cx.observe(&general, |_, _, cx| cx.notify()),
                // The head of the page waits for the end of a merge.
                cx.observe(&commits, |_, _, cx| cx.notify()),
            ];
            let mut this = Self {
                pull,
                host,
                view: View::Files,
                touched: false,
                load: Load::Started,
                late: None,
                sha: String::new(),
                trail: vec![View::Pull],
                at: 0,
                tree: None,
                narrow: false,
                file: None,
                choose: Choose::default(),
                launch: None,
                again: false,
                unfolded: HashSet::new(),
                menu: OpenMenu::new(cx),
                leaves: None,
                ticks: false,
                diff,
                files,
                map: None,
                talks,
                commits,
                focus: cx.focus_handle(),
                cards: HashMap::new(),
                writing: Vec::new(),
                sends: false,
                addressing: false,
                general,
                _tick: Task::ready(()),
                _subscriptions: subscriptions,
            };
            let home = this.home(cx);
            this.trail = vec![home];
            this.set_view(home, window, cx);
            this.ask_review(window, cx);
            this.refresh(window, cx);
            this
        })
    }

    /// The messages come in the replica. A pull request without a conversation has no
    /// other way to get them after a restart.
    fn ask_review(&self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = cx.ask(Query::Review { pull: self.pull.clone() });
        cx.spawn_in(window, async move |this, cx| {
            let is_here = answer.await.is_ok();
            let _ = this.update_in(cx, |this, window, cx| {
                if is_here {
                    this.refresh(window, cx);
                    this.touched = true;
                }
            });
        })
        .detach();
    }

    fn load_diff(&mut self, cx: &mut Context<Self>) {
        if self.load != Load::Ready {
            self.load = Load::Started;
        }
        let diff = cx.ask(Query::PullDiff { pull: self.pull.clone() });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = this.update(cx, |this, cx| {
                if this.load == Load::Started {
                    this.load = Load::Slow;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let answer = diff.await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(Reply::Diff(files)) => {
                        (this.load, this.late) = (Load::Ready, None);
                        this.diff.update(cx, |diff, cx| diff.set_files(files::sorted(files), cx));
                    }
                    Ok(_) => {}
                    Err(refusal) if this.load != Load::Ready => this.load = Load::Failed(words::refusal_line(&refusal)),
                    Err(refusal) => this.late = Some(words::refusal_line(&refusal)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes what changed in the replica.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pull) = cx.replica().pulls.get(&self.pull).cloned() else { return cx.notify() };
        if self.sha != pull.head.sha {
            self.sha.clone_from(&pull.head.sha);
            self.load_diff(cx);
        }
        self.general.update(cx, |general, cx| general.sync(&pull.review.general, window, cx));
        for card in self.cards.values() {
            card.update(cx, |card, cx| card.sync(window, cx));
        }
        self.watch_time(&pull, cx);
        if pull.phase() == ReviewPhase::Reading {
            (self.again, self.launch) = (false, None);
        }
        let home = self.home(cx);
        if !self.touched && home != self.view {
            self.trail = vec![home];
            self.at = 0;
            self.set_view(home, window, cx);
        }
        self.make_launch(window, cx);
        self.place_notes(window, cx);
        let read = pull.review.read.iter().map(|path| SharedString::from(path.clone())).collect::<HashSet<_>>();
        self.diff.update(cx, |diff, cx| diff.set_read(Some(read), cx));
        self.mark_files(cx);
        if let Some(map) = &self.map {
            map.update(cx, |map, cx| map.refresh(cx));
        }
        cx.notify();
    }

    /// The commits are on their way to the base, so the page does not say yet that it is merged.
    pub fn is_merging(&self, cx: &App) -> bool {
        self.commits.read(cx).is_merging()
    }

    /// The user wrote something here that did not leave.
    pub fn is_written(&self, cx: &App) -> bool {
        self.general.read(cx).is_written(cx)
            || self.writing.iter().any(|(_, writing)| !writing.read(cx).is_empty(cx))
            || self.cards.values().any(|card| card.read(cx).is_written(cx))
            || self.talks.read(cx).is_written(cx)
            || self.launch.as_ref().is_some_and(|launch| launch.read(cx).is_written(cx))
    }

    fn shown<'a>(&self, cx: &'a App) -> Option<&'a Pull> {
        cx.replica().pulls.get(&self.pull)
    }

    fn stand(&self, cx: &App) -> Option<ReviewStand> {
        Some(cx.replica().stand_of_review(self.shown(cx)?))
    }

    fn messages<'a>(&self, cx: &'a App) -> Vec<&'a ReviewMessage> {
        cx.replica().messages_by_weight(&self.pull)
    }

    /// The file on the screen, in the diff and in the tree.
    fn open_file(&mut self, path: SharedString, cx: &mut Context<Self>) {
        self.file = Some(path.clone());
        self.diff.update(cx, |diff, cx| diff.show_alone(&path, cx));
        self.files.update(cx, |files, cx| files.set_picked(path, cx));
        cx.notify();
    }

    fn pick(&mut self, Pick(path): &Pick, cx: &mut Context<Self>) {
        self.open_file(path.clone(), cx);
    }

    /// The first file with a comment, then the first file.
    fn first_file(&self, cx: &App) -> Option<SharedString> {
        let files = self.diff.read(cx).files();
        let is_here = |path: &str| files.iter().any(|file| *file.path == *path);
        let commented = self.messages(cx).into_iter().map(|message| &message.anchor.path).find(|path| is_here(path));
        commented.map(|path| path.clone().into()).or_else(|| Some(files.first()?.path.clone()))
    }

    /// Shows a line of a file. Without a file, shows the tab where the review is.
    pub fn show(&mut self, path: Option<String>, line: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        match path {
            Some(path) => {
                self.open(View::Files, window, cx);
                self.diff.update(cx, |diff, cx| diff.reveal(&path, line, cx));
                self.open_file(path.into(), cx);
            }
            None => {
                let home = self.home(cx);
                self.open(home, window, cx);
            }
        }
    }

    /// Shows a tab, and writes it in the history.
    fn open(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        self.touched = true;
        self.record(view);
        self.set_view(view, window, cx);
        cx.emit(Visited);
    }

    /// Opens a tab that the user asks for, with the keyboard in it.
    fn visit(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        self.open(view, window, cx);
        self.focus_handle(cx).focus(window, cx);
    }

    fn record(&mut self, view: View) {
        if self.trail.get(self.at) == Some(&view) {
            return;
        }
        self.trail.truncate(self.at + 1);
        self.trail.push(view);
        if self.trail.len() > TRAIL {
            self.trail.remove(0);
        }
        self.at = self.trail.len() - 1;
    }

    pub(crate) fn can_step(&self, back: bool) -> bool {
        if back { self.at > 0 } else { self.at + 1 < self.trail.len() }
    }

    /// Goes to the page before or after in the history. Tells whether there was one.
    pub(crate) fn step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let at = if back { self.at.checked_sub(1) } else { Some(self.at + 1) };
        let Some((at, view)) = at.and_then(|at| Some((at, *self.trail.get(at)?))) else { return false };
        self.at = at;
        self.set_view(view, window, cx);
        self.focus_handle(cx).focus(window, cx);
        true
    }

    /// The files follow each other without an end.
    pub(crate) fn walk_files(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (paths, at) = self.file_place(cx);
        let count = paths.len();
        if count == 0 {
            return;
        }
        let next = match at.filter(|_| self.view == View::Files) {
            Some(at) if back => (at + count - 1) % count,
            Some(at) => (at + 1) % count,
            None => at.unwrap_or_default(),
        };
        if self.view != View::Files {
            self.visit(View::Files, window, cx);
        }
        self.open_file(paths[next].clone(), cx);
    }

    /// The files of the diff, and where the one on the screen is among them.
    fn file_place(&self, cx: &App) -> (Vec<SharedString>, Option<usize>) {
        let paths: Vec<SharedString> = self.diff.read(cx).files().iter().map(|file| file.path.clone()).collect();
        let at = self.file.as_ref().and_then(|file| paths.iter().position(|path| path == file));
        (paths, at)
    }

    /// The conversation beside the page takes the width of the tree.
    pub fn set_narrow(&mut self, narrow: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.narrow, narrow) != narrow {
            cx.notify();
        }
    }

    fn has_tree(&self) -> bool {
        self.tree.unwrap_or(self.host.is_none() && !self.narrow)
    }

    fn open_map(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.map.is_none() {
            let map = MapView::new(self.pull.clone(), window, cx);
            cx.subscribe_in(&map, window, Self::hear_map).detach();
            self.map = Some(map);
        }
    }

    fn hear_map(&mut self, _: &Entity<MapView>, event: &MapEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            MapEvent::Line { path, line } => {
                self.show(Some(path.clone()), Some(*line), window, cx);
                self.diff.focus_handle(cx).focus(window, cx);
            }
            MapEvent::File(path) => {
                self.open(View::Files, window, cx);
                self.open_file(path.clone().into(), cx);
                self.diff.focus_handle(cx).focus(window, cx);
            }
            MapEvent::Comment(id) => self.read_comment(id, window, cx),
            MapEvent::Late => cx.notify(),
            MapEvent::Write(spot) => {
                self.show(Some(spot.path.to_string()), Some(spot.line), window, cx);
                self.write(spot, window, cx);
                cx.notify();
            }
        }
    }

    fn hear_diff(&mut self, _: &Entity<DiffView>, event: &DiffEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            DiffEvent::Write(spot) => self.write(spot, window, cx),
            DiffEvent::Read { path, read } => self.mark_read(path, *read, cx),
            DiffEvent::Unfold { path, block } => self.unfold(path.clone(), *block, cx),
            DiffEvent::Loaded => {
                let entries = files::entries(self.diff.read(cx).files());
                self.files.update(cx, |files, cx| files.set_entries(entries, cx));
                let (_, at) = self.file_place(cx);
                if let Some(path) = self.first_file(cx).filter(|_| at.is_none()) {
                    self.open_file(path, cx);
                }
                self.place_notes(window, cx);
                cx.notify();
            }
            // One file shows at a time, and a pull request has no block to revert.
            DiffEvent::Revert { .. } => {}
        }
    }

    fn mark_read(&self, path: &SharedString, read: bool, cx: &mut Context<Self>) {
        cx.command(Command::MarkRead { pull: self.pull.clone(), path: path.to_string(), read });
    }

    /// The times move while Claude reads and before the review leaves.
    fn watch_time(&mut self, pull: &Pull, cx: &mut Context<Self>) {
        let held = [Some(&pull.review.send), pull.review.end.as_ref().map(|end| &end.state)];
        let held = held.into_iter().flatten().find_map(|send| match send {
            SendState::Held { at } => Some(*at),
            _ => None,
        });
        match held {
            None => self.leaves = None,
            Some(at) if self.leaves.is_none() => {
                let longest = Duration::from_secs(cx.replica().settings.review.hold_secs.into());
                self.leaves = Some(cx.background_executor().now() + at.since(cx.now()).min(longest));
            }
            Some(_) => {}
        }
        let ticks = held.is_some() || pull.phase() == ReviewPhase::Reading;
        if std::mem::replace(&mut self.ticks, ticks) || !ticks {
            return;
        }
        self._tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let goes_on = this.update(cx, |this, cx| {
                    cx.notify();
                    this.ticks
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        });
    }

    /// The seconds before the review leaves, or before the merge.
    fn seconds(&self, cx: &App) -> u64 {
        let left = self.leaves.map(|at| at.saturating_duration_since(cx.background_executor().now()));
        left.map_or(0, |left| left.as_secs_f32().ceil() as u64).max(1)
    }

    /// Escape closes the menu before the panel.
    fn close(&mut self, _: &go::Close, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.close(window, cx) { cx.notify() } else { cx.propagate() }
    }

    fn toggle_menu(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        self.menu.toggle(shown, window, cx);
        cx.notify();
    }

    fn floating(&self, shown: &Shown, place: Place, menu: Menu, cx: &mut Context<Self>) -> Option<AnyElement> {
        let this = cx.weak_entity();
        self.menu.is(shown).then(|| {
            floating(place, menu, move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.menu.close(window, cx);
                    cx.notify();
                });
            })
            .into_any_element()
        })
    }
}

fn draw_note(panel: WeakEntity<PullPanel>) -> impl Fn(&SharedString, &mut Window, &mut App) -> AnyElement {
    move |key, window, cx| {
        let note = panel.update(cx, |panel, cx| panel.note(key, window, cx));
        note.unwrap_or_else(|_| gpui_kit::Empty.into_any_element())
    }
}

impl PanelView for PullPanel {
    fn actions(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.head_actions(cx)
    }
}

impl Focusable for PullPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match (&self.map, self.view) {
            (Some(map), View::Map) => map.focus_handle(cx),
            (_, View::Files) => self.diff.focus_handle(cx),
            _ => self.focus.clone(),
        }
    }
}

impl Render for PullPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.pull").entered();
        self.content(window, cx)
    }
}
