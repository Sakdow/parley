//! A conversation: the messages, the work of Claude, the question that waits and the message to write.

mod agents;
mod changes;
mod ci;
mod command;
pub mod composer;
mod decision;
mod did;
mod draw;
pub(crate) mod find;
mod login;
mod moved;
pub mod part;
mod pieces;
mod plan;
pub(crate) mod progress;
mod queue;
mod remote;
pub(crate) mod result;
mod review;
pub(crate) mod rewind;
mod texts;
mod waits;
pub(crate) mod work;

pub use decision::finding;

use crate::{
    client::{Ask as _, News, THREAD_PAGE, about},
    go::{self, Overlay, Target},
    health::Health,
    words,
};
use composer::{Composer, ComposerEvent};
use gpui_kit::component::{scroll::Scrollbar, text::TextViewState};
use pieces::{Piece, Shows};
use protocol::{
    Answer, Command, Decision, DecisionKind, Detail, Live, Outgoing, Query, Reply, SendWhen, StepId, Thread, ThreadId,
    ThreadStatus, TurnId,
};
use result::ResultView;
use std::collections::{HashMap, HashSet};
use texts::Texts;
use ui::prelude::*;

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
    steps: HashSet<StepId>,
    results: HashMap<StepId, Shown>,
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
                steps: HashSet::new(),
                results: HashMap::new(),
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
                own_answer: false,
                asked: None,
                broken_tool: false,
                loading: false,
                find: None,
                part: None,
                addressed: None,
                review: None,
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
            News::Touch(protocol::replica::Touch::Pull(pull)) => self.pull_moved(pull, cx),
            news if about(news, &self.id) => {
                self.refresh(cx);
                self.keep_edit(window, cx);
                self.forget_rerun(cx);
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
        let around = pieces::Around { concluded, opened: ci::opened_by(open, replica), asked, steps, hides_passes };
        let show = pieces::Show { detail: replica.settings.detail, group_tools: replica.settings.group_tools };
        let new = pieces::build(thread, open, show, &around);
        let ended = open.last_turn().is_some_and(|turn| !turn.state.is_open());
        let plan = open.plan();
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
        if was_open && ended {
            self.learn(cx);
        }
        if self.find.is_some() {
            self.search(false, cx);
            self.read_whole(cx);
        }
        cx.notify();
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
                if *when == SendWhen::AfterTurn || !self.answer(text, attachments, window, cx) {
                    self.say(text.clone(), attachments.clone(), *when, cx);
                }
            }
            ComposerEvent::Pick(index) => self.pick(*index, cx),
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
        when: protocol::SendWhen,
        cx: &mut Context<Self>,
    ) {
        let message = Outgoing { thread: self.id.clone(), turn: TurnId::new(), text, attachments, when };
        let command = match self.elsewhere(cx).or(self.part.as_ref().map(|part| &part.shows)) {
            Some(Shows::Step(step)) => Command::AskStep { step: step.clone(), message },
            _ => Command::Send(message),
        };
        cx.command(command);
        self.addressed = None;
        self.list.set_follow_mode(FollowMode::Tail);
        self.list.scroll_to_end();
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

    fn log(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.read_older(cx);
        if self.pieces.is_empty() {
            let is_here = !self.loading && cx.replica().open.contains_key(&self.id);
            let silent =
                self.review.as_ref().filter(|_| is_here).map(|review| talk_silent("log-silent", review.silent, cx));
            return div().flex_1().children(silent).into_any_element();
        }
        let last = self.pieces.len() - 1;
        let margin = if self.is_beside() { 20. } else { 24. };
        let item = cx.processor(move |this: &mut Self, index: usize, _, cx| {
            let Some(piece) = this.pieces.get(index).cloned() else { return div().into_any_element() };
            let close = piece.is_line() && this.pieces.get(index + 1).is_some_and(Piece::is_line);
            let below = if index == last {
                12.
            } else if close {
                2.
            } else {
                16.
            };
            div()
                .id(("piece", index))
                .w_full()
                .flex()
                .justify_center()
                .px(px(margin))
                .when(index == 0, |el| el.pt(px(20.)))
                .pb(px(below))
                .child(div().w_full().max_w(px(size::TALK)).child(this.piece(index, &piece, cx)))
                .into_any_element()
        });
        div()
            .id("log")
            .test_support()
            .flex_1()
            .min_h_0()
            .relative()
            .child(list(self.list.clone(), item).size_full())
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
        if open.more && !self.loading && self.list.logical_scroll_top().item_ix < 8 {
            self.load(first, cx);
        }
    }

    fn dock(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let decision = self.decision(cx).cloned();
        if self.asked != decision.as_ref().map(|d| d.id.clone()) {
            self.asked = decision.as_ref().map(|d| d.id.clone());
            self.picked.clear();
            self.own_answer = false;
        }
        let waiting = match decision.as_ref().map(|d| &d.kind) {
            Some(DecisionKind::Permission { tool, .. }) if tool == protocol::PLAN_DONE => composer::Waiting::Plan,
            Some(DecisionKind::Permission { .. }) => composer::Waiting::Permission,
            Some(DecisionKind::Question { choices, .. }) if !choices.is_empty() => match self.own_answer {
                true => composer::Waiting::OwnAnswer,
                false => composer::Waiting::Choice,
            },
            Some(DecisionKind::Question { .. } | DecisionKind::Withdraw { .. } | DecisionKind::Rewrite { .. }) => {
                composer::Waiting::Words
            }
            _ => composer::Waiting::Nothing,
        };
        let is_talk = self.thread(cx).is_some_and(Thread::is_talk);
        let hint = self.part.as_ref().map(|part| part.hint.clone());
        let hint = hint.or_else(|| Some(self.review.as_ref()?.hint.into()));
        let hint = hint.or_else(|| is_talk.then(|| "Write to Claude".into()));
        self.composer.update(cx, |composer, cx| composer.set_waiting(waiting, hint, window, cx));
        let waits = decision.is_some();
        // The card of the plan in the thread has its own buttons.
        let banner = decision.filter(|_| waiting != composer::Waiting::Plan).map(|decision| self.banner(&decision, cx));
        let team_ask = if waits { None } else { self.team_question(cx) };
        let plan = if waits { None } else { self.plan_card(cx) };
        let queue = self.queue(cx);
        let interrupted = self.thread(cx).and_then(|thread| match &thread.status {
            ThreadStatus::Interrupted { at } if self.part.is_none() => {
                Some(format!("Interrupted at {}. Engine restarted mid-turn.", words::time(*at, cx.zone())))
            }
            _ => None,
        });
        let resume = interrupted.map(|text| {
            let thread = self.id.clone();
            Banner::new("interrupted", text).child(
                Button::new("resume", "Resume")
                    .small()
                    .on_click(move |_, _, cx| cx.command(Command::Resume { thread: thread.clone() })),
            )
        });
        let archived = self.thread(cx).is_some_and(|thread| thread.archived && self.part.is_none()).then(|| {
            let restore = Command::Unarchive { thread: self.id.clone() };
            let restore = move |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(restore.clone());
            Banner::new("archived", "Archived. A message brings it back.")
                .bare()
                .child(Button::new("restore", "Restore").small().on_click(restore))
        });
        let lead = if waits { None } else { self.part.as_ref().and_then(|part| (part.lead)(cx)) };
        let launched = if waits || team_ask.is_some() || lead.is_some() { None } else { self.waits(cx) };
        let focused = self.composer.focus_handle(cx).contains_focused(window, cx);
        let card = message_card(focused, cx)
            .children(archived)
            .children(resume)
            .children(banner)
            .children(team_ask)
            .children(lead)
            .children(launched)
            .children(self.address(cx))
            .child(self.composer.clone());
        let margin = if self.is_beside() { 14. } else { 24. };
        div().w_full().flex().justify_center().px(px(margin)).pt(px(4.)).pb(px(8.)).child(
            div()
                .w_full()
                .max_w(px(size::WRITE))
                .col()
                .child(self.health.clone())
                .children(plan)
                .children(queue)
                .child(card)
                .child(self.knows(c, cx)),
        )
    }

    fn knows(&self, c: ui::Palette, cx: &mut Context<Self>) -> Div {
        let is_broken = self.broken_tool;
        let fill = self.thread(cx).and_then(|thread| thread.fill).map(|fill| fill.percent());
        let agents = self.agents_now(cx);
        let plan = self.plan_count(cx);
        let plan_open = self.plan_open();
        let line = |id: &'static str| {
            div()
                .id(id)
                .test_support()
                .row()
                .gap(px(5.))
                .h(px(26.))
                .px(px(5.))
                .rounded(px(size::RADIUS))
                .type_small()
                .text_color(c.text_faint)
                .tab_index(0)
                .cursor_pointer()
                .hover(move |s| s.bg(c.raised).text_color(c.text))
                .focus_visible(move |s| s.bg(c.raised))
        };
        div()
            .row()
            .justify_between()
            .mt(px(6.))
            .mx(px(-5.))
            .child(
                line("knows")
                    .role(gpui_kit::accesskit::Role::Button)
                    .aria_label(if is_broken { "Claude’s context, a tool failed" } else { "Claude’s context" })
                    .min_w_0()
                    .child(icon(Icon::Layers).size(px(size::ICON_SMALL)))
                    .when(is_broken, |el| el.text_color(c.removed))
                    .child(whole_label(if is_broken { "A tool failed" } else { "Claude’s context" }))
                    .on_click(go::open(Overlay::Tray)),
            )
            .children(agents.map(|text| {
                line("agents")
                    .role(gpui_kit::accesskit::Role::Button)
                    .aria_label(format!("{text} working, show the agents"))
                    .flex_none()
                    .child(Waves::new())
                    .child(text)
                    .on_click(go::go(Target::Team))
            }))
            // Remote Control, the plan and the context sit on the right, wherever the chip of the agents is.
            .children(
                self.remote_item(line("remote").ml_auto().role(gpui_kit::accesskit::Role::Button).flex_none(), cx),
            )
            .children(plan.map(|(done, all)| {
                let verb = if plan_open { "Hide" } else { "View" };
                line("plan-toggle")
                    .role(gpui_kit::accesskit::Role::Button)
                    .aria_label(format!("Plan, {done} of {all} steps done"))
                    .aria_expanded(plan_open)
                    .flex_none()
                    .when(plan_open, |el| el.bg(c.raised).text_color(c.text))
                    .tooltip(tip(format!("{verb} plan")))
                    .child(icon(Icon::Goal).size(px(size::ICON_SMALL)))
                    .child(format!("{done} / {all}"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_plan(cx)))
            }))
            .children(fill.map(|percent| {
                let full = percent >= cx.replica().settings.alerts.context;
                line("fill")
                    .role(gpui_kit::accesskit::Role::Button)
                    .aria_label(format!("Thread context {percent}% full"))
                    .flex_none()
                    .when(full, |el| el.text_color(c.signal_text))
                    .child(icon(Icon::Gauge).size(px(size::ICON_SMALL)))
                    .child(format!("Context {percent}%"))
                    .on_click(go::open(Overlay::Tray))
            }))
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
        let c = *cx.colors();
        let drop = cx.listener(|this, paths: &ExternalPaths, window, cx| {
            let paths = paths.paths().to_vec();
            this.composer.update(cx, |composer, cx| composer.attach_paths(paths, cx));
            this.composer.focus_handle(cx).focus(window, cx);
        });
        div()
            .id("thread")
            .key_context(find::CONTEXT)
            .on_action(cx.listener(Self::open_find))
            .col()
            .size_full()
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(c.hover))
            .on_drop(drop)
            .children(self.find_bar(cx))
            .child(self.log(cx))
            .child(self.dock(window, cx))
    }
}
