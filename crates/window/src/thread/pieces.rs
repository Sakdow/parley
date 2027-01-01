//! The lines of a conversation, computed from the replica. No drawing here, so the tests are simple.

use protocol::{replica::OpenThread, *};
use std::collections::{HashMap, HashSet};

/// One element of the list. Two equal pieces have the same content and the same height, so the list
/// measures again only the pieces that change.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// The line at the top of a thread that continues the conversation of another one.
    Branched,
    /// What the user asks.
    You {
        turn: u32,
        queued: bool,
    },
    /// A line about the thread itself: a review that joins, files that come back.
    Event {
        turn: u32,
    },
    /// The steps between two texts, in one line that opens.
    Work {
        turn: u32,
        from: u32,
        until: u32,
        running: bool,
    },
    Think {
        turn: u32,
        step: u32,
    },
    Say {
        turn: u32,
        step: u32,
    },
    Raw {
        turn: u32,
        step: u32,
    },
    /// One tool, on its own line.
    Tool {
        turn: u32,
        step: u32,
    },
    /// The plan that Claude proposes, with the buttons that accept it while it waits.
    Plan {
        turn: u32,
        step: u32,
        state: ToolState,
    },
    /// The text that Claude writes now.
    Live {
        turn: u32,
    },
    Ended {
        turn: u32,
    },
    /// The size of the changes of an earlier turn.
    PastChanges {
        turn: u32,
    },
    /// The files of the last turn that changed files, on one line. Their diff is in the panel.
    Changes {
        turn: u32,
    },
    Delivery {
        id: DeliveryId,
        done: usize,
    },
    /// The checks of a pull request that the delivery above opened.
    Checks {
        pull: PullId,
    },
    /// The pull request of a delivery is in its base.
    Merged {
        pull: PullId,
    },
    /// What a colleague said of the pull request of a delivery.
    Opinion {
        pull: PullId,
        by: String,
        state: ReviewerState,
    },
    /// The card of a review in a work thread. It draws again when a pass ends.
    Joined {
        pull: PullId,
        concluded: Option<Timestamp>,
    },
    /// A point that Claude writes in a review, on its own line.
    Point {
        turn: u32,
        step: u32,
    },
    /// A question of Claude that has its answer. The time changes with the answer.
    Asked {
        id: DecisionId,
        answered: Option<Timestamp>,
    },
    /// The subagents that Claude starts in a turn, on one line. The panel shows them.
    Team {
        turn: u32,
    },
    /// What the step of a work must do, at the top of its part of the conversation.
    Task,
    /// A step of a work starts here, in the conversation of all the steps.
    Step {
        turn: u32,
    },
    /// The app started the step again.
    Again {
        turn: u32,
    },
    /// What the user said for a step that did not start.
    Note {
        at: usize,
    },
    /// The step has no message yet.
    Quiet,
    /// What a step did, by its place in the log of the work.
    Did {
        at: usize,
        /// The user accepted what the step gave, so the line names the user.
        accepted: bool,
    },
    /// Claude read the ticket and asked these questions.
    Read {
        asked: usize,
    },
    /// A summary stands for the messages before it, unless the user shows them.
    Summary {
        turn: u32,
        /// `None` when the engine has older messages.
        count: Option<usize>,
        shown: bool,
    },
}

impl Piece {
    /// A line of the work of Claude. Two of them follow each other without the space of a paragraph.
    pub fn is_line(&self) -> bool {
        matches!(
            self,
            Self::Tool { .. }
                | Self::Think { .. }
                | Self::Work { .. }
                | Self::Point { .. }
                | Self::Asked { .. }
                | Self::Team { .. }
                | Self::Did { .. }
                | Self::Merged { .. }
                | Self::Opinion { .. }
                | Self::Read { .. }
        )
    }
}

/// How a thread shows the work of Claude.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Show {
    pub detail: Detail,
    pub group_tools: bool,
}

/// What the thread shows from outside its page.
#[derive(Debug, Default)]
pub struct Around<'a> {
    /// When the last pass of the review of the thread ended.
    pub concluded: Option<Timestamp>,
    /// The pull requests that each delivery opened, among those that the state knows.
    pub opened: HashMap<DeliveryId, Vec<PullId>>,
    /// What happened to the pull requests of the deliveries, the last event first.
    pub happened: Vec<(Timestamp, Piece)>,
    /// The closed questions of the thread, the first one first.
    pub asked: Vec<&'a Decision>,
    pub steps: Option<Steps<'a>>,
    /// The page beside the conversation shows the passes of the review.
    pub hides_passes: bool,
    /// The turns of the summaries whose messages show. `None` shows all the messages.
    pub unfolded: Option<&'a HashSet<u32>>,
}

/// The steps of the work that owns the conversation.
#[derive(Debug, Clone, Copy)]
pub struct Steps<'a> {
    pub work: &'a Work,
    pub shows: &'a Shows,
}

/// What the conversation of a work shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Shows {
    #[default]
    All,
    /// What Claude read and asked before its work.
    Ticket,
    /// The key of the only step to show.
    Step(String),
}

/// What the steps did, in the order of the conversation.
struct Events<'a>(std::iter::Peekable<Box<dyn Iterator<Item = (usize, &'a WorkEvent, bool)> + 'a>>);

impl<'a> Events<'a> {
    /// `from` is the start of the first turn that the window has. The older events wait for the older turns.
    fn of(steps: Option<Steps<'a>>, only: Option<&'a WorkStep>, from: Option<Timestamp>) -> Self {
        let log = steps.into_iter().flat_map(|steps| {
            let planned = steps.work.log.iter().rposition(|event| matches!(event.did, StepDid::Planned { .. }));
            steps.work.log.iter().enumerate().map(move |(at, event)| {
                let step = steps.work.step(&event.step);
                let accepted = step.is_some_and(|step| step.model.stop && step.state == StepState::Done);
                (at, event, accepted && planned == Some(at))
            })
        });
        let shows = move |(_, event, _): &(usize, &WorkEvent, bool)| {
            only.is_none_or(|only| only.key == event.step) && from.is_none_or(|from| event.at >= from)
        };
        Self((Box::new(log.filter(shows)) as Box<dyn Iterator<Item = _>>).peekable())
    }

