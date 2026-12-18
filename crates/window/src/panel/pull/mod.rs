//! A pull request: its diff with the messages of the review, and the map of its architecture.

mod card;
mod draw;
mod files;
pub mod info;
mod join;
mod map;
mod send;
mod text;
mod writing;

pub use files::lines;
pub use join::{other_repos, treat, workspace_of};

use super::{
    PanelTab,
    diff::{DiffEvent, DiffView, Item, Note, Spot},
};
use crate::{
    client::{Ask as _, News},
    reviews::talks::Talks,
    words,
};
use card::Card;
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

#[derive(Clone, Copy, PartialEq)]
enum View {
    Diff,
    Map,
    Info,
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
    /// The user chose what the diff shows.
    chosen: bool,
    joining: bool,
    /// When the messages on hold leave. The clock of the app can be fixed, this one is not.
    leaves: Option<Instant>,
    diff: Entity<DiffView>,
    files: Entity<FilesView>,
    /// Made the first time that the user opens it.
    map: Option<Entity<MapView>>,
    /// Made the first time that the user opens the information.
    talks: Option<Entity<Talks>>,
    /// The focus of the information, which has no input.
    focus: FocusHandle,
    cards: HashMap<MessageId, Entity<Card>>,
    writing: Vec<(Spot, Entity<Writing>)>,
    general: Entity<LiveText>,
    _tick: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl PullPanel {
    /// The page of a review opens on the information. A work thread opens on the diff.
    pub fn new(pull: PullId, host: Option<ThreadId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let general = cx.replica().pulls.get(&pull).map(|pull| pull.review.general.clone()).unwrap_or_default();
        cx.new(|cx| {
            let diff = DiffView::new(draw_note(cx.weak_entity()), cx);
            diff.update(cx, |diff, _| diff.can_write(true));
            let files = FilesView::new(cx);
            let general = LiveText::new("Message général", &general, "Écrire un message général", window, cx);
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
                cx.subscribe(&general, |this: &mut Self, _, Save(text), cx| {
                    let general = Some(text.clone());
                    cx.command(Command::EditReview { pull: this.pull.clone(), general, verdict: None });
                }),
            ];
            let mut this = Self {
                pull,
                host,
                view: View::Diff,
                load: Load::Started,
                sha: String::new(),
                chosen: false,
                joining: false,
                leaves: None,
                diff,
                files,
                map: None,
                talks: None,
                focus: cx.focus_handle(),
                cards: HashMap::new(),
                writing: Vec::new(),
                general,
                _tick: Task::ready(()),
                _subscriptions: subscriptions,
            };
            if this.host.is_none() {
                this.set_view(View::Info, window, cx);
            }
            this.ask_review(cx);
            this.refresh(window, cx);
            this
        })
    }

    /// The objectives and the messages come in the replica. A pull request without a conversation has no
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
                        this.diff.update(cx, |diff, cx| diff.set_files(files, cx));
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
        let has_review = self.has_review(cx);
        if !self.chosen && has_review && !self.diff.read(cx).is_short() {
            self.show_messages(cx);
        }
        let read = pull.review.read.iter().map(|path| SharedString::from(path.clone())).collect::<HashSet<_>>();
        self.diff.update(cx, |diff, cx| diff.set_read(Some(read.clone()), cx));
        self.mark_files(read, cx);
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

    fn place_notes(&mut self, cx: &mut Context<Self>) {
        let mut notes: Vec<_> = self
            .messages(cx)
            .into_iter()
            .map(|message| {
                let anchor = &message.anchor;
                let spot = Spot { path: anchor.path.clone().into(), side: anchor.side, line: anchor.line };
                let is_lost = message.state == MessageState::Lost;
                Note { key: key_of(message), spot: (!is_lost).then_some(spot) }
            })
            .collect();
        notes.extend(self.writing.iter().map(|(spot, _)| Note { key: key_of_spot(spot), spot: Some(spot.clone()) }));
        let items = self.diff.read(cx).is_short().then(|| self.items(cx));
        self.diff.update(cx, |diff, cx| {
            diff.set_notes(notes, cx);
            if items.is_some() {
                diff.set_short(items, cx);
            }
        });
    }

