//! A conversation: the messages, the work of Claude, the question that waits and the message to write.

mod agents;
mod changes;
mod ci;
mod command;
pub mod composer;
mod decision;
mod did;
mod dock;
mod draw;
mod drops;
pub(crate) mod find;
mod flight;
mod given;
mod knows;
mod limit;
mod login;
mod moved;
pub mod part;
mod pause;
mod pieces;
mod plan;
pub(crate) mod progress;
mod queue;
mod remote;
pub(crate) mod result;
mod resume;
mod review;
pub(crate) mod rewind;
mod stem;
mod summary;
mod texts;
mod waits;
pub(crate) mod work;

pub use decision::finding;

use crate::{
    client::{Ask as _, News, THREAD_PAGE, about},
    health::Health,
};
use composer::{Composer, ComposerEvent};
use gpui_kit::component::{scroll::Scrollbar, text::TextViewState};
use pieces::{Piece, Shows};
use protocol::{
    Answer, Command, Decision, DecisionKind, Detail, Live, Outgoing, PullId, Query, Remote, Reply, SendWhen, StepId,
    Thread, ThreadId, TurnId,
};
use result::ResultView;
use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};
use texts::Texts;
use ui::{pixel::spot, prelude::*};

/// The pixels that the list draws above and below the visible part.
const OVERDRAW: f32 = 600.;
/// The results that a thread keeps before it drops those of the far pieces, and how near the others are.
const KEPT_RESULTS: usize = 200;
const NEAR_PIECES: usize = 40;

/// What a conversation says beside the page of its review.
#[derive(Debug, Clone, Copy)]
pub struct BesideReview {
    /// The empty message box.
    pub hint: &'static str,
    /// The conversation where the user asked nothing yet.
    pub silent: &'static str,
}

pub struct ThreadView {
    id: ThreadId,
    list: ListState,
    pieces: Vec<Piece>,
    prose: Texts<StepId, Entity<TextViewState>>,
    /// The messages of the user, as texts that the mouse can select.
    sent: Texts<TurnId, Entity<TextViewState>>,
    live: Option<(TurnId, Entity<TextViewState>)>,
    progress: progress::Progress,
    editing: Option<queue::Editing>,
    /// The groups of steps and the cards that the user opened.
    opened: HashSet<(u32, u32)>,
    /// The pull requests whose checks show under their line.
    checks: HashSet<PullId>,
    steps: HashSet<StepId>,
    results: HashMap<StepId, Shown>,
    /// The older steps that the user asked for, in a group that shows only its last ones.
    older: HashMap<(u32, u32), usize>,
    joined_open: bool,
    /// The message whose menu is open, and the point of the right click that opened it.
    menu: Option<(u32, Option<Point<Pixels>>)>,
    menu_focus: FocusHandle,
    remote_menu: bool,
    back: Option<rewind::Back>,
    /// The new text of a message on its way to the engine, with the turn that it replaces.
    rerun: Option<(TurnId, String)>,
    back_focus: FocusHandle,
    /// The thread that the engine makes from a message of this one. It opens once it exists.
    branch: Option<ThreadId>,
    /// What the engine said about a repository whose folder is gone. `None` while it looks.
    moved: HashMap<protocol::RepoId, Option<protocol::MovedRepo>>,
    pub composer: Entity<Composer>,
    health: Entity<Health>,
    picked: Vec<u32>,
    /// The choices of an answer that the engine refused.
    returned: Option<(protocol::DecisionId, Vec<u32>)>,
    /// The user answers the question in their own words.
    own_answer: bool,
    asked: Option<protocol::DecisionId>,
    /// A server of tools that Claude uses failed.
    broken_tool: bool,
    loading: bool,
    find: Option<find::Find>,
    /// The page of a work shows one step of the conversation at a time.
    part: Option<part::Part>,
    /// The part that was open at the first word of the message, while another one is open.
    addressed: Option<Shows>,
    /// The conversation is beside the page of its review.
    review: Option<BesideReview>,
    /// What the user asked with the button that pauses Claude.
    wish: Option<pause::Wish>,
    /// A file that the user carries over the page.
    carry: Option<drops::Carry>,
    /// The pictures of the messages, by their place in the message.
    pictures: Texts<(TurnId, usize), Entity<Attached>>,
    flight: Option<flight::Flight>,
    answered: Option<flight::Answered>,
    /// The summaries whose messages show.
    unfolded: HashSet<u32>,
    was_reading: bool,
    summary_comes: Option<Instant>,
    trunk: stem::Trunk,
    merge: Option<stem::Merge>,
    _news: Subscription,
    _composer: Subscription,
    _shown: Subscription,
}