    /// What happened until this time, or all of it.
    fn until(&mut self, time: Option<Timestamp>, pieces: &mut Vec<Piece>) {
        while let Some((at, _, accepted)) = self.0.next_if(|(_, event, _)| time.is_none_or(|time| event.at <= time)) {
            pieces.push(Piece::Did { at, accepted });
        }
    }
}

/// The tab of the ticket: the questions of Claude with the answers of the user.
fn on_ticket(around: &Around) -> Vec<Piece> {
    let asked = around.asked.iter().map(|one| Piece::Asked { id: one.id.clone(), answered: one.answered_at });
    match around.asked.len() {
        0 => vec![Piece::Quiet],
        count => std::iter::once(Piece::Read { asked: count }).chain(asked).collect(),
    }
}

pub fn build(thread: &Thread, open: &OpenThread, show: Show, around: &Around) -> Vec<Piece> {
    let mut pieces = Vec::with_capacity(open.turns.len() * 4);
    let shows = around.steps.map(|steps| steps.shows);
    if shows == Some(&Shows::Ticket) {
        return on_ticket(around);
    }
    let only = around.steps.and_then(|steps| match steps.shows {
        Shows::Step(key) => steps.work.step(key),
        Shows::All | Shows::Ticket => None,
    });
    if let Some(step) = only {
        if step.runs == 0 {
            pieces.extend((0..step.notes.len()).map(|at| Piece::Note { at }));
            pieces.push(Piece::Quiet);
            return pieces;
        }
        pieces.push(Piece::Task);
    }
    let first = open.turns.values().next().filter(|_| open.more).map(|turn| turn.started_at);
    let mut events = Events::of(around.steps, only, first);
    let (mut kept, mut last) = (only.is_none(), None);
    let mut deliveries: Vec<&Delivery> = open.deliveries.values().collect();
    deliveries.sort_by_key(|delivery| std::cmp::Reverse(delivery.at));
    let card = open.changes_turn().map(|turn| turn.index);
    if thread.branched_from.is_some() && !open.more {
        pieces.push(Piece::Branched);
    }
    // An event before the older messages waits for them.
    let mut happened: Vec<&(Timestamp, Piece)> = around.happened.iter().filter(|_| only.is_none()).collect();
    if let Some(first) = first {
        happened.retain(|(at, _)| *at >= first);
    }
    for (&index, turn) in &open.turns {
        // A message that waits shows above the message box.
        if super::queue::waits(turn) {
            continue;
        }
        while let Some(delivery) = deliveries.pop_if(|delivery| delivery.at < turn.started_at) {
            if kept {
                delivered(&mut pieces, delivery, around);
            }
        }
        while let Some((_, event)) = happened.pop_if(|(at, _)| *at < turn.started_at) {
            pieces.push(event.clone());
        }
        events.until(Some(turn.started_at), &mut pieces);
        if around.hides_passes && matches!(turn.origin, Origin::Review { .. }) {
            continue;
        }
        let step = around.steps.and_then(|steps| steps.work.step_of(&turn.id));
        kept = only.is_none_or(|only| step.is_some_and(|step| step.key == only.key));
        if !kept {
            continue;
        }
        if let Some(step) = step.filter(|step| only.is_none() && last != Some(&step.key)) {
            last = Some(&step.key);
            pieces.push(Piece::Step { turn: index });
        }
        if around.steps.is_none() && turn.summarized && turn.summarizes() && !turn.state.is_open() {
            summarized(&mut pieces, index, open.more, around);
            continue;
        }
        match &turn.origin {
            Origin::Joined { pull } => {
                let here = thread.pulls().any(|p| p == pull);
                pieces.push(if here {
                    Piece::Joined { pull: pull.clone(), concluded: around.concluded }
                } else {
                    Piece::Event { turn: index }
                });
                continue;
            }
            origin if !origin.calls_claude() => {
                pieces.push(Piece::Event { turn: index });
                continue;
            }
            Origin::Background => pieces.push(Piece::Event { turn: index }),
            _ if turn.step.is_some() && turn.text.is_empty() => {
                if step.is_some_and(|step| step.turns.first() != Some(&turn.id)) {
                    pieces.push(Piece::Again { turn: index });
                }
            }
            _ => pieces.push(Piece::You { turn: index, queued: turn.state == TurnState::Queued }),
        }
        // In the normal mode, a finished turn folds its work behind one line, grouped or not while it ran.
        let folds = show.detail == Detail::Normal && !turn.state.is_open();
        let asked = Asked::of(turn, &around.asked);
        if show.group_tools || folds {
            steps(&mut pieces, turn, open, show.detail, asked);
        } else {
            each_step(&mut pieces, turn, open, show.detail, asked);
        }
        if turn.state == TurnState::Running && !open.live.is_empty() {
            pieces.push(Piece::Live { turn: index });
        }
        if matches!(turn.state, TurnState::Stopped | TurnState::Interrupted | TurnState::Failed { .. }) {
            pieces.push(Piece::Ended { turn: index });
        }
        if around.steps.is_some_and(|steps| tells_the_change(steps.work, turn)) {
            continue;
        }
        if card == Some(index) {
            pieces.push(Piece::Changes { turn: index });
        } else if !turn.state.is_open() && !turn.changed.is_empty() {
            pieces.push(Piece::PastChanges { turn: index });
        }
    }
    if kept {
        for delivery in deliveries.into_iter().rev() {
            delivered(&mut pieces, delivery, around);
        }
    }
    pieces.extend(happened.into_iter().rev().map(|(_, event)| event.clone()));
    events.until(None, &mut pieces);
    if pieces == [Piece::Task] {
        pieces.push(Piece::Quiet);
    }
    pieces
}

