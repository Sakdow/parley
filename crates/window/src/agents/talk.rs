//! The conversation of one agent. The leader has the whole conversation of its thread. A subagent has its task, what it
//! says and does, and what it writes to the others.

use super::{
    Place,
    room::{Act, Now, Room, Row, Who},
};
use crate::{
    client::{Ask as _, News, UnsentMessage, about},
    go::{self, Target},
    team::{self, Agent},
    thread::{ThreadView, progress, result::ResultView, work},
    words,
};
use gpui_kit::component::input::{InputEvent, TextareaState};
use protocol::{
    Command, HANDBACK, Member, PlanState, Post, PostId, PostKind, Step, StepBody, StepId, Timestamp, ToolState,
    ToolStep, TurnId, replica::OpenThread,
};
use std::collections::{HashMap, HashSet};
use ui::{AgentState, prelude::*};

/// The lines of the box where the user writes.
const ROWS: (usize, usize) = (1, 8);
/// The lines of a task that show before the user asks for all of it.
const TASK: usize = 8;

/// The place of a step in the conversation.
type At = (TurnId, u32);

#[derive(Debug, Clone, PartialEq)]
enum Line {
    Task {
        text: String,
        at: Timestamp,
        more: bool,
    },
    /// Its own list of tasks.
    Tasks(Vec<(String, PlanState)>),
    Said {
        step: u32,
        text: String,
    },
    /// The tools between two texts. The first one names the line.
    Tools {
        first: StepId,
        steps: Vec<At>,
        text: String,
        open: bool,
    },
    Post {
        id: PostId,
        from: Member,
        title: String,
        text: String,
        at: Timestamp,
        asks: bool,
    },
    Yours {
        id: PostId,
        text: String,
        read: bool,
    },
    /// What a run gives back to Claude. `run` counts from zero.
    Result {
        run: usize,
        text: String,
        at: Option<Timestamp>,
    },
    Now(String),
    Still(String),
}

/// The user picks another agent of the conversation.
pub struct Pick(pub Who);

pub struct AgentTalk {
    who: Who,
    /// The head names the work. The page of this work leaves it out.
    placed: bool,
    row: Option<Row>,
    /// The other agents of the conversation, for the messages between them.
    others: Vec<Row>,
    place: Option<Place>,
    act: Option<Act>,
    lines: Vec<Line>,
    opened: HashSet<StepId>,
    /// What the tools gave back, for the ones that the user opened.
    results: HashMap<StepId, Entity<ResultView>>,
    whole_task: bool,
    /// The question of the agent that the box answers.
    asked: Option<PostId>,
    list: ListState,
    write: Entity<TextareaState>,
    /// What the empty box says.
    hinted: String,
    /// The conversation of a leader.
    thread: Option<Entity<ThreadView>>,
    _news: Subscription,
    _write: Subscription,
}

impl EventEmitter<Pick> for AgentTalk {}