/// A result under the line of its tool.
struct Shown {
    view: Entity<ResultView>,
    /// The piece that the log drew it in.
    index: usize,
}

impl ThreadView {
    pub fn id(&self) -> &ThreadId {
        &self.id
    }

    pub fn new(id: ThreadId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let composer = Composer::new(Some(id.clone()), window, cx);
            composer.update(cx, |composer, _| composer.set_bare());
            let client = cx.client();
            client.update(cx, |client, _| client.show(&id));
            let shown = cx.on_release({
                let (client, id) = (client.downgrade(), id.clone());
                move |_, cx| drop(client.update(cx, |client, _| client.hide(&id)))
            });
            let mut this = Self {
                list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
                pieces: Vec::new(),
                prose: Texts::default(),
                sent: Texts::default(),
                live: None,
                progress: progress::Progress::default(),
                editing: None,
                opened: HashSet::new(),
                checks: HashSet::new(),
                steps: HashSet::new(),
                results: HashMap::new(),
                older: HashMap::new(),
                joined_open: true,
                menu: None,
                menu_focus: cx.focus_handle(),
                remote_menu: false,
                back: None,
                rerun: None,
                back_focus: cx.focus_handle(),
                branch: None,
                moved: HashMap::new(),
                health: Health::new(cx),
                picked: Vec::new(),
                returned: None,
                own_answer: false,
                asked: None,
                broken_tool: false,
                loading: false,
                find: None,
                part: None,
                addressed: None,
                review: None,
                wish: None,
                carry: None,
                pictures: Texts::default(),
                flight: None,
                answered: None,
                unfolded: HashSet::new(),
                was_reading: false,
                summary_comes: None,
                trunk: stem::Trunk::default(),
                merge: None,
                _news: cx
                    .subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| this.hear(news, window, cx)),
                _composer: cx
                    .subscribe_in(&composer, window, |this, _, event, window, cx| this.send(event, window, cx)),
                composer,
                _shown: shown,
                id,
            };
            this.list.set_follow_mode(FollowMode::Tail);
            // The replica keeps an open thread up to date.
            if !cx.replica().open.contains_key(&this.id) {
                this.load(None, cx);
            }
            this.learn(cx);
            this.refresh(cx);
            this
        })
    }

    fn load(&mut self, before: Option<u32>, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.loading, true) {
            return;
        }
        let page = cx.ask(Query::Thread { thread: self.id.clone(), before, limit: THREAD_PAGE });
        cx.spawn(async move |this, cx| {
            let _ = page.await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                this.refresh(cx);
            });
        })
        .detach();
    }

    fn learn(&mut self, cx: &mut Context<Self>) {
        let equipment = cx.ask(Query::Equipment { thread: self.id.clone() });
        cx.spawn(async move |this, cx| {
            let Ok(Reply::Equipment(equipment)) = equipment.await else { return };
            let failed = |server: &protocol::Server| matches!(server.status, protocol::ServerStatus::Failed { .. });
            let broken = equipment.servers.iter().any(|server| server.on && failed(server));
            let _ = this.update(cx, |this, cx| {
                if this.broken_tool != broken {
                    this.broken_tool = broken;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        if self.branch.is_some() && matches!(news, News::Touch(_) | News::Loaded) {
            self.open_branch(window, cx);
        }
        match news {
            News::Live(live) => match &**live {
                Live::Text { thread, turn, text } if *thread == self.id => self.hear_text(turn, text, cx),
                Live::Trouble { thread: Some(thread), .. } if *thread == self.id => self.not_rerun(window, cx),
                _ => {}
            },
            News::Loaded => {
                self.loading = false;
                self.load(None, cx);
            }
            News::Touch(protocol::replica::Touch::Pull(pull)) => self.pull_moved(pull, window, cx),
            News::Returned(thread) if *thread == self.id => {
                self.composer.update(cx, |composer, cx| composer.take_back(window, cx));
            }
            news if about(news, &self.id) => {
                self.refresh_with(window, cx);
                self.settle_pause(cx);
                self.keep_edit(window, cx);
                self.forget_rerun(cx);
                self.remote_menu &= self.thread(cx).is_some_and(|thread| matches!(thread.remote, Remote::On { .. }));
            }
            _ => {}
        }
    }

    fn hear_text(&mut self, turn: &TurnId, text: &str, cx: &mut Context<Self>) {
        match &self.live {
            Some((id, state)) if id == turn => state.update(cx, |state, cx| state.push_str(text, cx)),
            _ => self.refresh(cx),
        }
        cx.notify();
    }

    /// Computes the pieces again and gives the list only the part that changed.
    #[tracing::instrument(level = "debug", skip_all)]
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let replica = cx.replica();
        let (Some(thread), Some(open)) = (replica.threads.get(&self.id), replica.open.get(&self.id)) else {
            return cx.notify();
        };
        let pull = thread.pulls().next();
        let concluded = pull.and_then(|pull| replica.pulls.get(pull)?.review.conclusion.as_ref().map(|end| end.at));
        let steps = self.part.as_ref().and_then(|part| {
            Some(pieces::Steps { work: replica.works.get(thread.work.as_ref()?)?, shows: &part.shows })
        });
        let closed =
            |one: &&Decision| one.thread.as_ref() == Some(&self.id) && !one.is_open() && one.question().is_some();
        let mut asked: Vec<&Decision> = replica.decisions.values().filter(closed).collect();
        asked.sort_by_key(|one| one.created_at);
        let hides_passes = self.review.is_some();
        // A search goes over the messages that a summary stands for.
        let unfolded = self.find.is_none().then_some(&self.unfolded);
        let opened = ci::opened_by(open, replica);
        let happened = ci::happened(&opened, replica);
        let around = pieces::Around { concluded, opened, happened, asked, steps, hides_passes, unfolded };
        let show = pieces::Show { detail: replica.settings.detail, group_tools: replica.settings.group_tools };
        let new = pieces::build(thread, open, show, &around);
        let is_cut = open.more || matches!(new.first(), Some(Piece::Summary { .. }));
        let ended = open.last_turn().is_some_and(|turn| !turn.state.is_open());
        let plan = open.plan();
        self.take_outputs(cx);
        self.take_live(&new, cx);
        self.follow(plan);
        let was_open =
            self.pieces.iter().any(|piece| matches!(piece, Piece::Work { running: true, .. } | Piece::Live { .. }));
        if let Some((range, count)) = pieces::changed(&self.pieces, &new) {
            // The space below a piece depends on the next one: the piece before the change is measured again.
            let start = range.start.saturating_sub(1);
            self.list.splice(start..range.end, count + range.start - start);
            self.pieces = new;
        }
        self.grow_branch(is_cut, cx);
        if was_open && ended {
            self.learn(cx);
        }
        if self.find.is_some() {
            self.search(false, cx);
            self.read_whole(cx);
        }
        cx.notify();
    }

    /// A tool that the user opened while it ran has its output now.
    fn take_outputs(&mut self, cx: &mut Context<Self>) {
        let waits: Vec<(StepId, usize)> = self
            .results
            .iter()
            .filter(|(_, shown)| shown.view.read(cx).waits())
            .map(|(step, shown)| (step.clone(), shown.index))
            .collect();
        for (step, index) in waits {
            let turns = cx.replica().open.get(&self.id).into_iter().flat_map(|open| open.steps.values());
            let is_ended = |body: &protocol::StepBody| match body {
                protocol::StepBody::Tool(tool) => tool.state != protocol::ToolState::Running,
                _ => true,
            };
            if turns.flat_map(|steps| steps.values()).any(|known| known.id == step && is_ended(&known.body)) {
                self.results.remove(&step);
                self.list.remeasure_items(index..index + 1);
            }
        }
    }

    /// The text that arrives keeps its view when it becomes a step, so nothing moves on the screen.
    fn take_live(&mut self, new: &[Piece], cx: &mut Context<Self>) {
        let open = &cx.replica().open[&self.id];
        let live = new.iter().rev().find_map(|piece| match piece {
            Piece::Live { turn } => open.turns.get(turn).map(|turn| (turn.id.clone(), open.live.clone())),
            _ => None,
        });
        match live {
            Some((turn, text)) => {
                if self.live.as_ref().is_none_or(|(id, _)| *id != turn) {
                    self.live = Some((turn, cx.new(|cx| TextViewState::markdown(&text, cx))));
                }
            }
            None => {
                let Some((turn, state)) = self.live.take() else { return };
                let at = open.turns.values().find(|known| known.id == turn).map_or(u32::MAX, |known| known.index);
                let last = open.steps_of(&turn).filter_map(|step| match &step.body {
                    protocol::StepBody::Say { text, .. } => Some((step.id.clone(), text.clone())),
                    _ => None,
                });
                if let Some((step, text)) = last.last() {
                    state.update(cx, |state, cx| state.set_text(&text, cx));
                    self.prose.keep(step, at, state);
                }
            }
        }
    }

    fn thread<'a>(&self, cx: &'a App) -> Option<&'a Thread> {
        cx.replica().threads.get(&self.id)
    }

    fn decision<'a>(&self, cx: &'a App) -> Option<&'a Decision> {
        cx.replica().next_decision(&self.id).filter(|_| self.part.as_ref().is_none_or(|part| part.here))
    }

    fn send(&mut self, event: &ComposerEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ComposerEvent::Send { text, attachments, when } => {
                let files = self.composer.update(cx, |composer, _| composer.take_cards());
                if *when == SendWhen::AfterTurn || !self.answer(text, attachments, window, cx) {
                    self.say(text.clone(), attachments.clone(), files, *when, window, cx);
                }
            }
            ComposerEvent::Pick(index) => self.pick(*index, window, cx),
            ComposerEvent::OwnAnswer(on) => {
                self.own_answer = *on;
                cx.notify();
            }
            ComposerEvent::Accept => self.accept_permission(cx),
            ComposerEvent::Stop => cx.command(Command::Stop { thread: self.id.clone() }),
            ComposerEvent::Changed => self.message_changed(cx),
            ComposerEvent::OpenNamed => {}
        }
    }

    fn say(
        &mut self,
        text: String,
        attachments: Vec<protocol::Attachment>,
        files: Vec<(protocol::Attachment, Entity<Attached>)>,
        when: protocol::SendWhen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let said = text.clone();
        let message = Outgoing { thread: self.id.clone(), turn: TurnId::new(), text, attachments, when };
        let turn = message.turn.clone();
        // The picture that the user saw in the box is the one of the conversation.
        for (attachment, file) in files {
            if let Some(at) = message.attachments.iter().position(|one| *one == attachment) {
                cx.observe(&file, |_, _, cx| cx.notify()).detach();
                self.pictures.keep((turn.clone(), at), u32::MAX, file);
            }
        }
        let command = match self.elsewhere(cx).or(self.part.as_ref().map(|part| &part.shows)) {
            Some(Shows::Step(step)) => Command::AskStep { step: step.clone(), message },
            _ => Command::Send(message),
        };
        cx.command(command);
        self.addressed = None;
        self.list.set_follow_mode(FollowMode::Tail);
        self.list.scroll_to_end();
        self.fly(turn, &said, window, cx);
    }

    fn accept_permission(&mut self, cx: &mut Context<Self>) {
        let Some(decision) = self.decision(cx) else { return };
        if matches!(decision.kind, DecisionKind::Permission { .. }) {
            let decision = decision.id.clone();
            cx.command(Command::Decide { decision, answer: Answer::Allow { always: false } });
        }
    }

    fn toggle(&mut self, key: (u32, u32), index: usize, cx: &mut Context<Self>) {
        if !self.opened.remove(&key) {
            self.opened.insert(key);
        }
        self.resize(index, cx);
    }

    /// The view of what a step gave back. `make` gives it when the thread does not have it.
    fn result(
        &mut self,
        index: usize,
        step: &StepId,
        make: impl FnOnce() -> ResultView,
        cx: &mut Context<Self>,
    ) -> Entity<ResultView> {
        if let Some(shown) = self.results.get_mut(step) {
            shown.index = index;
            return shown.view.clone();
        }
        if self.results.len() >= KEPT_RESULTS {
            self.results.retain(|_, shown| shown.index.abs_diff(index) <= NEAR_PIECES);
        }
        let (this, id) = (cx.weak_entity(), step.clone());
        let resized = move |cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                if let Some(index) = this.results.get(&id).map(|shown| shown.index) {
                    this.resize(index, cx);
                }
            });
        };
        let view = cx.new(|_| make().on_resize(resized));
        self.results.insert(step.clone(), Shown { view: view.clone(), index });
        view
    }

    /// A piece changes its height after a click. The list stops to follow its end, so the clicked line does not move.
    fn resize(&mut self, index: usize, cx: &mut Context<Self>) {
        self.list.pause_following_tail();
        self.list.remeasure_items(index..index + 1);
        cx.notify();
    }

    pub fn set_review(&mut self, review: BesideReview, cx: &mut Context<Self>) {
        self.review = Some(review);
        self.refresh(cx);
    }

    fn is_beside(&self) -> bool {
        self.part.is_some() || self.review.is_some()
    }

    fn is_detailed(cx: &App) -> bool {
        cx.replica().settings.detail != Detail::Normal
    }

    fn log(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.read_older(cx);
        if self.pieces.is_empty() {
            let is_here = !self.loading && cx.replica().open.contains_key(&self.id);
            let words = self.review.as_ref().map_or("No messages yet", |review| review.silent);
            // A message that waits is above the box, so the page is not silent.
            let is_silent = is_here && self.part.is_none() && self.flight.is_none();
            let silent = is_silent.then(|| talk_silent("log-silent", words, cx));
            return div().flex_1().min_h_0().children(silent).into_any_element();
        }
        let reading = self.reading(window, cx);
        let last = self.pieces.len() - 1;
        let margin = if self.is_beside() { 20. } else { 24. };
        let light = self.branch_light(window, cx);
        let shows = self.summary_shows(window, cx);
        let item = cx.processor(move |this: &mut Self, index: usize, window, cx| {
            let Some(piece) = this.pieces.get(index).cloned() else { return div().into_any_element() };
            let next = this.pieces.get(index + 1);
            let close = this.is_line(&piece, cx) && next.is_some_and(|next| this.is_line(next, cx));
            let below = if index == last {
                12.
            } else if close {
                2.
            } else {
                16.
            };
            let row = this.piece(index, &piece, window, cx);
            let row = stem_row(this.branch_row(index, below, light, cx), row, window, cx);
            div()
                .id(("piece", index))
                .w_full()
                .flex()
                .justify_center()
                .px(px(margin))
                .when(index == 0, |el| el.pt(px(20.)))
                .pb(px(below))
                .child(row)
                .into_any_element()
        });
        div()
            .id("log")
            .test_support()
            .flex_1()
            .min_h_0()
            .relative()
            .opacity(shows)
            .child(list(self.list.clone(), item).size_full())
            .children(reading)
            .child(div().absolute().top_0().bottom_0().right_0().w(px(12.)).child(Scrollbar::vertical(&self.list)))
            .when(!self.list.is_following_tail() && self.list.is_scrolled_to_end() == Some(false), |el| {
                let below = cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.list.set_follow_mode(FollowMode::Tail);
                    this.list.scroll_to_end();
                    cx.notify();
                });
                let button = Button::icon("to-end", Icon::ArrowDown, "Jump to end").on_click(below);
                let c = cx.colors();
                el.child(
                    div()
                        .absolute()
                        .bottom(px(10.))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(div().rounded_full().bg(c.raised).border_1().border_color(c.line_strong).child(button)),
                )
            })
            .into_any_element()
    }

    /// Loads the older turns when the user comes near the top.
    fn read_older(&mut self, cx: &mut Context<Self>) {
        let Some(open) = cx.replica().open.get(&self.id) else { return };
        let first = open.turns.keys().next().copied();
        if open.more && !self.loading && !self.is_summarized() && self.list.logical_scroll_top().item_ix < 8 {
            self.load(first, cx);
        }
    }
}

impl Focusable for ThreadView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.composer.focus_handle(cx)
    }
}

impl Render for ThreadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.thread").entered();
        let (floor, halo) = self.carry_parts(window, cx);
        let flying = self.flying(window, cx);
        let choice = self.flying_choice(window, cx);
        div()
            .id("thread")
            .key_context(find::CONTEXT)
            .on_action(cx.listener(Self::open_find))
            .relative()
            .col()
            .size_full()
            .on_drag_move(cx.listener(Self::carried))
            .on_drop(cx.listener(Self::dropped))
            .child(spot(self.page_spot()))
            .children(floor)
            .children(self.find_bar(cx))
            .child(self.log(window, cx))
            .child(self.dock(window, cx))
            .children(halo)
            .children(flying)
            .children(choice)
    }
}