/// The messages of the user and of Claude, also those that a folded summary stands for.
pub(super) fn messages(pieces: &[Piece]) -> usize {
    let of = |piece: &Piece| match piece {
        Piece::You { queued: false, .. } | Piece::Say { .. } => 1,
        Piece::Summary { count, shown: false, .. } => count.unwrap_or_default(),
        _ => 0,
    };
    pieces.iter().map(of).sum()
}

/// The card of a summary takes the place of the messages before it.
fn summarized(pieces: &mut Vec<Piece>, turn: u32, more: bool, around: &Around) {
    let count = messages(pieces);
    let shown = around.unfolded.is_none_or(|unfolded| unfolded.contains(&turn));
    if !shown {
        pieces.clear();
    }
    pieces.push(Piece::Summary { turn, count: (!more).then_some(count), shown });
}

/// The log has a line for the files of this turn.
fn tells_the_change(work: &Work, turn: &Turn) -> bool {
    let is_change = |event: &WorkEvent| matches!(event.did, StepDid::Changed { .. });
    work.log.iter().any(|event| is_change(event) && event.turn.as_ref() == Some(&turn.id))
}

fn delivered(pieces: &mut Vec<Piece>, delivery: &Delivery, around: &Around) {
    let done = delivery.steps.iter().filter(|step| step.state == DeliveryState::Done).count();
    pieces.push(Piece::Delivery { id: delivery.id.clone(), done });
    let opened = around.opened.get(&delivery.id).into_iter().flatten();
    pieces.extend(opened.map(|pull| Piece::Checks { pull: pull.clone() }));
}

/// The closed questions of one turn that have no line yet, the last one first.
struct Asked<'a>(Vec<&'a Decision>);

impl<'a> Asked<'a> {
    fn of(turn: &Turn, all: &[&'a Decision]) -> Self {
        Self(all.iter().rev().filter(|one| one.turn.as_ref() == Some(&turn.id)).copied().collect())
    }

    /// The questions that Claude asked before this step, or all of them.
    fn before(&mut self, step: Option<&Step>) -> Vec<Piece> {
        let is_past = |one: &mut &Decision| step.is_none_or(|step| one.created_at < step.at);
        let next = || self.0.pop_if(is_past).map(|one| Piece::Asked { id: one.id.clone(), answered: one.answered_at });
        std::iter::from_fn(next).collect()
    }
}

/// The steps of the main conversation. Those of a subagent show in its own view.
fn steps(pieces: &mut Vec<Piece>, turn: &Turn, open: &OpenThread, detail: Detail, mut asked: Asked) {
    let running = turn.state == TurnState::Running;
    let hides = !asked.0.is_empty();
    let main = open.steps_of(&turn.id).filter(|step| shown(step, detail) && !(hides && asks(step)));
    let steps: Vec<&Step> = main.collect();
    let is_text = |step: &&&Step| matches!(step.body, StepBody::Say { .. } | StepBody::Raw { .. });
    // In the normal mode, all that comes before the last action folds in one line with it.
    let answer = match detail {
        Detail::Normal => steps.len() - steps.iter().rev().take_while(is_text).count(),
        Detail::Detailed | Detail::Full => 0,
    };
    // The answer to a message that came during the work shows, also when the work goes on after it.
    let reply = steps.iter().find(is_text).filter(|_| turn.during).map(|step| step.index);
    let mut work = None;
    let close = |work: &mut Option<(u32, u32)>, pieces: &mut Vec<Piece>, running: bool| {
        if let Some((from, until)) = work.take() {
            pieces.push(Piece::Work { turn: turn.index, from, until, running });
        }
    };
    for (position, step) in steps.iter().enumerate() {
        let at = (turn.index, step.index);
        let folded = position < answer && reply != Some(step.index);
        let said = asked.before(Some(step));
        if !said.is_empty() {
            close(&mut work, pieces, false);
            pieces.extend(said);
        }
        match &step.body {
            StepBody::Say { .. } if !folded => {
                close(&mut work, pieces, false);
                pieces.push(Piece::Say { turn: at.0, step: at.1 });
            }
            StepBody::Raw { .. } if !folded => {
                close(&mut work, pieces, false);
                pieces.push(Piece::Raw { turn: at.0, step: at.1 });
            }
            StepBody::Think { .. } if detail == Detail::Full => {
                close(&mut work, pieces, false);
                pieces.push(Piece::Think { turn: at.0, step: at.1 });
            }
            StepBody::Tool(tool) if tool.verb == ToolVerb::Agent => {
                if let Some(line) = agent_line(pieces, at, detail) {
                    close(&mut work, pieces, false);
                    pieces.push(line);
                }
            }
            StepBody::Tool(tool) if tool.name == PLAN_DONE => {
                close(&mut work, pieces, false);
                pieces.push(Piece::Plan { turn: at.0, step: at.1, state: tool.state });
            }
            StepBody::Tool(tool) if is_point(tool) => {
                close(&mut work, pieces, false);
                pieces.push(Piece::Point { turn: at.0, step: at.1 });
            }
            _ => work = Some((work.map_or(at.1, |(from, _)| from), at.1)),
        }
    }
    let at_work = running && open.live.is_empty();
    let said = asked.before(None);
    close(&mut work, pieces, at_work && said.is_empty());
    pieces.extend(said);
    let shows_work = matches!(pieces.last(), Some(Piece::Work { running: true, .. }));
    if at_work && !shows_work {
        let next = steps.last().map_or(0, |step| step.index + 1);
        pieces.push(Piece::Work { turn: turn.index, from: next, until: next, running: true });
    }
}

/// Each text and each tool on its own line, in the order of the turn.
fn each_step(pieces: &mut Vec<Piece>, turn: &Turn, open: &OpenThread, detail: Detail, mut asked: Asked) {
    let hides = !asked.0.is_empty();
    let main = open.steps_of(&turn.id).filter(|step| shown(step, detail) && !(hides && asks(step)));
    let last = lines(pieces, turn.index, main, detail, &mut asked);
    pieces.extend(asked.before(None));
    if turn.state == TurnState::Running && open.live.is_empty() {
        working(pieces, turn.index, last);
    }
}

/// A step of the main conversation. A change of the task list shows only in the full mode: the list itself is under
/// the message box and in the panel of the agents.
fn shown(step: &Step, detail: Detail) -> bool {
    let task = matches!(&step.body, StepBody::Tool(tool) if TASK_TOOLS.contains(&tool.name.as_str()));
    step.parent().is_none() && (!task || detail == Detail::Full)
}

const TASK_TOOLS: [&str; 5] = ["TodoWrite", "TaskCreate", "TaskUpdate", "TaskList", "TaskGet"];

/// In the normal mode, the subagents of a turn share one line. In the other modes, each one has its line.
fn agent_line(pieces: &[Piece], (turn, step): (u32, u32), detail: Detail) -> Option<Piece> {
    match detail {
        Detail::Normal if pieces.iter().rev().any(|piece| *piece == Piece::Team { turn }) => None,
        Detail::Normal => Some(Piece::Team { turn }),
        Detail::Detailed | Detail::Full => Some(Piece::Tool { turn, step }),
    }
}

/// One piece for each step. Gives the index after the last step, and whether its tool still runs.
fn lines<'a>(
    pieces: &mut Vec<Piece>,
    turn: u32,
    steps: impl Iterator<Item = &'a Step>,
    detail: Detail,
    asked: &mut Asked,
) -> Option<(u32, bool)> {
    let mut last = None;
    for step in steps {
        pieces.extend(asked.before(Some(step)));
        let tool_runs = matches!(&step.body, StepBody::Tool(tool) if tool.state == ToolState::Running);
        last = Some((step.index + 1, tool_runs));
        pieces.push(match &step.body {
            StepBody::Say { .. } => Piece::Say { turn, step: step.index },
            StepBody::Raw { .. } => Piece::Raw { turn, step: step.index },
            StepBody::Think { .. } if detail == Detail::Full => Piece::Think { turn, step: step.index },
            StepBody::Think { .. } => continue,
            StepBody::Tool(tool) if tool.name == PLAN_DONE => Piece::Plan { turn, step: step.index, state: tool.state },
            StepBody::Tool(tool) if is_point(tool) => Piece::Point { turn, step: step.index },
            StepBody::Tool(tool) if tool.verb == ToolVerb::Agent => {
                match agent_line(pieces, (turn, step.index), detail) {
                    Some(line) => line,
                    None => continue,
                }
            }
            StepBody::Tool(_) => Piece::Tool { turn, step: step.index },
        });
    }
    last
}