impl AgentTalk {
    pub fn new(who: Who, placed: bool, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let thread = who.call.is_none().then(|| ThreadView::new(who.thread.clone(), window, cx));
        let address = (who.thread.clone(), who.call.clone());
        let unsent = who.call.as_ref().and_then(|_| {
            cx.client().update(cx, |client, _| client.unsent_messages.remove(&address)).map(|unsent| unsent.text)
        });
        cx.new(|cx| {
            let write = cx.new(|cx| {
                let write = TextareaState::new(window, cx).auto_grow(ROWS.0, ROWS.1).submit_on_enter(true);
                write.default_value(unsent.unwrap_or_default())
            });
            cx.on_release(Self::leave).detach();
            let list = ListState::new(0, ListAlignment::Top, px(300.));
            list.set_follow_mode(FollowMode::Tail);
            let mut this = Self {
                placed,
                row: None,
                others: Vec::new(),
                place: None,
                act: None,
                lines: Vec::new(),
                opened: HashSet::new(),
                results: HashMap::new(),
                whole_task: false,
                asked: None,
                list,
                thread,
                _news: cx.subscribe_in(&cx.client(), window, |this: &mut Self, _, news: &News, window, cx| {
                    if about(news, &this.who.thread) {
                        this.lay(window, cx);
                    }
                }),
                _write: cx.subscribe_in(&write, window, |this: &mut Self, _, event, window, cx| match event {
                    InputEvent::PressEnter { shift: false, .. } => this.send(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                }),
                write,
                hinted: String::new(),
                who,
            };
            this.lay(window, cx);
            this
        })
    }

    pub fn who(&self) -> &Who {
        &self.who
    }

    /// The user wrote a message that did not leave.
    pub fn is_written(&self, cx: &App) -> bool {
        match &self.thread {
            Some(thread) => !thread.read(cx).composer.read(cx).is_blank(cx),
            None => !self.write.read(cx).value().trim().is_empty(),
        }
    }

    /// The view goes away. The next one of this agent takes what the user did not send.
    fn leave(&mut self, cx: &mut App) {
        if self.who.call.is_some() && self.is_written(cx) {
            let text = self.write.read(cx).value().to_string();
            let address = (self.who.thread.clone(), self.who.call.clone());
            let unsent = UnsentMessage { text, ..UnsentMessage::default() };
            cx.client().update(cx, |client, _| client.unsent_messages.insert(address, unsent));
        }
    }

    fn lay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _span = tracing::debug_span!("agents.talk").entered();
        let replica = cx.replica();
        let Some(thread) = replica.threads.get(&self.who.thread) else { return };
        self.act = Act::of(&self.who, replica);
        let room = if self.placed { Room::of(thread, cx) } else { Room::whole(thread, cx) };
        let (own, others): (Vec<Row>, Vec<Row>) = room.rows().cloned().partition(|row| row.who == self.who);
        let mut row = own.into_iter().next();
        let mut lines = Vec::new();
        self.asked = None;
        if let (Some(call), Some(open)) = (&self.who.call, replica.open.get(&self.who.thread)) {
            let team = team::of(open);
            if let Some(agent) = team.iter().find(|agent| agent.call() == call) {
                let row = row.get_or_insert_with(|| super::room::row(agent, 1, thread, cx));
                let posts = team::posts(open);
                let asks = |post: &&&Post| team::waits(post, &posts, &team);
                self.asked = agent.posts.iter().find(asks).map(|post| post.id.clone());
                lines = self.lines_of(agent, row, open, &posts, &team, &others);
                lines.push(ending(agent, self.asked.is_some(), cx));
            }
        }
        self.others = others;
        self.place = Some(room.place);
        self.row = row;
        let hint = self.hint();
        if self.hinted != hint {
            self.write.update(cx, |write, cx| write.set_placeholder(hint.clone(), window, cx));
            self.hinted = hint;
        }
        let same = self.lines.iter().zip(&lines).take_while(|(old, new)| old == new).count();
        if same < self.lines.len().max(lines.len()) {
            self.list.splice(same..self.lines.len(), lines.len() - same);
            self.lines = lines;
        }
        cx.notify();
    }

