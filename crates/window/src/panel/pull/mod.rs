//! A pull request: a page of sections on what the forge says of it, its review, its files and its comments. Each
//! section opens its own page: the diff, all the comments, the map of its architecture or the check before the send.

mod card;
mod comments;
mod draw;
mod files;
pub mod info;
mod join;
mod map;
mod review;
mod sections;
mod send;
mod text;
mod writing;

pub use files::lines;
pub use join::{other_repos, treat, workspace_of};
pub use send::{CONTEXT, SendReview};

gpui_kit::actions!(pull, [NextFile, PreviousFile]);

use super::{
    PanelView,
    diff::{DiffEvent, DiffView, Note, Spot},
};
use crate::{
    client::{Ask as _, News},
    reviews::talks::{Heard, Talks},
    words,
};
use card::Card;
use comments::{COMPOSER, Filter, talk_id, talk_key};
use files::{FilesView, Pick};
use map::{MapEvent, MapView, Version};
use protocol::{
    Command, FilePart, MessageId, MessageState, PullId, Query, Reply, ReviewMessage, SendState, ThreadId, file_part,
    replica::Touch,
};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};
use text::{LiveText, Save};
use ui::prelude::*;
use writing::{Done, Writing};

const GENERAL: &str = "general";
/// A shorter wait shows nothing, so the panel does not blink.
const PATIENCE: Duration = Duration::from_millis(300);

/// More pages than a user goes back.
const TRAIL: usize = 50;

#[derive(Clone, Copy, PartialEq)]
enum View {
    /// The first page: the state of the pull request, then a section for its review, its files and its comments.
    Sections,
    Files,
    Comments,
    Map,
    /// The review as it leaves, before the send.
    Review,
}

#[derive(Clone, PartialEq)]
enum Load {
    Started,
    Slow,
    Ready,
    Failed(String),
}

pub struct PullPanel {
    pull: PullId,
    /// The work thread that shows this panel. `None` on the page of the review.
    host: Option<ThreadId>,
    view: View,
    load: Load,
    /// The commit that the diff shows.
    sha: String,
    filter: Filter,
    /// The pages that the user saw, in order. `at` is the one on the screen.
    trail: Vec<View>,
    at: usize,
    /// The page of the files shows the tree of its folders.
    tree: bool,
    /// The file at the top of the diff.
    top: Option<SharedString>,
    joining: bool,
    /// When the messages on hold leave. The clock of the app can be fixed, this one is not.
    leaves: Option<Instant>,
    diff: Entity<DiffView>,
    files: Entity<FilesView>,
    /// Made the first time that the user opens it.
    map: Option<Entity<MapView>>,
    talks: Entity<Talks>,
    /// The focus of the information, which has no input.
    focus: FocusHandle,
    cards: HashMap<MessageId, Entity<Card>>,
    writing: Vec<(Spot, Entity<Writing>)>,
    general: Entity<LiveText>,
    _tick: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl PullPanel {
    /// The panel opens on the sections.
    pub fn new(pull: PullId, host: Option<ThreadId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let general = cx.replica().pulls.get(&pull).map(|pull| pull.review.general.clone()).unwrap_or_default();
        let talks = Talks::new(pull.clone(), window, cx);
        cx.new(|cx| {
            let diff = DiffView::new(draw_note(cx.weak_entity()), cx);
            diff.update(cx, |diff, _| diff.can_write(true));
            let files = FilesView::new(cx);
            let general = LiveText::new("General message", &general, "Write general message", window, cx);
            let client = cx.client();
            let subscriptions = vec![
                cx.subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| match news {
                    News::Loaded => {
                        this.ask_review(cx);
                        this.refresh(window, cx);
                    }
                    News::Touch(Touch::Pull(pull)) if pull == &this.pull => this.refresh(window, cx),
                    _ => {}
                }),
                cx.subscribe_in(&diff, window, Self::hear_diff),
                cx.subscribe(&files, |this: &mut Self, _, pick, cx| this.pick(pick, cx)),
                cx.subscribe(&talks, |this: &mut Self, _, _: &Heard, cx| {
                    this.place_notes(cx);
                    this.mark_files(cx);
                    cx.notify();
                }),
                // The discussions draw inside the diff, so a change in one draws the diff again.
                cx.observe(&talks, |this: &mut Self, _, cx| this.diff.update(cx, |_, cx| cx.notify())),
                cx.subscribe(&general, |this: &mut Self, _, Save(text), cx| {
                    let general = Some(text.clone());
                    cx.command(Command::EditReview { pull: this.pull.clone(), general, verdict: None });
                }),
            ];
            let mut this = Self {
                pull,
                host,
                view: View::Files,
                load: Load::Started,
                sha: String::new(),
                filter: Filter::All,
                trail: vec![View::Sections],
                at: 0,
                tree: false,
                top: None,
                joining: false,
                leaves: None,
                diff,
                files,
                map: None,
                talks,
                focus: cx.focus_handle(),
                cards: HashMap::new(),
                writing: Vec::new(),
                general,
                _tick: Task::ready(()),
                _subscriptions: subscriptions,
            };
            this.set_view(View::Sections, window, cx);
            this.ask_review(cx);
            this.refresh(window, cx);
            this
        })
    }