/// A question to the user. When it has a line of its own, the call says nothing more.
fn asks(step: &Step) -> bool {
    let name = |tool: &ToolStep| matches!(tool.name.rsplit("__").next(), Some("AskUserQuestion" | "ask_decision"));
    matches!(&step.body, StepBody::Tool(tool) if name(tool))
}

/// A call that wrote a point of a review. A refused call stays in the work, where Claude tries again.
fn is_point(tool: &ToolStep) -> bool {
    tool.verb == ToolVerb::App && tool.name.rsplit("__").next() == Some("add_point") && tool.state != ToolState::Failed
}

/// The line that says that Claude works. A running tool shows its own spinner, so the line comes only after a
/// finished step.
fn working(pieces: &mut Vec<Piece>, turn: u32, last: Option<(u32, bool)>) {
    let (next, tool_runs) = last.unwrap_or((0, false));
    if !tool_runs {
        pieces.push(Piece::Work { turn, from: next, until: next, running: true });
    }
}

/// The part of the old list to replace: `range` of the old pieces becomes `count` new pieces.
pub fn changed(old: &[Piece], new: &[Piece]) -> Option<(std::ops::Range<usize>, usize)> {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    if start == old.len() && start == new.len() {
        return None;
    }
    let end = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    Some((start..old.len() - end, new.len() - end - start))
}

/// What a group of steps did, for its line: read, changed and executed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub read: usize,
    pub changed: usize,
    pub commands: usize,
    pub searches: usize,
    pub skills: usize,
    pub agents: usize,
    pub failed: usize,
    pub others: usize,
}