    fn lines_of(
        &self,
        agent: &Agent,
        row: &Row,
        open: &OpenThread,
        posts: &[&Post],
        team: &[Agent],
        others: &[Row],
    ) -> Vec<Line> {
        let member = Member::Agent(agent.call().into());
        let short: Vec<&str> = agent.task().trim().lines().take(TASK).collect();
        let more = agent.task().trim().lines().count() > TASK;
        let text = if more && !self.whole_task { short.join("\n") } else { agent.task().trim().into() };
        let mut lines = vec![Line::Task { text, at: agent.head.at, more }];
        let tasks = open.tasks().into_iter().filter(|task| task.by.as_deref() == Some(agent.call()));
        let tasks: Vec<_> = tasks.map(|task| (task.now().to_string(), task.state)).collect();
        if !tasks.is_empty() {
            lines.push(Line::Tasks(tasks));
        }
        let until = agent.ended_at();
        let around: Vec<&&Post> = posts
            .iter()
            .filter(|post| post.kind != PostKind::Report)
            .filter(|post| {
                let to_all = post.to.is_none() && post.at >= agent.head.at && until.is_none_or(|end| post.at <= end);
                post.from == member || post.to.as_ref() == Some(&member) || to_all
            })
            .collect();
        let name = |of: &Member| match of {
            of if *of == member => row.name.clone(),
            Member::Agent(call) => {
                let known = others.iter().find(|row| row.who.call.as_ref() == Some(call));
                known.map_or_else(|| team::name_of(of, team), |row| row.name.clone())
            }
            _ => team::name_of(of, team),
        };
        let said = |post: &Post| {
            if post.from == Member::You {
                let read = !post.is_new_for(&member) || agent.state() != AgentState::Working;
                return Line::Yours { id: post.id.clone(), text: post.text.clone(), read };
            }
            let to = match &post.to {
                None => "all".into(),
                Some(Member::You) => "you".into(),
                Some(to) => name(to),
            };
            Line::Post {
                id: post.id.clone(),
                from: post.from.clone(),
                title: format!("{} to {to}", name(&post.from)),
                text: post.text.clone(),
                at: post.at,
                asks: self.asked.as_ref() == Some(&post.id),
            }
        };
        let results: Vec<_> = agent.results().map(|(_, (text, at))| (text.trim(), at)).collect();
        let result = |(run, (text, at)): (usize, &(&str, Option<Timestamp>))| Line::Result {
            run,
            text: (*text).into(),
            at: *at,
        };
        // Claude reads the result of a run before it writes again.
        let ended = agent.result().map_or(results.len(), |_| results.len() - 1);
        let mut aside: Vec<(Timestamp, Line)> = around.into_iter().map(|post| (post.at, said(post))).collect();
        aside.extend(
            results.iter().enumerate().take(ended).map(|(run, one)| (one.1.unwrap_or_default(), result((run, one)))),
        );
        aside.extend(agent.sent.iter().filter_map(|sent| {
            let line = Line::Post {
                id: sent.head.id.as_str().into(),
                from: Member::Claude,
                title: format!("Claude to {}", row.name),
                text: team::message(sent.tool)?.trim().into(),
                at: sent.head.at,
                asks: false,
            };
            Some((sent.head.at, line))
        }));
        aside.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        // The last line says what the agent does now.
        let now = if self.asked.is_none() { running(agent).map(|(step, _)| &step.id) } else { None };
        for step in agent.steps.iter().filter(|step| Some(&step.id) != now) {
            while aside.last().is_some_and(|(at, _)| *at < step.at) {
                lines.extend(aside.pop().map(|(_, line)| line));
            }
            match &step.body {
                StepBody::Say { text, .. } if results.iter().all(|(result, _)| *result != text.trim()) => {
                    lines.push(Line::Said { step: step.index, text: text.clone() });
                }
                StepBody::Tool(tool) if tool.name != HANDBACK => {
                    let at = (step.turn.clone(), step.index);
                    match lines.last_mut() {
                        Some(Line::Tools { steps, .. }) => steps.push(at),
                        _ => lines.push(Line::Tools {
                            first: step.id.clone(),
                            steps: vec![at],
                            text: String::new(),
                            open: self.opened.contains(&step.id),
                        }),
                    }
                }
                _ => {}
            }
        }
        lines.extend(aside.into_iter().rev().map(|(_, line)| line));
        for line in &mut lines {
            if let Line::Tools { steps, text, .. } = line {
                *text = work::sum_of(steps.iter().filter_map(|at| step_of(open, at)));
            }
        }
        lines.extend(results.iter().enumerate().skip(ended).map(result));
        lines
    }

    /// The box writes to this agent. A name after `@` writes to another one, and `@all` to each of them.
    fn hint(&self) -> String {
        let name = self.row.as_ref().map(|row| row.name.clone()).unwrap_or_default();
        let others = self.others.iter().any(|row| row.who.call.is_some() && row.now != Now::Still);
        match (self.asked.is_some(), others) {
            (true, _) => format!("Answer {name}"),
            (false, true) => format!("Write to {name}, or @all"),
            (false, false) => format!("Write to {name}"),
        }
    }