    /// The messages come in the replica. A pull request without a conversation has no
    /// other way to get them after a restart.
    fn ask_review(&self, cx: &mut Context<Self>) {
        cx.ask(Query::Review { pull: self.pull.clone() }).detach();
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
                        this.load = Load::Ready;
                        this.diff.update(cx, |diff, cx| diff.set_files(files::sorted(files), cx));
                    }
                    Ok(_) => {}
                    Err(refusal) if this.load != Load::Ready => this.load = Load::Failed(words::refusal_line(&refusal)),
                    Err(_) => {}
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
        self.watch_hold(&pull.review.send, cx);
        self.place_notes(cx);
        let read = pull.review.read.iter().map(|path| SharedString::from(path.clone())).collect::<HashSet<_>>();
        self.diff.update(cx, |diff, cx| diff.set_read(Some(read), cx));
        self.mark_files(cx);
        if let Some(map) = &self.map {
            map.update(cx, |map, cx| map.refresh(cx));
        }
        cx.notify();
    }

    fn messages<'a>(&self, cx: &'a App) -> Vec<&'a ReviewMessage> {
        cx.replica().messages_of(&self.pull)
    }

    fn ready(&self, cx: &App) -> usize {
        self.messages(cx).into_iter().filter(|message| is_ready(message)).count()
    }

    fn has_review(&self, cx: &App) -> bool {
        !self.messages(cx).is_empty() || !self.general.read(cx).value(cx).is_empty()
    }

    /// A message that the forge already shows comes from the forge, so it does not show twice.
    fn place_notes(&mut self, cx: &mut Context<Self>) {
        let talks = self.talks.read(cx).all();
        let published = comments::published(talks);
        let is_shown = |message: &&ReviewMessage| {
            !matches!(message.state, MessageState::Sent { .. }) || comments::is_on_its_way(message, &published)
        };
        let on_lines = talks.iter().filter_map(|talk| {
            let place = talk.place.as_ref()?;
            let spot = Spot { path: place.path.clone().into(), side: place.side, line: place.line };
            Some(Note { key: talk_key(talk)?, spot: Some(spot) })
        });
        let on_lines: Vec<Note> = on_lines.collect();
        let mut notes: Vec<_> = self
            .messages(cx)
            .into_iter()
            .filter(is_shown)
            .map(|message| {
                let anchor = &message.anchor;
                let spot = Spot { path: anchor.path.clone().into(), side: anchor.side, line: anchor.line };
                let is_lost = message.state == MessageState::Lost;
                Note { key: key_of(message), spot: (!is_lost).then_some(spot) }
            })
            .collect();
        notes.extend(on_lines);
        notes.extend(self.writing.iter().map(|(spot, _)| Note { key: key_of_spot(spot), spot: Some(spot.clone()) }));
        let items = (self.view == View::Comments).then(|| self.comment_items(cx));
        self.diff.update(cx, |diff, cx| {
            diff.set_notes(notes, cx);
            if items.is_some() {
                diff.set_short(items, cx);
            }
        });
    }

    fn mark_files(&self, cx: &mut Context<Self>) {
        let notes = self.file_notes(cx);
        let read = cx.replica().pulls.get(&self.pull).map(|pull| pull.review.read.clone()).unwrap_or_default();
        let read = read.into_iter().map(SharedString::from).collect();
        self.files.update(cx, |files, cx| files.set_marks(notes, read, cx));
    }

    /// Shows the comments that the filter keeps.
    fn filter_comments(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        let items = self.comment_items(cx);
        self.diff.update(cx, |diff, cx| diff.set_short(Some(items), cx));
        cx.notify();
    }

    fn pick(&mut self, Pick(path): &Pick, cx: &mut Context<Self>) {
        self.top = Some(path.clone());
        self.diff.update(cx, |diff, cx| diff.reveal(path, None, cx));
    }

    /// Shows a line of a file. Without a line, shows where the work is: the drafts to read, or the files.
    pub fn show(&mut self, path: Option<String>, line: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        match path {
            Some(path) => {
                self.open(View::Files, window, cx);
                self.diff.update(cx, |diff, cx| diff.reveal(&path, line, cx));
            }
            None if self.ready(cx) > 0 => {
                self.filter = Filter::Drafts;
                self.open(View::Comments, window, cx);
            }
            None => self.open(View::Files, window, cx),
        }
        cx.notify();
    }

    /// Shows a page, and writes it in the history.
    fn open(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        self.record(view);
        self.set_view(view, window, cx);
    }

    /// Opens a page that the user asks for, with the keyboard in it.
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

    /// Shows the file before or after the one at the top of the diff.
    fn walk_files(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (paths, at) = self.file_place(cx);
        let next = match at {
            Some(at) if back => at.checked_sub(1),
            Some(at) => Some(at + 1),
            None if back => paths.len().checked_sub(1),
            None => Some(0),
        };
        let Some(path) = next.and_then(|next| paths.get(next)).cloned() else { return };
        self.visit(View::Files, window, cx);
        self.pick(&Pick(path), cx);
        cx.notify();
    }

    /// The files of the diff, and where the one at its top is among them.
    fn file_place(&self, cx: &App) -> (Vec<SharedString>, Option<usize>) {
        let paths: Vec<SharedString> = self.diff.read(cx).files().iter().map(|file| file.path.clone()).collect();
        let at = self.top.as_ref().and_then(|top| paths.iter().position(|path| path == top));
        (paths, at)
    }

    fn open_map(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.map.is_none() {
            let map = MapView::new(self.pull.clone(), Rc::new(draw_note(cx.weak_entity())), cx);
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
            MapEvent::Module(id) => {
                let files = self.diff.read(cx).files();
                let of_part =
                    |part| files.iter().find(|file| file_part(&file.path) == part).map(|file| file.path.clone());
                let path = match id.as_str() {
                    "@tests" => of_part(FilePart::Test),
                    "@docs" => of_part(FilePart::Other),
                    id => map::file_of(id, files.iter().map(|file| file.path.as_ref()))
                        .map(|path| path.to_string().into()),
                };
                let Some(path) = path else { return };
                self.open(View::Files, window, cx);
                self.pick(&Pick(path), cx);
                self.diff.focus_handle(cx).focus(window, cx);
                cx.notify();
            }
            MapEvent::Write(spot) => {
                self.open(View::Files, window, cx);
                self.diff.update(cx, |diff, cx| diff.reveal(&spot.path, Some(spot.line), cx));
                self.write(spot, window, cx);
                cx.notify();
            }
        }
    }

    fn hear_diff(&mut self, _: &Entity<DiffView>, event: &DiffEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            DiffEvent::Write(spot) => self.write(spot, window, cx),
            DiffEvent::Read { path, read } => {
                cx.command(Command::MarkRead { pull: self.pull.clone(), path: path.to_string(), read: *read });
            }
            DiffEvent::Unfold { path, block } => self.unfold(path.clone(), *block, cx),
            DiffEvent::Top(path) => {
                if self.view == View::Files {
                    self.top = Some(path.clone());
                    self.files.update(cx, |files, cx| files.set_picked(path.clone(), cx));
                    cx.notify();
                }
            }
            DiffEvent::Loaded => {
                let entries = files::entries(self.diff.read(cx).files());
                self.files.update(cx, |files, cx| files.set_entries(entries, cx));
                self.place_notes(cx);
                cx.notify();
            }
            DiffEvent::Left => {
                self.record(View::Files);
                self.view = View::Files;
                cx.notify();
            }
            // A pull request has no block to revert: its view shows no head over the blocks.
            DiffEvent::Revert { .. } => {}
        }
    }

    fn unfold(&mut self, path: SharedString, block: u32, cx: &mut Context<Self>) {
        let Some(repo) = cx.replica().pulls.get(&self.pull).and_then(|pull| pull.repo.clone()) else { return };
        let file = cx.ask(Query::File { repo, path: path.to_string(), rev: Some(self.sha.clone()) });
        cx.spawn(async move |this, cx| {
            let Ok(Reply::File(file)) = file.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.diff.update(cx, |diff, cx| diff.unfold(&path, block, &file.text, cx));
            });
        })
        .detach();
    }

    fn write(&mut self, spot: &Spot, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, writing)) = self.writing.iter().find(|(other, _)| other == spot) {
            return writing.focus_handle(cx).focus(window, cx);
        }
        self.writing.retain(|(_, writing)| !writing.read(cx).is_empty(cx));
        let line = self.diff.read(cx).text_at(spot).unwrap_or_default();
        let writing = Writing::new(self.pull.clone(), spot.clone(), line, window, cx);
        let place = spot.clone();
        cx.subscribe_in(&writing, window, move |this, _, _: &Done, window, cx| {
            this.writing.retain(|(spot, _)| *spot != place);
            this.place_notes(cx);
            this.diff.focus_handle(cx).focus(window, cx);
        })
        .detach();
        self.writing.push((spot.clone(), writing));
        self.place_notes(cx);
    }

    /// What the diff shows for a note. A card is made the first time that it comes on screen.
    fn note(&mut self, key: &SharedString, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if key.as_ref() == GENERAL {
            return self.general_card(cx).into_any_element();
        }
        if key.as_ref() == COMPOSER {
            return self.talks.update(cx, |talks, cx| talks.composer(cx));
        }
        if let Some(id) = talk_id(key) {
            let talk = self.talks.update(cx, |talks, cx| talks.note(id, cx));
            return talk.unwrap_or_else(|| gpui_kit::Empty.into_any_element());
        }
        if let Some((_, writing)) = self.writing.iter().find(|(spot, _)| key_of_spot(spot) == *key) {
            return writing.clone().into_any_element();
        }
        let id = MessageId::from(key.as_ref());
        self.cards.entry(id.clone()).or_insert_with(|| Card::new(id, window, cx)).clone().into_any_element()
    }

    fn watch_hold(&mut self, send: &SendState, cx: &mut Context<Self>) {
        let SendState::Held { at, .. } = send else {
            self.leaves = None;
            return;
        };
        if self.leaves.is_some() {
            return;
        }
        let longest = Duration::from_secs(cx.replica().settings.review.hold_secs.into());
        self.leaves = Some(cx.background_executor().now() + at.since(cx.now()).min(longest));
        self._tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let goes_on = this.update(cx, |this, cx| {
                    cx.notify();
                    this.leaves.is_some()
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        });
    }
}

/// The message leaves with the review.
fn is_ready(message: &ReviewMessage) -> bool {
    message.state.is_editable() && message.state != MessageState::Lost
}

fn key_of(message: &ReviewMessage) -> SharedString {
    message.id.as_str().to_string().into()
}

fn key_of_spot(spot: &Spot) -> SharedString {
    format!("new {:?} {} {}", spot.side, spot.line, spot.path).into()
}

fn draw_note(panel: WeakEntity<PullPanel>) -> impl Fn(&SharedString, &mut Window, &mut App) -> AnyElement {
    move |key, window, cx| {
        let note = panel.update(cx, |panel, cx| panel.note(key, window, cx));
        note.unwrap_or_else(|_| div().into_any_element())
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
            (_, View::Sections | View::Map | View::Review) => self.focus.clone(),
            (_, View::Files | View::Comments) => self.diff.focus_handle(cx),
        }
    }
}

impl Render for PullPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.pull").entered();
        self.content(window, cx)
    }
}
