//! What Claude knows in a thread: its skills, its rules, its servers and what fills its context.

mod draw;
mod facts;

use super::limits;
use crate::{
    client::{Ask as _, News},
    go::{self, Go, Open, Overlay, Target},
    words,
};
use facts::{Kind, Part, Rules, ServerRow, SkillRow, Source};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{
    Attachment, Command, ContextFill, DecisionKind, Equipment, Live, Query, Reply, ServerStatus, ThreadId, TurnId,
    replica::Touch,
};
use std::{collections::HashMap, path::PathBuf, time::Duration};
use ui::prelude::*;

/// Before this time, the tray says nothing while it waits.
const SLOW: Duration = Duration::from_millis(300);
/// The time between two questions while a server starts.
const AGAIN: Duration = Duration::from_millis(500);

/// The threads whose servers start again with the next message, and the last turn when the user asked.
#[derive(Default)]
struct Reloads(HashMap<ThreadId, Option<TurnId>>);

impl Global for Reloads {}

/// What the panel shows, from top to bottom. Only the skills can be many.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    Context,
    Rules,
    Skills,
    /// The search of the skills and their three kinds.
    Find,
    Skill(usize),
    NoSkill,
    MoreSkills,
    Tools,
}

pub struct Tray {
    thread: ThreadId,
    focus: FocusHandle,
    filter: Entity<InputState>,
    kind: Kind,
    /// `None` until the first answer.
    equipment: Option<Equipment>,
    refused: Option<String>,
    slow: bool,
    muted: Vec<String>,
    fill: Option<ContextFill>,
    counts: [usize; 3],
    skills: Vec<SkillRow>,
    lines: Vec<Line>,
    list: ListState,
    selected: Option<usize>,
    rules: Rules,
    servers: Vec<ServerRow>,
    parts: Vec<Part>,
    all_skills: bool,
    all_mine: bool,
    /// The rules that Claude reads only with some files are on the screen.
    all_later: bool,
    all_servers: bool,
    /// The names of the servers that wait for a sign-in are on the screen.
    all_out: bool,
    /// The engine did not confirm "Restart" yet.
    reloading: Option<Task<()>>,
    /// The server whose "Restart" did not work, and why.
    stuck: Option<(SharedString, String)>,
    question: Option<Task<()>>,
    _watch: [Subscription; 2],
}

impl EventEmitter<DismissEvent> for Tray {}