    /// The message goes to the subagent, which reads it with its next tool of the team. Claude gets the one for an agent
    /// that ended.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.write.read(cx).value().trim().to_string();
        let Some(call) = self.who.call.clone().filter(|_| !text.is_empty()) else { return };
        let (written, address) = (text.clone(), (self.who.thread.clone(), self.who.call.clone()));
        let team = self.others.iter().chain(&self.row);
        let team: Vec<_> = team.filter_map(|row| Some((row.who.call.as_deref()?, row.name.as_str()))).collect();
        let other = team::addressee(&text, &team);
        let own = (Some(Member::Agent(call.clone())), text, self.asked.clone());
        let (to, text, answers) = other.map_or(own, |(to, text)| (to, text, None));
        if text.is_empty() {
            return;
        }
        let post = Command::Post { thread: self.who.thread.clone(), to: to.clone(), text, answers };
        let sent = cx.command_result(post);
        cx.spawn_in(window, async move |this, cx| {
            if sent.await.is_ok() {
                // The view can go away before the answer, with this message in its box.
                let gone = |cx: &mut App| cx.client().update(cx, |client, _| client.unsent_messages.remove(&address));
                let _ = cx.update(|_, cx| drop(gone(cx)));
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.write.read(cx).value().trim() == written {
                        this.write.update(cx, |write, cx| write.set_value("", window, cx));
                    }
                    this.list.set_follow_mode(FollowMode::Tail);
                    this.list.scroll_to_end();
                    if let Some(Member::Agent(other)) = to.filter(|to| *to != Member::Agent(call)) {
                        cx.emit(Pick(Who { thread: this.who.thread.clone(), call: Some(other) }));
                    }
                });
            }
        })
        .detach();
    }

    fn is_working(&self) -> bool {
        self.row.as_ref().is_some_and(|row| row.now != Now::Still)
    }

    fn toggle(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Line::Tools { first, .. }) = self.lines.get(index) else { return };
        if !self.opened.remove(first) {
            self.opened.insert(first.clone());
        }
        self.list.pause_following_tail();
        self.lay(window, cx);
    }

    /// Opens what a tool gave back, or closes it.
    fn toggle_result(&mut self, index: usize, at: &At, cx: &mut Context<Self>) {
        self.list.pause_following_tail();
        self.list.remeasure_items(index..index + 1);
        cx.notify();
        let Some(step) = cx.replica().open.get(&self.who.thread).and_then(|open| step_of(open, at)) else { return };
        let id = step.id.clone();
        if self.results.remove(&id).is_some() {
            return;
        }
        let StepBody::Tool(ToolStep { output: Some(output), .. }) = &step.body else { return };
        let mut result = ResultView::new(id.clone(), output);
        let view = cx.new(|cx| {
            result.open(cx);
            result
        });
        self.results.insert(id, view);
    }

    fn head(&self, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let is_lead = self.who.call.is_none();
        let leads = is_lead && !self.others.is_empty();
        let about = match (is_lead, leads, self.placed) {
            (true, true, _) => "Leads",
            (true, false, _) => "Works on",
            (false, _, true) => "Works for Claude on",
            (false, _, false) => "Works for Claude",
        };
        let about = match &row.kind {
            Some(kind) => format!("{kind}, {}", about.to_lowercase().replace("claude", "Claude")),
            None => about.to_string(),
        };
        let place =
            self.place.as_ref().filter(|_| self.placed).map(|place| {
                agent_place("agent-place", place.title.clone(), cx).on_click(go::go(place.target.clone()))
            });
        let profile = row.is_known().then(|| {
            let target = Target::Profile(row.profile.id.clone());
            Button::new("agent-profile", "Profile").quiet().on_click(go::go(target)).into_any_element()
        });
        let act = self.act.clone().map(|act| {
            let (label, command) = match act {
                Act::Pause(command) => ("Pause", command),
                Act::Resume(command) => ("Resume", command),
                Act::Stop(command) => ("Stop", command),
            };
            Button::new("agent-act", label).on_click(move |_, _, cx| cx.command(command.clone())).into_any_element()
        });
        agent_head(row.face(), row.name.clone(), agent_about(about, place), profile.into_iter().chain(act), cx)
            .into_any_element()
    }

    fn line(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.lines.get(index).cloned() else { return talk_line(gpui_kit::Empty).into_any_element() };
        let zone = cx.zone().clone();
        let content = match line {
            Line::Task { text, at, more } => {
                let whole = self.whole_task;
                let toggle = cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.whole_task = !this.whole_task;
                    this.list.pause_following_tail();
                    this.lay(window, cx);
                });
                let label = if whole { "Show less" } else { "Show all" };
                let button = more.then(|| Button::new("whole-task", label).small().quiet().on_click(toggle));
                let from = self.others.iter().find(|row| row.who.call.is_none());
                let card = TalkCard::new("agent-task", "Task from Claude", markdown("agent-task-text", text, cx));
                let card = card.at(words::time(at, &zone)).framed().children(button);
                match from {
                    Some(lead) => card.face(lead.face()),
                    None => card,
                }
                .into_any_element()
            }
            Line::Tasks(tasks) => {
                let done = tasks.iter().filter(|(_, state)| *state == PlanState::Done).count();
                let count = faint_line(format!("{done} of {} tasks done", tasks.len()), cx);
                let items = tasks.into_iter().map(|(text, state)| (text.into(), progress::mark(state)));
                plain_rows([count.into_any_element(), PlanList::new("agent-tasks", items).into_any_element()])
                    .into_any_element()
            }
            Line::Said { step, text } => {
                talk_text(markdown(("agent-said", step as usize), text, cx), cx).into_any_element()
            }
            Line::Tools { first, steps, text, open } => self.tools(index, &first, steps, text, open, cx),
            Line::Post { id, from, title, text, at, asks } => {
                let text = markdown(SharedString::from(format!("post-text-{id}")), text, cx);
                let card = TalkCard::new(SharedString::from(format!("post-{id}")), title, text);
                let card = card.at(words::time(at, &zone)).asks(asks);
                let other = match &from {
                    Member::Agent(call) => self.others.iter().find(|row| row.who.call.as_ref() == Some(call)),
                    _ => self.others.iter().find(|row| row.who.call.is_none()),
                };
                match (other, self.row.as_ref()) {
                    (Some(row), _) if from != Member::Agent(self.who.call.clone().unwrap_or_default()) => {
                        let who = row.who.clone();
                        let pick = cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(Pick(who.clone())));
                        card.face(row.face()).on_click(pick)
                    }
                    (_, Some(own)) => card.face(own.face()),
                    _ => card,
                }
                .into_any_element()
            }
            Line::Yours { id, text, read } => {
                let text = markdown(SharedString::from(format!("yours-text-{id}")), text, cx);
                let note = (!read).then_some("Not read yet");
                talk_yours(SharedString::from(format!("yours-{id}")), text, note, cx)
            }
            Line::Result { run, text, at } => {
                let name = self.row.as_ref().map(|row| row.name.clone()).unwrap_or_default();
                let text = markdown(("agent-result", run), text, cx);
                let at = at.map(|at| words::time(at, &zone)).unwrap_or_default();
                let id = if run == 0 { "agent-end".into() } else { format!("agent-end-{run}") };
                let card = TalkCard::new(SharedString::from(id), format!("{name} to Claude"), text).at(at);
                self.row.iter().fold(card, |card, row| card.face(row.face())).into_any_element()
            }
            Line::Now(text) => talk_now(text, cx).into_any_element(),
            Line::Still(text) => talk_still(text, cx).into_any_element(),
        };
        talk_line(content).when(index == 0, |line| line.pt(px(10.))).into_any_element()
    }

    /// One tool shows alone. Many tools show their sum, and each of them after a click.
    fn tools(
        &mut self,
        index: usize,
        first: &StepId,
        steps: Vec<At>,
        text: String,
        open: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if steps.len() == 1 {
            return plain_rows(steps.iter().filter_map(|at| self.tool(index, at, cx))).into_any_element();
        }
        let toggle = cx.listener(move |this, _: &ClickEvent, window, cx| this.toggle(index, window, cx));
        let head = talk_tools(SharedString::from(format!("tools-{first}")), text, open, toggle, cx);
        let rows = open.then(|| plain_rows(steps.iter().filter_map(|at| self.tool(index, at, cx))));
        plain_rows([Some(head.into_any_element()), rows.map(IntoElement::into_any_element)].into_iter().flatten())
            .into_any_element()
    }

    /// A tool on a file opens the file, and another one shows what it gave back.
    fn tool(&self, index: usize, at: &At, cx: &mut Context<Self>) -> Option<AnyElement> {
        let step = step_of(cx.replica().open.get(&self.who.thread)?, at)?;
        let StepBody::Tool(tool) = &step.body else { return None };
        let place = work::place_of(&self.who.thread, &tool.target, cx).filter(|_| work::is_file(tool));
        let row = work::tool_row(step, tool, place.as_ref(), cx);
        let has_output = tool.output.as_ref().is_some_and(|output| !output.is_empty());
        let result = self.results.get(&step.id).map(|view| view.clone().into_any_element());
        let row = match place {
            Some(place) => row.on_click(go::go(work::target_of(tool, place))),
            None if has_output => {
                let at = at.clone();
                row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_result(index, &at, cx)))
            }
            None => row,
        };
        Some(plain_rows([Some(row.into_any_element()), result].into_iter().flatten()).into_any_element())
    }

    fn foot(&self, row: &Row, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (works, ready) = (self.is_working(), self.is_written(cx));
        if self.who.call.is_none() || !works && !ready {
            return None;
        }
        let send = cx.listener(|this, _: &ClickEvent, window, cx| this.send(window, cx));
        let label = if self.asked.is_some() { "Answer" } else { "Write to" };
        let write = WriteBox::new(&self.write, format!("{label} {}", row.name), ready).on_send(send);
        let ended = (!works).then(|| {
            let text = SharedString::from(format!("{} ended. Claude gets this message.", row.name));
            let line = faint_line(text.clone(), cx).id("agent-ended").test_support().aria_label(text);
            talk_line(line).into_any_element()
        });
        Some(plain_rows(ended.into_iter().chain([write.into_any_element()])).into_any_element())
    }
}

