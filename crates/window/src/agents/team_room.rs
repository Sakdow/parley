//! The agents of one conversation: their list, and the conversation of the one that the user picked.

use super::{
    ends::Ends,
    read,
    room::{Now, Room, Row, Who},
    talk::{AgentTalk, Pick},
};
use crate::{
    client::{Ask as _, News, about},
    panel::PanelView,
    team, words,
};
use protocol::{Command, Member, PostId, ThreadId};
use ui::prelude::*;

pub struct TeamRoom {
    thread: ThreadId,
    ends: Ends,
    rows: Vec<Row>,
    /// The call of the agent that the user picked. Without one, an agent that asks or works shows.
    picked: Option<String>,
    talk: Option<(Entity<AgentTalk>, Subscription)>,
    /// The user answers the agent, so the keyboard goes to the box and not to the list.
    answers: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _news: Subscription,
    _shown: Subscription,
}

impl TeamRoom {
    pub fn new(thread: ThreadId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            client.update(cx, |client, _| client.show(&thread));
            let mut this = Self {
                ends: Ends::default(),
                rows: Vec::new(),
                picked: None,
                talk: None,
                answers: false,
                focus: cx.focus_handle(),
                scroll: ScrollHandle::new(),
                _news: cx.subscribe_in(&client, window, |this: &mut Self, _, news: &News, window, cx| {
                    if matches!(news, News::Loaded) {
                        read(&this.thread, cx);
                    }
                    if about(news, &this.thread) {
                        this.lay(window, cx);
                    }
                }),
                _shown: cx.on_release({
                    let (client, thread) = (client.downgrade(), thread.clone());
                    move |_, cx| drop(client.update(cx, |client, _| client.hide(&thread)))
                }),
                thread,
            };
            read(&this.thread, cx);
            this.lay(window, cx);
            this
        })
    }

    /// Shows the agent that this call started. `None` shows one that asks or works.
    pub fn pick(&mut self, call: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.picked = call;
        self.answers = false;
        self.lay(window, cx);
    }

    /// Shows the agent that asks, on the box of its answer.
    pub fn answer(&mut self, question: &PostId, window: &mut Window, cx: &mut Context<Self>) {
        let open = cx.replica().open.get(&self.thread);
        let from = open.and_then(|open| open.posts.get(question)).map(|post| post.from.clone());
        if let Some(Member::Agent(call)) = from {
            self.pick(Some(call), window, cx);
            self.answers = true;
        }
    }

    fn lay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let replica = cx.replica();
        let Some(thread) = replica.threads.get(&self.thread) else { return };
        self.rows = Room::whole(thread, cx).helpers;
        self.ends.look(std::iter::once(&self.thread), cx).send(self.scroll.bounds(), window, cx);
        let shown = self.talk.as_ref().and_then(|(talk, _)| talk.read(cx).who().call.clone());
        let with = |now: Now| self.rows.iter().find(move |row| row.now == now);
        // The agent on the screen stays while it works or while the user writes to it, so nothing turns the page.
        let written = self.talk.as_ref().is_some_and(|(talk, _)| talk.read(cx).is_written(cx));
        let same = || self.rows.iter().find(|row| (written || row.now != Now::Still) && row.who.call == shown);
        let first = || same().or(with(Now::Asks)).or(with(Now::Works)).or(self.rows.last());
        let call = self.picked.clone().or_else(|| first()?.who.call.clone());
        match call {
            Some(call) => {
                let who = Who { thread: self.thread.clone(), call: Some(call) };
                if self.talk.as_ref().is_none_or(|(talk, _)| talk.read(cx).who() != &who) {
                    if let Some(at) = self.rows.iter().position(|row| row.who == who) {
                        self.scroll.scroll_to_item(at);
                    }
                    let talk = AgentTalk::new(who, false, window, cx);
                    let picked = cx.subscribe_in(&talk, window, |this: &mut Self, _, Pick(who), window, cx| {
                        // The leader is the conversation beside this list.
                        if who.call.is_some() {
                            this.pick(who.call.clone(), window, cx);
                        }
                    });
                    self.talk = Some((talk, picked));
                }
            }
            None => self.talk = None,
        }
        cx.notify();
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.talk.as_ref().and_then(|(talk, _)| talk.read(cx).who().call.clone());
        let here = self.rows.iter().position(|row| row.who.call == shown).unwrap_or_default();
        let next = here.saturating_add_signed(by).min(self.rows.len().saturating_sub(1));
        if let Some(row) = self.rows.get(next) {
            self.pick(row.who.call.clone(), window, cx);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() || !self.focus.is_focused(window) {
            return;
        }
        match (event.keystroke.key.as_str(), &self.talk) {
            ("down", _) => self.step(1, window, cx),
            ("up", _) => self.step(-1, window, cx),
            ("enter", Some((talk, _))) => talk.focus_handle(cx).focus(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

/// The line of an agent in a list.
pub fn agent_line(row: &Row, selected: bool, cx: &App) -> AgentLine {
    let id = match &row.who.call {
        Some(call) => format!("agent-{call}"),
        None => format!("lead-{}", row.who.thread),
    };
    let time = row.ended.filter(|_| row.now == Now::Still).map(|at| words::time(at, cx.zone())).unwrap_or_default();
    AgentLine::new(SharedString::from(id), row.face(), row.name.clone())
        .line(row.line.clone())
        .time(time)
        .works(row.now == Now::Works)
        .asks(row.now == Now::Asks)
        .selected(selected)
}

impl PanelView for TeamRoom {
    /// "Stop all" while an agent works in the background. Claude goes on with its turn.
    fn actions(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let open = cx.replica().open.get(&self.thread);
        let stops = |agent: &team::Agent| agent.state() == AgentState::Working && agent.run().background;
        if !open.is_some_and(|open| team::of(open).iter().any(stops)) {
            return Vec::new();
        }
        let stop = Command::StopAgents { thread: self.thread.clone(), agent: None };
        let button = Button::new("stop-agents", "Stop all").quiet().before(Icon::Stop);
        vec![button.on_click(move |_, _, cx| cx.command(stop.clone())).into_any_element()]
    }
}

impl Focusable for TeamRoom {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.talk {
            Some((talk, _)) if self.answers => talk.focus_handle(cx),
            _ => self.focus.clone(),
        }
    }
}

impl Render for TeamRoom {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.team_room").entered();
        let Some((talk, _)) = &self.talk else {
            let nothing = Empty::calm("No agents yet", "When Claude starts an agent, it shows here.");
            return side_list("team-room", "Agents", &self.focus, nothing).into_any_element();
        };
        let shown = talk.read(cx).who().clone();
        let rows: Vec<AgentLine> = self
            .rows
            .iter()
            .map(|row| {
                let call = row.who.call.clone();
                let pick = cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.pick(call.clone(), window, cx);
                    this.focus.focus(window, cx);
                });
                agent_line(row, row.who == shown, cx).on_click(pick)
            })
            .collect();
        talk_room("team-room", &self.focus, &self.scroll, rows, talk.clone(), cx)
            .capture_key_down(cx.listener(Self::key_down))
            .into_any_element()
    }
}