impl Tray {
    pub fn new(thread: ThreadId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let filter = cx.new(|cx| InputState::new(window, cx).placeholder(draw::FILTER));
            let client = cx.client();
            let mut this = Self {
                _watch: [
                    cx.subscribe_in(&filter, window, Self::typed),
                    cx.subscribe(&client, |this: &mut Self, _, news, cx| match news {
                        News::Loaded => this.ask(cx),
                        News::Touch(Touch::Thread(thread)) if *thread == this.thread => this.refresh(cx),
                        News::Touch(Touch::Shell) => this.refresh(cx),
                        News::Live(live) => this.weigh(live, cx),
                        _ => {}
                    }),
                ],
                thread,
                focus: cx.focus_handle(),
                filter,
                kind: Kind::default(),
                equipment: None,
                refused: None,
                slow: false,
                muted: Vec::new(),
                fill: None,
                counts: [0; 3],
                skills: Vec::new(),
                lines: Vec::new(),
                list: ListState::new(0, ListAlignment::Top, px(200.)),
                selected: None,
                rules: Rules::default(),
                servers: Vec::new(),
                parts: Vec::new(),
                all_skills: false,
                all_mine: false,
                all_later: false,
                all_servers: false,
                all_out: false,
                reloading: None,
                stuck: None,
                question: None,
            };
            this.read_thread(cx);
            this.ask(cx);
            this
        })
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        let answer = cx.ask(Query::Equipment { thread: self.thread.clone() });
        self.question = Some(cx.spawn(async move |this, cx| {
            let late = cx.spawn({
                let this = this.clone();
                async move |cx| {
                    cx.background_executor().timer(SLOW).await;
                    let _ = this.update(cx, |this, cx| {
                        this.slow = true;
                        cx.notify();
                    });
                }
            });
            let answer = answer.await;
            drop(late);
            let _ = this.update(cx, |this, cx| {
                (this.slow, this.question) = (false, None);
                match answer {
                    Ok(Reply::Equipment(equipment)) => (this.equipment, this.refused) = (Some(*equipment), None),
                    Ok(_) => {}
                    Err(refusal) => this.refused = Some(words::refusal(&refusal).0.to_string()),
                }
                if this.has_server(|status| *status == ServerStatus::Pending) {
                    this.ask_later(cx);
                }
                this.build(cx);
            });
        }));
    }

    /// Claude Code counted the context after the list was on the screen.
    fn weigh(&mut self, live: &Live, cx: &mut Context<Self>) {
        let (Live::Weights { thread, weights, servers }, Some(equipment)) = (live, &mut self.equipment) else { return };
        if *thread == self.thread {
            equipment.weights.clone_from(weights);
            equipment.server_weights.clone_from(servers);
            self.build(cx);
        }
    }

    fn ask_later(&mut self, cx: &mut Context<Self>) {
        self.question = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AGAIN).await;
            let _ = this.update(cx, |this, cx| this.ask(cx));
        }));
    }

    /// True if the servers of the thread changed, so the weights on the screen are old.
    fn read_thread(&mut self, cx: &App) -> bool {
        let Some(thread) = cx.replica().threads.get(&self.thread) else { return false };
        self.fill = thread.fill;
        let changed = self.muted != thread.muted;
        self.muted.clone_from(&thread.muted);
        changed
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.read_thread(cx) {
            self.ask(cx);
        } else if self.question.is_none()
            && cx.try_global::<Reloads>().is_some_and(|reloads| reloads.0.contains_key(&self.thread))
            && self.has_server(|status| *status != ServerStatus::Connected)
        {
            self.ask_later(cx);
        }
        self.build(cx);
    }

    fn has_server(&self, is: impl Fn(&ServerStatus) -> bool) -> bool {
        self.equipment.iter().flat_map(|equipment| &equipment.servers).any(|server| is(&server.status))
    }

    fn last_turn(&self, cx: &App) -> Option<TurnId> {
        let open = cx.replica().open.get(&self.thread)?;
        open.last_turn().map(|turn| turn.id.clone())
    }

    /// The servers start again with the next message.
    fn waits_to_reload(&self, cx: &App) -> bool {
        let asked = cx.try_global::<Reloads>().and_then(|reloads| reloads.0.get(&self.thread));
        asked.is_some_and(|turn| *turn == self.last_turn(cx))
    }

    /// A server starts with the process of Claude, so all the servers of the thread start again.
    fn reload(&mut self, server: SharedString, cx: &mut Context<Self>) {
        self.stuck = None;
        let done = cx.attempt(Command::Reload { thread: self.thread.clone() });
        self.reloading = Some(cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.reloading = None;
                match done {
                    Ok(()) => {
                        let (thread, turn) = (this.thread.clone(), this.last_turn(cx));
                        cx.default_global::<Reloads>().0.insert(thread, turn);
                    }
                    Err(refusal) => {
                        let (advice, detail) = words::refusal(&refusal);
                        let why =
                            if detail.is_empty() { advice.to_string() } else { format!("Not restarted: {detail}") };
                        this.stuck = Some((server, why));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn text(&self, cx: &App) -> String {
        self.filter.read(cx).value().trim().to_string()
    }

    fn build(&mut self, cx: &mut Context<Self>) {
        let Some(equipment) = &self.equipment else { return cx.notify() };
        let filter = self.text(cx);
        let replica = cx.replica();
        let proposed = replica.decisions.values().filter_map(|decision| {
            let waits = decision.answer.is_none() && !decision.expired;
            let DecisionKind::Rule(rule) = &decision.kind else { return None };
            let here = waits && decision.thread.as_ref() == Some(&self.thread);
            here.then(|| (decision, replica.repos.get(&rule.repo).map(|repo| repo.name.as_str())))
        });
        let repo = |name: &str| replica.repos.values().find(|repo| repo.name == name).map(|repo| repo.id.clone());
        let heavy = replica.limits.as_ref().map(|limits| limits.heavy.as_slice()).unwrap_or_default();
        self.counts = facts::counts(&equipment.skills);
        self.rules = facts::rules(&equipment.rules, proposed, repo);
        self.servers = facts::servers(&equipment.servers, &self.muted, heavy);
        self.parts = facts::parts(equipment, self.fill);
        let skills = facts::skills(&equipment.skills, self.kind, &filter);
        if skills != self.skills {
            self.skills = skills;
            self.selected = (!filter.is_empty() && !self.skills.is_empty()).then_some(0);
        }
        self.lay();
        cx.notify();
    }

    /// The other skills stay behind one line until the user asks for them.
    fn lay(&mut self) {
        let mut lines = vec![Line::Context];
        if self.rules.is_read() || !self.rules.later.is_empty() {
            lines.push(Line::Rules);
        }
        lines.push(Line::Skills);
        if self.all_skills {
            lines.push(Line::Find);
        }
        let shown = |skill: &SkillRow| self.all_skills || skill.loaded;
        lines.extend(self.skills.iter().enumerate().filter(|(_, skill)| shown(skill)).map(|(at, _)| Line::Skill(at)));
        if self.skills.is_empty() {
            lines.push(Line::NoSkill);
        }
        if self.all_skills || !self.skills.iter().all(shown) {
            lines.push(Line::MoreSkills);
        }
        if !self.servers.is_empty() {
            lines.push(Line::Tools);
        }
        let top = self.list.logical_scroll_top();
        self.list.reset(lines.len());
        self.list.scroll_to(top);
        self.lines = lines;
    }

    /// Shows the other skills, with the keyboard in their search. A second time brings back the short list.
    fn turn_skills(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.all_skills = !self.all_skills;
        if self.all_skills {
            self.filter.focus_handle(cx).focus(window, cx);
        } else {
            (self.kind, self.selected) = (Kind::default(), None);
            self.filter.update(cx, |filter, cx| filter.set_value("", window, cx));
            self.focus.focus(window, cx);
        }
        self.build(cx);
    }

    fn typed(&mut self, _: &Entity<InputState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => self.build(cx),
            InputEvent::PressEnter { .. } => {
                if let Some(at) = self.selected {
                    self.use_skill(at, window, cx);
                }
            }
            _ => {}
        }
    }

    fn next(&self, from: Option<usize>, step: isize) -> Option<usize> {
        let count = self.skills.len() as isize;
        let start = from.map_or(if step > 0 { -1 } else { count }, |at| at as isize);
        (count > 0).then(|| (start + step).rem_euclid(count) as usize)
    }

    fn pressed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.filter.focus_handle(cx).is_focused(window) {
            return;
        }
        let step = match event.keystroke.key.as_str() {
            "down" => 1,
            "up" => -1,
            _ => return,
        };
        self.selected = self.next(self.selected, step);
        if let Some(line) = self.lines.iter().position(|line| self.selected.map(Line::Skill) == Some(*line)) {
            self.list.scroll_to_reveal_item(line);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn show(&mut self, kind: usize, cx: &mut Context<Self>) {
        self.kind = Kind::ALL[kind].0;
        self.build(cx);
    }

    /// Writes `/name` in the message. The tray closes first, so the message has the keyboard.
    fn use_skill(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.skills.get(at) else { return };
        let skill = Attachment::Skill { name: row.name.to_string() };
        window.dispatch_action(Box::new(go::Close), cx);
        window.dispatch_action(Box::new(go::Attach(skill)), cx);
    }

    fn read_rule(&mut self, source: &Source, window: &mut Window, cx: &mut Context<Self>) {
        let action: Box<dyn Action> = match source {
            Source::Disk(path) => {
                let path = match path.strip_prefix("~/").zip(std::env::home_dir()) {
                    Some((rest, home)) => home.join(rest),
                    None => PathBuf::from(path),
                };
                return cx.open_with_system(&path);
            }
            Source::Proposed(decision) => Box::new(Open(Overlay::Rule(decision.clone()))),
            Source::Repo { repo, path } => {
                Box::new(Go(Target::File { repo: repo.clone(), path: path.clone(), line: None }))
            }
        };
        window.dispatch_action(Box::new(go::Close), cx);
        window.dispatch_action(action, cx);
    }

    fn mute(&mut self, server: &str, muted: bool, cx: &mut Context<Self>) {
        cx.command(Command::MuteServer { thread: self.thread.clone(), server: server.into(), muted });
    }

    /// The new threads start with the servers of this one.
    fn mute_by_default(&mut self, cx: &mut Context<Self>) {
        let mut settings = cx.settings().clone();
        settings.claude.muted.clone_from(&self.muted);
        settings.claude.muted.sort();
        cx.command(Command::UpdateSettings(settings.into()));
    }

    fn start_fresh(&mut self, cx: &mut Context<Self>) {
        limits::start_fresh(self.thread.clone(), cx);
    }
}

impl Focusable for Tray {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