fn step_of<'a>(open: &'a OpenThread, (turn, index): &At) -> Option<&'a Step> {
    open.steps.get(turn)?.get(index)
}

/// What the agent does now, or how it ended.
fn ending(agent: &Agent, asks: bool, cx: &App) -> Line {
    let at = agent.ended_at().map(|at| format!(" at {}", words::time(at, cx.zone()))).unwrap_or_default();
    match agent.state() {
        AgentState::Working if asks => Line::Still("Waits for your answer.".into()),
        AgentState::Working => Line::Now(doing(agent)),
        AgentState::Stopped => Line::Still(format!("Stopped{at}.")),
        AgentState::Failed => Line::Still(format!("Failed{at}.")),
        AgentState::Done => Line::Still(format!("Finished{at}.")),
    }
}

fn running<'a>(agent: &Agent<'a>) -> Option<(&'a Step, &'a ToolStep)> {
    let mut steps = agent.steps.iter().rev().filter(|_| agent.state() == AgentState::Working);
    steps.find_map(|step| match &step.body {
        StepBody::Tool(tool) if tool.state == ToolState::Running => Some((*step, tool)),
        _ => None,
    })
}

fn doing(agent: &Agent) -> String {
    let Some((_, tool)) = running(agent) else { return "Thinking".into() };
    let target = team::first_line(&tool.target);
    let target = if work::is_file(tool) { words::file_name(&target).to_string() } else { target };
    format!("{} {target}", work::verb(tool)).trim().to_string()
}

/// The box of the message, so that the page can give it the keyboard.
impl Focusable for AgentTalk {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.thread {
            Some(thread) => thread.focus_handle(cx),
            None => self.write.focus_handle(cx),
        }
    }
}

impl Render for AgentTalk {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.agent_talk").entered();
        let Some(row) = self.row.clone() else {
            return talk_page(gpui_kit::Empty, talk_line(talk_still("Loading…", cx)), None);
        };
        let head = self.head(&row, cx);
        if let Some(thread) = &self.thread {
            return talk_page(head, thread.clone(), None);
        }
        let item = cx.processor(|this: &mut Self, index: usize, _, cx| this.line(index, cx));
        let foot = self.foot(&row, cx);
        talk_page(head, list(self.list.clone(), item).size_full(), foot)
    }
}