    /// The messages alone: the general one, those of the objectives in the order of the diff, then the rest.
    fn items(&self, cx: &App) -> Vec<Item> {
        let order: HashMap<_, _> =
            self.diff.read(cx).files().iter().enumerate().map(|(index, file)| (file.path.clone(), index)).collect();
        let mut messages = self.messages(cx);
        messages.sort_by_key(|message| {
            (order.get(message.anchor.path.as_str()).copied().unwrap_or(usize::MAX), message.anchor.line)
        });
        let is_lost = |message: &&&ReviewMessage| message.state == MessageState::Lost;
        let is_aside = |message: &&&ReviewMessage| message.aside && !is_lost(message);
        let mut items = vec![Item::Note(GENERAL.into())];
        let main = messages.iter().filter(|message| !is_lost(message) && !is_aside(message));
        items.extend(main.map(|message| Item::Excerpt(key_of(message))));
        let mut group = |title: &'static str, group: Vec<SharedString>| {
            if !group.is_empty() {
                items.push(Item::Title(title.into()));
                items.extend(group.into_iter().map(Item::Note));
            }
        };
        group("Hors objectif", messages.iter().filter(is_aside).map(|message| key_of(message)).collect());
        group("La ligne a disparu de la PR", messages.iter().filter(is_lost).map(|message| key_of(message)).collect());
        items
    }

    fn mark_files(&self, read: HashSet<SharedString>, cx: &mut Context<Self>) {
        let mut notes: HashMap<SharedString, usize> = HashMap::new();
        for message in self.messages(cx).into_iter().filter(|message| is_ready(message)) {
            *notes.entry(message.anchor.path.clone().into()).or_default() += 1;
        }
        let messages = (self.has_review(cx) || self.diff.read(cx).is_short()).then(|| self.ready(cx));
        self.files.update(cx, |files, cx| files.set_marks(messages, notes, read, cx));
    }

    fn show_messages(&mut self, cx: &mut Context<Self>) {
        let items = self.items(cx);
        self.diff.update(cx, |diff, cx| diff.set_short(Some(items), cx));
        self.files.update(cx, |files, cx| files.set_picked(Pick::Messages, cx));
    }

    fn pick(&mut self, pick: &Pick, cx: &mut Context<Self>) {
        self.chosen = true;
        match pick {
            Pick::Messages => self.show_messages(cx),
            Pick::File(path) => self.diff.update(cx, |diff, cx| diff.reveal(path, None, cx)),
        }
    }

    /// Shows the diff, at a line if one is given. A message on this line shows where the user reads the messages.
    pub fn show(&mut self, path: Option<String>, line: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        self.set_view(View::Diff, window, cx);
        let Some(path) = path else { return };
        let is_here = |message: &&ReviewMessage| message.anchor.path == path && Some(message.anchor.line) == line;
        let message = self.messages(cx).into_iter().find(is_here).map(key_of);
        match message {
            Some(key) if self.diff.read(cx).is_short() => {
                self.diff.update(cx, |diff, cx| diff.reveal_note(&key, cx));
            }
            _ => {
                self.chosen = true;
                self.diff.update(cx, |diff, cx| diff.reveal(&path, line, cx));
            }
        }
        cx.notify();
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
                self.view = View::Diff;
                self.pick(&Pick::File(path), cx);
                self.diff.focus_handle(cx).focus(window, cx);
                cx.notify();
            }
            MapEvent::Write(spot) => {
                self.view = View::Diff;
                self.chosen = true;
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
                self.chosen = true;
                cx.command(Command::MarkRead { pull: self.pull.clone(), path: path.to_string(), read: *read });
            }
            DiffEvent::Unfold { path, block } => self.unfold(path.clone(), *block, cx),
            DiffEvent::Top(path) => {
                if !self.diff.read(cx).is_short() {
                    let pick = Pick::File(path.clone());
                    self.files.update(cx, |files, cx| files.set_picked(pick, cx));
                }
            }
            DiffEvent::Loaded => {
                let entries = files::entries(self.diff.read(cx).files());
                self.files.update(cx, |files, cx| files.set_entries(entries, cx));
                self.place_notes(cx);
                cx.notify();
            }
            DiffEvent::Left => self.chosen = true,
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

/// The message leaves with « Tout envoyer ».
fn is_ready(message: &ReviewMessage) -> bool {
    !message.aside && message.state.is_editable() && message.state != MessageState::Lost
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

impl PanelTab for PullPanel {
    fn actions(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.tab_actions(cx)
    }
}

impl Focusable for PullPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match (&self.map, self.view) {
            (Some(map), View::Map) => map.focus_handle(cx),
            (_, View::Info) => self.focus.clone(),
            _ => self.diff.focus_handle(cx),
        }
    }
}

impl Render for PullPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.pull").entered();
        self.content(window, cx)
    }
}