impl Tally {
    pub fn of<'a>(steps: impl Iterator<Item = &'a Step>) -> Self {
        let mut tally = Self::default();
        let (mut read, mut changed) = (Vec::new(), Vec::new());
        for step in steps {
            let StepBody::Tool(tool) = &step.body else { continue };
            match tool.verb {
                ToolVerb::Read => read.push(tool.target.as_str()),
                ToolVerb::Edit | ToolVerb::Write => changed.push(tool.target.as_str()),
                ToolVerb::Run => tally.commands += 1,
                ToolVerb::Search | ToolVerb::Fetch => tally.searches += 1,
                ToolVerb::Skill => tally.skills += 1,
                ToolVerb::Agent => tally.agents += 1,
                _ => tally.others += 1,
            }
            tally.failed += usize::from(tool.state == ToolState::Failed);
        }
        for files in [&mut read, &mut changed] {
            files.sort_unstable();
            files.dedup();
        }
        Self { read: read.len(), changed: changed.len(), ..tally }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures::{decision, page, thread, ticket, turn, work, work_step};
    use protocol::replica::Replica;

    fn step(turn: &Turn, index: u32, body: StepBody) -> Step {
        let id = format!("{}-{index}", turn.id).into();
        Step { id, thread: turn.thread.clone(), turn: turn.id.clone(), index, at: Timestamp(0), body }
    }

    fn say(text: &str) -> StepBody {
        StepBody::Say { text: text.into(), parent: None }
    }

    fn tool(verb: ToolVerb, target: &str) -> StepBody {
        StepBody::Tool(ToolStep {
            call: target.into(),
            name: "Tool".into(),
            verb,
            target: target.into(),
            input: serde_json::Value::Null,
            output: None,
            state: ToolState::Done,
            ended_at: None,
            parent: None,
            cause: None,
            background: false,
            stopped: false,
            resumes: None,
        })
    }

    fn under(parent: &str, body: StepBody) -> StepBody {
        match body {
            StepBody::Say { text, .. } => StepBody::Say { text, parent: Some(parent.into()) },
            StepBody::Tool(tool) => StepBody::Tool(ToolStep { parent: Some(parent.into()), ..tool }),
            other => other,
        }
    }

    fn running(body: StepBody) -> StepBody {
        match body {
            StepBody::Tool(tool) => StepBody::Tool(ToolStep { state: ToolState::Running, ..tool }),
            other => other,
        }
    }

    /// The main conversation starts a subagent `c1`, which reads a file and says what it finds.
    fn with_an_agent(agent_runs: bool) -> Vec<StepBody> {
        let call = tool(ToolVerb::Agent, "c1");
        vec![
            say("I ask a subagent."),
            if agent_runs { running(call) } else { call },
            under("c1", say("I look.")),
            under("c1", tool(ToolVerb::Read, "a.rs")),
            under("c1", say("Found it.")),
        ]
    }

    fn pieces(state: TurnState, steps: Vec<StepBody>, detail: Detail) -> Vec<Piece> {
        shown(state, steps, Show { detail, group_tools: true })
    }

    fn shown(state: TurnState, steps: Vec<StepBody>, show: Show) -> Vec<Piece> {
        lines_of(Turn { state, ..turn("t", &thread("a"), 0) }, steps, show)
    }

    fn lines_of(turn: Turn, steps: Vec<StepBody>, show: Show) -> Vec<Piece> {
        let thread = thread("a");
        let mut page = page(thread.clone());
        page.steps = steps.into_iter().enumerate().map(|(index, body)| step(&turn, index as u32, body)).collect();
        page.turns = vec![turn];
        let mut replica = Replica::default();
        replica.load_thread(page);
        build(&thread, &replica.open[&thread.id], show, &Around::default())
    }

    fn turn_of_work() -> Vec<StepBody> {
        vec![
            say("I look."),
            tool(ToolVerb::Read, "a.rs"),
            say("I change it."),
            tool(ToolVerb::Edit, "a.rs"),
            say("It is done."),
        ]
    }

    #[test]
    fn a_finished_turn_is_one_line_and_the_answer() {
        assert_eq!(
            pieces(TurnState::Done, turn_of_work(), Detail::Normal),
            [
                Piece::You { turn: 0, queued: false },
                Piece::Work { turn: 0, from: 0, until: 3, running: false },
                Piece::Say { turn: 0, step: 4 },
            ]
        );
    }

    fn at(second: i64, step: Step) -> Step {
        Step { at: Timestamp(second), ..step }
    }

    #[test]
    fn a_closed_question_cuts_the_work_where_claude_asked_it() {
        let thread = thread("a");
        let turn = Turn { state: TurnState::Done, ..turn("t", &thread, 0) };
        let ask = match tool(ToolVerb::App, "ask") {
            StepBody::Tool(tool) => StepBody::Tool(ToolStep { name: "mcp__app__ask_decision".into(), ..tool }),
            other => other,
        };
        let bodies = [tool(ToolVerb::Read, "a.rs"), ask, tool(ToolVerb::Edit, "a.rs"), say("It is done.")];
        let mut page = page(thread.clone());
        let steps = bodies.into_iter().enumerate();
        page.steps = steps.map(|(index, body)| at(index as i64 * 10, step(&turn, index as u32, body))).collect();
        page.turns = vec![turn.clone()];
        let mut replica = Replica::default();
        replica.load_thread(page);
        let closed = |id: &str, asked| Decision {
            turn: Some(turn.id.clone()),
            created_at: Timestamp(asked),
            answered_at: Some(Timestamp(19)),
            ..decision(id, &thread)
        };
        let (first, last) = (closed("d", 11), closed("late", 40));
        let around = Around { asked: vec![&first, &last], ..Around::default() };
        let show = |group_tools| Show { detail: Detail::Normal, group_tools };
        let asked = |id: &str| Piece::Asked { id: id.into(), answered: Some(Timestamp(19)) };
        let wanted = [
            Piece::You { turn: 0, queued: false },
            Piece::Work { turn: 0, from: 0, until: 0, running: false },
            asked("d"),
            Piece::Work { turn: 0, from: 2, until: 2, running: false },
            Piece::Say { turn: 0, step: 3 },
            asked("late"),
        ];
        assert_eq!(build(&thread, &replica.open[&thread.id], show(true), &around), wanted);
    }

    /// Two exchanges, a summary, then a third one.
    fn summarized_talk(change: impl FnOnce(&mut Turn), unfolded: Option<&HashSet<u32>>) -> Vec<Piece> {
        summarized_talks(change, unfolded, false)
    }

    /// The same, with a second summary at the end.
    fn summarized_talks(change: impl FnOnce(&mut Turn), unfolded: Option<&HashSet<u32>>, twice: bool) -> Vec<Piece> {
        let thread = thread("a");
        let done = |id: &str, index| Turn { state: TurnState::Done, ..turn(id, &thread, index) };
        let mut summary = Turn { text: "/compact".into(), summarized: true, ..done("summary", 2) };
        change(&mut summary);
        let talk = [done("one", 0), done("two", 1), done("three", 3)];
        let again = Turn { id: "again".into(), index: 4, ..summary.clone() };
        let mut page = page(thread.clone());
        page.steps = talk.iter().map(|turn| step(turn, 0, say("Yes."))).collect();
        page.turns = talk.into_iter().chain([summary]).chain(twice.then_some(again)).collect();
        let mut replica = Replica::default();
        replica.load_thread(page);
        let show = Show { detail: Detail::Normal, group_tools: true };
        build(&thread, &replica.open[&thread.id], show, &Around { unfolded, ..Around::default() })
    }

    #[test]
    fn a_summary_stands_for_the_messages_before_it() {
        let (none, all) = (HashSet::new(), HashSet::from([2]));
        let last = [Piece::You { turn: 3, queued: false }, Piece::Say { turn: 3, step: 0 }];
        let folded = summarized_talk(|_| {}, Some(&none));
        assert_eq!(folded[0], Piece::Summary { turn: 2, count: Some(4), shown: false });
        assert_eq!(folded[1..], last);
        for shown in [summarized_talk(|_| {}, Some(&all)), summarized_talk(|_| {}, None)] {
            assert_eq!(shown.len(), 7);
            assert_eq!(shown[4], Piece::Summary { turn: 2, count: Some(4), shown: true });
        }
    }

    #[test]
    fn a_second_summary_counts_the_messages_of_the_first_one() {
        for unfolded in [HashSet::new(), HashSet::from([4]), HashSet::from([2, 4])] {
            let pieces = summarized_talks(|_| {}, Some(&unfolded), true);
            let shown = unfolded.contains(&4);
            assert_eq!(pieces.last(), Some(&Piece::Summary { turn: 4, count: Some(6), shown }), "{unfolded:?}");
        }
    }

    #[test]
    fn a_summary_that_did_not_come_hides_nothing() {
        let none = HashSet::new();
        let is_card = |piece: &Piece| matches!(piece, Piece::Summary { .. });
        let runs = summarized_talk(|turn| turn.state = TurnState::Running, Some(&none));
        let stopped = summarized_talk(|turn| (turn.state, turn.summarized) = (TurnState::Stopped, false), Some(&none));
        // Claude Code can also summarize by itself in the middle of a turn. The message of the user stays.
        let alone = summarized_talk(|turn| turn.text = "Go on".into(), Some(&none));
        for pieces in [runs, stopped, alone] {
            assert!(!pieces.iter().any(is_card));
            assert!(pieces.contains(&Piece::You { turn: 0, queued: false }));
        }
    }

    #[test]
    fn a_conversation_beside_its_review_shows_only_what_the_user_asked() {
        let thread = thread("a");
        let pass = Turn { origin: Origin::Review { pull: "p".into() }, ..turn("pass", &thread, 0) };
        let question = turn("question", &thread, 1);
        let mut page = page(thread.clone());
        page.steps = vec![step(&pass, 0, say("I read it.")), step(&question, 0, say("Yes."))];
        page.turns = vec![pass, question];
        let mut replica = Replica::default();
        replica.load_thread(page);
        let show = Show { detail: Detail::Normal, group_tools: true };
        let shown = |hides_passes| {
            let around = Around { hides_passes, ..Around::default() };
            build(&thread, &replica.open[&thread.id], show, &around)
        };
        assert!(shown(false).contains(&Piece::Say { turn: 0, step: 0 }));
        assert!(!shown(true).contains(&Piece::Say { turn: 0, step: 0 }));
        assert!(shown(true).contains(&Piece::Say { turn: 1, step: 0 }));
    }

    /// The conversation of a work: the plan, a message of the user, then the code, that ran two times.
    #[test]
    fn a_step_shows_only_its_part_of_the_conversation() {
        let thread = thread("a");
        let of_step = |id: &str, index, key: &str| Turn {
            text: String::new(),
            step: Some(key.into()),
            state: TurnState::Done,
            ..turn(id, &thread, index)
        };
        let turns =
            vec![of_step("turn-plan", 0, "plan"), of_step("turn-code", 1, "code"), of_step("turn-again", 2, "code")];
        let mut page = page(thread.clone());
        page.steps = turns.iter().map(|turn| step(turn, 0, say("Done."))).collect();
        page.turns = turns;
        let mut replica = Replica::default();
        replica.load_thread(page);
        let mut code = work_step("code", StepState::Done);
        code.turns.push("turn-again".into());
        let later = WorkStep {
            runs: 0,
            notes: vec![StepNote { text: "On the fast one".into(), ..StepNote::default() }],
            ..work_step("tests", StepState::Waiting)
        };
        let steps = vec![work_step("plan", StepState::Done), code, later];
        let work = Work { steps, ..work("w", &thread, &ticket("t")) };
        let show = Show { detail: Detail::Normal, group_tools: true };
        let part = |shows| {
            let around = Around { steps: Some(Steps { work: &work, shows: &shows }), ..Around::default() };
            build(&thread, &replica.open[&thread.id], show, &around)
        };
        let only = |key: &str| part(Shows::Step(key.into()));
        let said = |turn| Piece::Say { turn, step: 0 };
        assert_eq!(only("code"), [Piece::Task, said(1), Piece::Again { turn: 2 }, said(2)]);
        assert_eq!(only("tests"), [Piece::Note { at: 0 }, Piece::Quiet]);
        assert_eq!(part(Shows::Ticket), [Piece::Quiet]);
        let all = part(Shows::All);
        let starts = all.iter().filter(|piece| matches!(piece, Piece::Step { .. })).count();
        assert_eq!((starts, all.contains(&Piece::Task)), (2, false));
    }

    #[test]
    fn what_a_step_did_comes_after_its_turn_and_before_the_next_one() {
        let thread = Thread { work: Some("w".into()), ..thread("t") };
        let changed = FileStat { repo: "r".into(), path: "a.rs".into(), old_path: None, added: 1, removed: 0 };
        let of_step = |id: &str, index: u32, step: &str| Turn {
            step: Some(step.into()),
            text: String::new(),
            state: TurnState::Done,
            started_at: Timestamp(i64::from(index) * 10),
            changed: vec![changed.clone()],
            ..turn(id, &thread, index)
        };
        let turns = vec![of_step("turn-plan", 0, "plan"), of_step("turn-code", 1, "code")];
        let mut page = page(thread.clone());
        page.steps = turns.iter().map(|turn| step(turn, 0, say("Done."))).collect();
        page.turns = turns;
        let mut replica = Replica::default();
        replica.load_thread(page);
        let mut plan = work_step("plan", StepState::Done);
        plan.model.stop = true;
        let event = |at, step: &str, turn: Option<&str>, did| WorkEvent {
            at: Timestamp(at),
            step: step.into(),
            turn: turn.map(TurnId::from),
            secs: 0,
            did,
        };
        let log = vec![
            event(5, "plan", Some("turn-plan"), StepDid::Planned { lines: 3 }),
            event(15, "code", Some("turn-code"), StepDid::Changed { again: false }),
        ];
        let steps = vec![plan, work_step("code", StepState::Asks)];
        let work = Work { steps, log, ..work("w", &thread, &ticket("t")) };
        let show = Show { detail: Detail::Normal, group_tools: true };
        let part = |shows| {
            let around = Around { steps: Some(Steps { work: &work, shows: &shows }), ..Around::default() };
            build(&thread, &replica.open[&thread.id], show, &around)
        };
        let (planned, changed) = (Piece::Did { at: 0, accepted: true }, Piece::Did { at: 1, accepted: false });
        let said = |turn| Piece::Say { turn, step: 0 };
        assert_eq!(part(Shows::Step("code".into())), [Piece::Task, said(1), changed.clone()]);
        let all = part(Shows::All);
        let place = |piece: &Piece| all.iter().position(|one| one == piece).unwrap();
        assert!(place(&said(0)) < place(&planned) && place(&planned) < place(&Piece::Step { turn: 1 }));
        assert_eq!(all.last(), Some(&changed));
    }

    fn point(state: ToolState) -> StepBody {
        match tool(ToolVerb::App, "app.add_point") {
            StepBody::Tool(tool) => StepBody::Tool(ToolStep { name: "mcp__app__add_point".into(), state, ..tool }),
            other => other,
        }
    }

    #[test]
    fn a_point_of_a_review_has_its_own_line_and_a_refused_one_stays_in_the_work() {
        let steps = vec![
            tool(ToolVerb::Read, "a.rs"),
            point(ToolState::Done),
            tool(ToolVerb::Run, "npm test"),
            point(ToolState::Failed),
            point(ToolState::Done),
            say("Two points."),
        ];
        assert_eq!(
            pieces(TurnState::Done, steps, Detail::Normal),
            [
                Piece::You { turn: 0, queued: false },
                Piece::Work { turn: 0, from: 0, until: 0, running: false },
                Piece::Point { turn: 0, step: 1 },
                Piece::Work { turn: 0, from: 2, until: 3, running: false },
                Piece::Point { turn: 0, step: 4 },
                Piece::Say { turn: 0, step: 5 },
            ]
        );
    }

    #[test]
    fn the_answer_to_a_message_that_came_during_the_work_never_folds() {
        let steps = || {
            vec![
                tool(ToolVerb::Read, "a.rs"),
                say("Your answer."),
                tool(ToolVerb::Edit, "a.rs"),
                say("I go on."),
                tool(ToolVerb::Run, "npm test"),
                say("It is done."),
            ]
        };
        let work = |from, until, running| Piece::Work { turn: 0, from, until, running };
        let you = Piece::You { turn: 0, queued: false };
        let show = Show { detail: Detail::Normal, group_tools: true };
        let lines = |state, during, count| {
            let turn = Turn { state, during, ..turn("t", &thread("a"), 0) };
            lines_of(turn, steps().into_iter().take(count).collect(), show)
        };
        let answer = Piece::Say { turn: 0, step: 1 };
        assert_eq!(
            lines(TurnState::Done, true, 6),
            [you.clone(), work(0, 0, false), answer.clone(), work(2, 4, false), Piece::Say { turn: 0, step: 5 }]
        );
        assert_eq!(lines(TurnState::Running, true, 3), [you.clone(), work(0, 0, false), answer, work(2, 2, true)]);
        assert_eq!(lines(TurnState::Done, false, 6), [you, work(0, 4, false), Piece::Say { turn: 0, step: 5 }]);
    }

    #[test]
    fn the_detailed_mode_shows_each_text() {
        let pieces = pieces(TurnState::Done, turn_of_work(), Detail::Detailed);
        assert_eq!(pieces.iter().filter(|p| matches!(p, Piece::Say { .. })).count(), 3);
        assert_eq!(pieces.iter().filter(|p| matches!(p, Piece::Work { .. })).count(), 2);
    }

    #[test]
    fn without_groups_each_text_and_each_tool_has_its_line() {
        let mut steps = turn_of_work();
        steps.insert(1, StepBody::Think { text: "Where?".into(), parent: None });
        let show = Show { detail: Detail::Detailed, group_tools: false };
        let one = |step| Piece::Say { turn: 0, step };
        let tool = |step| Piece::Tool { turn: 0, step };
        assert_eq!(
            shown(TurnState::Done, steps.clone(), show),
            [Piece::You { turn: 0, queued: false }, one(0), tool(2), one(3), tool(4), one(5)]
        );
        let normal = Show { detail: Detail::Normal, ..show };
        assert_eq!(
            shown(TurnState::Done, steps.clone(), normal)[1..],
            [Piece::Work { turn: 0, from: 0, until: 4, running: false }, one(5)],
            "a finished turn folds in the normal mode"
        );
        let running = shown(TurnState::Running, steps, Show { detail: Detail::Full, ..show });
        assert_eq!(running[2], Piece::Think { turn: 0, step: 1 });
        assert_eq!(running.last(), Some(&Piece::Work { turn: 0, from: 6, until: 6, running: true }));
    }

    #[test]
    fn a_running_tool_is_the_last_line_without_a_second_one() {
        let mut steps = turn_of_work();
        let StepBody::Tool(running) = tool(ToolVerb::Run, "ls") else { unreachable!() };
        steps.push(StepBody::Tool(ToolStep { state: ToolState::Running, ..running }));
        let pieces = shown(TurnState::Running, steps, Show { detail: Detail::Normal, group_tools: false });
        assert_eq!(pieces.last(), Some(&Piece::Tool { turn: 0, step: 5 }));
    }

    #[test]
    fn a_turn_without_a_step_shows_that_claude_works() {
        assert_eq!(
            pieces(TurnState::Running, Vec::new(), Detail::Normal),
            [Piece::You { turn: 0, queued: false }, Piece::Work { turn: 0, from: 0, until: 0, running: true }]
        );
    }

    #[test]
    fn a_text_alone_is_not_folded() {
        assert_eq!(
            pieces(TurnState::Done, vec![say("Hello")], Detail::Normal),
            [Piece::You { turn: 0, queued: false }, Piece::Say { turn: 0, step: 0 }]
        );
    }

    #[test]
    fn the_main_conversation_hides_the_steps_of_a_subagent() {
        let show = Show { detail: Detail::Detailed, group_tools: false };
        assert_eq!(
            shown(TurnState::Done, with_an_agent(false), show),
            [Piece::You { turn: 0, queued: false }, Piece::Say { turn: 0, step: 0 }, Piece::Tool { turn: 0, step: 1 }]
        );
    }

    #[test]
    fn a_subagent_has_the_line_of_the_team_when_the_tools_fold() {
        let mut steps = vec![tool(ToolVerb::Read, "a.rs")];
        steps.extend(with_an_agent(false));
        steps.push(say("Done."));
        assert_eq!(
            pieces(TurnState::Done, steps, Detail::Normal),
            [
                Piece::You { turn: 0, queued: false },
                Piece::Work { turn: 0, from: 0, until: 1, running: false },
                Piece::Team { turn: 0 },
                Piece::Say { turn: 0, step: 6 },
            ]
        );
    }

    #[test]
    fn the_subagents_of_a_turn_share_one_line_while_it_runs() {
        let steps = vec![
            say("I ask two subagents."),
            running(tool(ToolVerb::Agent, "c1")),
            running(tool(ToolVerb::Agent, "c2")),
            under("c1", tool(ToolVerb::Read, "a.rs")),
        ];
        let show = Show { detail: Detail::Normal, group_tools: false };
        assert_eq!(
            shown(TurnState::Running, steps, show),
            [Piece::You { turn: 0, queued: false }, Piece::Say { turn: 0, step: 0 }, Piece::Team { turn: 0 }]
        );
    }

    #[test]
    fn only_the_changed_part_is_replaced() {
        let you = Piece::You { turn: 0, queued: false };
        let work = |until| Piece::Work { turn: 0, from: 0, until, running: true };
        let say = Piece::Say { turn: 0, step: 9 };
        let old = [you.clone(), work(1), say.clone()];
        assert_eq!(changed(&old, &[you.clone(), work(2), say.clone()]), Some((1..2, 1)));
        assert_eq!(changed(&old, &old), None);
        assert_eq!(changed(&old, &[you, work(1), say.clone(), say]), Some((3..3, 1)));
    }

    #[test]
    fn a_file_that_claude_reads_two_times_counts_one_time() {
        let thread = thread("a");
        let turn = turn("t", &thread, 0);
        let steps: Vec<Step> = ["a", "a", "b"]
            .iter()
            .enumerate()
            .map(|(index, path)| step(&turn, index as u32, tool(ToolVerb::Read, path)))
            .collect();
        assert_eq!(Tally::of(steps.iter()), Tally { read: 2, ..Tally::default() });
    }

    #[test]
    fn the_last_turn_that_changed_files_has_its_files_and_a_reverted_block_is_a_note() {
        let thread = thread("a");
        let stat = FileStat { repo: "repo".into(), path: "a.rs".into(), old_path: None, added: 3, removed: 1 };
        let changed = |id: &str, index: u32| Turn {
            changed: vec![stat.clone()],
            checkpoint: Some(format!("c{index}").into()),
            ..turn(id, &thread, index)
        };
        let block =
            RevertedBlock { repo: "repo".into(), path: "a.rs".into(), line: 4, context: String::new(), back: false };
        let restored = |id: &str, index: u32, block| Turn {
            origin: Origin::Restored { checkpoint: "c1".into(), files: 1, block },
            ..turn(id, &thread, index)
        };
        let mut page = page(thread.clone());
        page.turns = vec![changed("t0", 0), changed("t1", 1), restored("t2", 2, Some(block)), restored("t3", 3, None)];
        let mut replica = Replica::default();
        replica.load_thread(page);
        let open = &replica.open[&thread.id];
        assert_eq!(open.changes_turn().map(|turn| turn.index), Some(1));
        assert_eq!(
            build(&thread, open, Show { detail: Detail::Normal, group_tools: true }, &Around::default()),
            [
                Piece::You { turn: 0, queued: false },
                Piece::PastChanges { turn: 0 },
                Piece::You { turn: 1, queued: false },
                Piece::Changes { turn: 1 },
                Piece::Event { turn: 2 },
                Piece::Event { turn: 3 },
            ]
        );
    }

    #[test]
    fn the_checks_of_a_pull_request_come_under_its_delivery() {
        let thread = thread("a");
        let mut page = page(thread.clone());
        page.turns = vec![turn("t", &thread, 0)];
        let at = page.turns[0].started_at;
        let delivery = |id: &str, after| Delivery {
            id: id.into(),
            thread: thread.id.clone(),
            steps: Vec::new(),
            at: Timestamp(at.0 + after),
        };
        page.deliveries = vec![delivery("d1", 1), delivery("d2", 2)];
        let mut replica = Replica::default();
        replica.load_thread(page);
        let around = Around { opened: [("d1".into(), vec!["pr_1".into()])].into(), ..Around::default() };
        let show = Show { detail: Detail::Normal, group_tools: true };
        let pieces = build(&thread, &replica.open[&thread.id], show, &around);
        let delivered: Vec<&Piece> =
            pieces.iter().filter(|piece| matches!(piece, Piece::Delivery { .. } | Piece::Checks { .. })).collect();
        assert_eq!(
            delivered,
            [
                &Piece::Delivery { id: "d1".into(), done: 0 },
                &Piece::Checks { pull: "pr_1".into() },
                &Piece::Delivery { id: "d2".into(), done: 0 },
            ]
        );
    }
}
