//! The lines of a conversation, computed from the replica. No drawing here, so the tests are simple.

use protocol::{replica::OpenThread, *};
use std::collections::HashMap;

/// One element of the list. Two equal pieces have the same content and the same height, so the list
/// measures again only the pieces that change.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// The line at the top of a thread that continues the conversation of another one.
    Branched,
    /// What the user asks. `settled` counts what changes the height.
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
    Report {
        turn: u32,
        settled: usize,
        items: usize,
    },
    /// The files and the blocks of the last turn that changed files.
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
    /// The task of a subagent, above its conversation. `step` is its call in the main conversation.
    AgentHead {
        turn: u32,
        step: u32,
    },
    /// What a subagent gives back to the main conversation.
    AgentEnd {
        turn: u32,
        step: u32,
        done: bool,
    },
}

impl Piece {
    /// A line of the work of Claude. Two of them follow each other without the space of a paragraph.
    pub fn is_line(&self) -> bool {
        matches!(self, Self::Tool { .. } | Self::Think { .. } | Self::Work { .. } | Self::Point { .. })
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
pub struct Around {
    /// When the last pass of the review of the thread ended.
    pub concluded: Option<Timestamp>,
    /// The pull requests that each delivery opened, among those that the state knows.
    pub opened: HashMap<DeliveryId, Vec<PullId>>,
}

pub fn build(thread: &Thread, open: &OpenThread, show: Show, around: &Around) -> Vec<Piece> {
    let mut pieces = Vec::with_capacity(open.turns.len() * 4);
    let mut deliveries: Vec<&Delivery> = open.deliveries.values().collect();
    deliveries.sort_by_key(|delivery| std::cmp::Reverse(delivery.at));
    let card = changes_turn(open);
    if thread.branched_from.is_some() && !open.more {
        pieces.push(Piece::Branched);
    }
    for (&index, turn) in &open.turns {
        // A message that waits shows above the message box.
        if super::queue::waits(turn) {
            continue;
        }
        while let Some(delivery) = deliveries.pop_if(|delivery| delivery.at < turn.started_at) {
            delivered(&mut pieces, delivery, around);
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
            // The card of the changes shows the blocks that the user took out.
            Origin::Restored { block: Some(_), .. } => continue,
            origin if !origin.calls_claude() => {
                pieces.push(Piece::Event { turn: index });
                continue;
            }
            Origin::Background => pieces.push(Piece::Event { turn: index }),
            _ => pieces.push(Piece::You { turn: index, queued: turn.state == TurnState::Queued }),
        }
        if show.group_tools {
            steps(&mut pieces, turn, open, show.detail);
        } else {
            each_step(&mut pieces, turn, open, show.detail);
        }
        if turn.state == TurnState::Running && !open.live.is_empty() {
            pieces.push(Piece::Live { turn: index });
        }
        if matches!(turn.state, TurnState::Stopped | TurnState::Interrupted | TurnState::Failed { .. }) {
            pieces.push(Piece::Ended { turn: index });
        }
        let has_card = card == Some(index);
        if !turn.state.is_open() && (!turn.report.is_empty() || (!turn.changed.is_empty() && !has_card)) {
            let settled = turn.report.iter().filter(|item| item.settled).count();
            pieces.push(Piece::Report { turn: index, settled, items: turn.report.len() });
        }
        if has_card {
            pieces.push(Piece::Changes { turn: index });
        }
    }
    for delivery in deliveries.into_iter().rev() {
        delivered(&mut pieces, delivery, around);
    }
    pieces
}

/// The last finished turn that changed files, if it has a checkpoint. The older ones keep a line in their report.
pub fn changes_turn(open: &OpenThread) -> Option<u32> {
    let mut ended = open.turns.iter().rev().filter(|(_, turn)| turn.origin.calls_claude() && !turn.state.is_open());
    ended.find(|(_, turn)| !turn.changed.is_empty()).filter(|(_, turn)| turn.checkpoint.is_some()).map(|(at, _)| *at)
}

fn delivered(pieces: &mut Vec<Piece>, delivery: &Delivery, around: &Around) {
    let done = delivery.steps.iter().filter(|step| step.state == DeliveryState::Done).count();
    pieces.push(Piece::Delivery { id: delivery.id.clone(), done });
    let opened = around.opened.get(&delivery.id).into_iter().flatten();
    pieces.extend(opened.map(|pull| Piece::Checks { pull: pull.clone() }));
}

/// The steps of the main conversation. Those of a subagent show in its own view.
fn steps(pieces: &mut Vec<Piece>, turn: &Turn, open: &OpenThread, detail: Detail) {
    let running = turn.state == TurnState::Running;
    let steps: Vec<&Step> = open.steps_of(&turn.id).filter(|step| step.parent().is_none()).collect();
    let is_text = |step: &&&Step| matches!(step.body, StepBody::Say { .. } | StepBody::Raw { .. });
    // In the normal mode, all that comes before the last action folds in one line with it.
    let answer = match detail {
        Detail::Normal => steps.len() - steps.iter().rev().take_while(is_text).count(),
        Detail::Detailed | Detail::Full => 0,
    };
    let mut work = None;
    let close = |work: &mut Option<(u32, u32)>, pieces: &mut Vec<Piece>, running: bool| {
        if let Some((from, until)) = work.take() {
            pieces.push(Piece::Work { turn: turn.index, from, until, running });
        }
    };
    for (position, step) in steps.iter().enumerate() {
        let at = (turn.index, step.index);
        let folded = position < answer;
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
                close(&mut work, pieces, false);
                pieces.push(Piece::Tool { turn: at.0, step: at.1 });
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
    close(&mut work, pieces, at_work);
    let shows_work = matches!(pieces.last(), Some(Piece::Work { running: true, .. }));
    if at_work && !shows_work {
        let next = steps.last().map_or(0, |step| step.index + 1);
        pieces.push(Piece::Work { turn: turn.index, from: next, until: next, running: true });
    }
}

/// Each text and each tool on its own line, in the order of the turn.
fn each_step(pieces: &mut Vec<Piece>, turn: &Turn, open: &OpenThread, detail: Detail) {
    let main = open.steps_of(&turn.id).filter(|step| step.parent().is_none());
    let last = lines(pieces, turn.index, main, detail);
    if turn.state == TurnState::Running && open.live.is_empty() {
        working(pieces, turn.index, last);
    }
}

/// The conversation of one subagent: its task, its steps from all the turns, then what it gives back.
pub fn agent(open: &OpenThread, call: &str, detail: Detail) -> Vec<Piece> {
    let found = open.turns.values().find_map(|turn| {
        let head = open.steps_of(&turn.id).find(|step| matches!(&step.body, StepBody::Tool(tool) if tool.call == call));
        head.map(|head| (turn.index, head))
    });
    let Some((turn, head)) = found else { return Vec::new() };
    let running = matches!(&head.body, StepBody::Tool(tool) if tool.state == ToolState::Running);
    let mut pieces = vec![Piece::AgentHead { turn, step: head.index }];
    let mut last = None;
    for turn in open.turns.values() {
        let steps = open.steps_of(&turn.id).filter(|step| step.parent() == Some(call));
        if let Some(found) = lines(&mut pieces, turn.index, steps, detail) {
            last = Some((turn.index, found));
        }
    }
    match last {
        Some((at, last)) if running => working(&mut pieces, at, Some(last)),
        None if running => working(&mut pieces, turn, Some((head.index + 1, false))),
        _ => {}
    }
    pieces.push(Piece::AgentEnd { turn, step: head.index, done: !running });
    pieces
}

/// One piece for each step. Gives the index after the last step, and whether its tool still runs.
fn lines<'a>(
    pieces: &mut Vec<Piece>,
    turn: u32,
    steps: impl Iterator<Item = &'a Step>,
    detail: Detail,
) -> Option<(u32, bool)> {
    let mut last = None;
    for step in steps {
        let tool_runs = matches!(&step.body, StepBody::Tool(tool) if tool.state == ToolState::Running);
        last = Some((step.index + 1, tool_runs));
        pieces.push(match &step.body {
            StepBody::Say { .. } => Piece::Say { turn, step: step.index },
            StepBody::Raw { .. } => Piece::Raw { turn, step: step.index },
            StepBody::Think { .. } if detail == Detail::Full => Piece::Think { turn, step: step.index },
            StepBody::Think { .. } => continue,
            StepBody::Tool(tool) if tool.name == PLAN_DONE => Piece::Plan { turn, step: step.index, state: tool.state },
            StepBody::Tool(tool) if is_point(tool) => Piece::Point { turn, step: step.index },
            StepBody::Tool(_) => Piece::Tool { turn, step: step.index },
        });
    }
    last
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
    use protocol::fixtures::{page, thread, turn};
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

    fn opened(state: TurnState, steps: Vec<StepBody>, call: &str) -> Vec<Piece> {
        let thread = thread("a");
        let turn = Turn { state, ..turn("t", &thread, 0) };
        let mut page = page(thread.clone());
        page.steps = steps.into_iter().enumerate().map(|(index, body)| step(&turn, index as u32, body)).collect();
        page.turns = vec![turn];
        let mut replica = Replica::default();
        replica.load_thread(page);
        agent(&replica.open[&thread.id], call, Detail::Normal)
    }

    fn pieces(state: TurnState, steps: Vec<StepBody>, detail: Detail) -> Vec<Piece> {
        shown(state, steps, Show { detail, group_tools: true })
    }

    fn shown(state: TurnState, steps: Vec<StepBody>, show: Show) -> Vec<Piece> {
        let thread = thread("a");
        let turn = Turn { state, ..turn("t", &thread, 0) };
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
    fn the_detailed_mode_shows_each_text() {
        let pieces = pieces(TurnState::Done, turn_of_work(), Detail::Detailed);
        assert_eq!(pieces.iter().filter(|p| matches!(p, Piece::Say { .. })).count(), 3);
        assert_eq!(pieces.iter().filter(|p| matches!(p, Piece::Work { .. })).count(), 2);
    }

    #[test]
    fn without_groups_each_text_and_each_tool_has_its_line() {
        let mut steps = turn_of_work();
        steps.insert(1, StepBody::Think { text: "Where?".into(), parent: None });
        let show = Show { detail: Detail::Normal, group_tools: false };
        let one = |step| Piece::Say { turn: 0, step };
        let tool = |step| Piece::Tool { turn: 0, step };
        assert_eq!(
            shown(TurnState::Done, steps.clone(), show),
            [Piece::You { turn: 0, queued: false }, one(0), tool(2), one(3), tool(4), one(5)]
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
        let show = Show { detail: Detail::Normal, group_tools: false };
        assert_eq!(
            shown(TurnState::Done, with_an_agent(false), show),
            [Piece::You { turn: 0, queued: false }, Piece::Say { turn: 0, step: 0 }, Piece::Tool { turn: 0, step: 1 }]
        );
    }

    #[test]
    fn a_subagent_keeps_its_line_when_the_tools_fold() {
        let mut steps = vec![tool(ToolVerb::Read, "a.rs")];
        steps.extend(with_an_agent(false));
        steps.push(say("Done."));
        assert_eq!(
            pieces(TurnState::Done, steps, Detail::Normal),
            [
                Piece::You { turn: 0, queued: false },
                Piece::Work { turn: 0, from: 0, until: 1, running: false },
                Piece::Tool { turn: 0, step: 2 },
                Piece::Say { turn: 0, step: 6 },
            ]
        );
    }

    #[test]
    fn a_subagent_shows_its_task_its_steps_and_what_it_gives_back() {
        assert_eq!(
            opened(TurnState::Done, with_an_agent(false), "c1"),
            [
                Piece::AgentHead { turn: 0, step: 1 },
                Piece::Say { turn: 0, step: 2 },
                Piece::Tool { turn: 0, step: 3 },
                Piece::Say { turn: 0, step: 4 },
                Piece::AgentEnd { turn: 0, step: 1, done: true },
            ]
        );
    }

    #[test]
    fn a_running_subagent_ends_with_the_working_line() {
        let pieces = opened(TurnState::Running, with_an_agent(true), "c1");
        assert_eq!(pieces[pieces.len() - 2], Piece::Work { turn: 0, from: 5, until: 5, running: true });
        assert_eq!(pieces.last(), Some(&Piece::AgentEnd { turn: 0, step: 1, done: false }));
        let started = opened(TurnState::Running, with_an_agent(true)[..2].to_vec(), "c1");
        assert_eq!(started[1], Piece::Work { turn: 0, from: 2, until: 2, running: true });
    }

    #[test]
    fn an_unknown_subagent_shows_nothing() {
        assert!(opened(TurnState::Done, with_an_agent(false), "c9").is_empty());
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
    fn the_last_turn_that_changed_files_has_the_card_and_a_taken_block_shows_only_there() {
        let thread = thread("a");
        let stat = FileStat { repo: "repo".into(), path: "a.rs".into(), added: 3, removed: 1 };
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
        assert_eq!(changes_turn(open), Some(1));
        assert_eq!(
            build(&thread, open, Show { detail: Detail::Normal, group_tools: true }, &Around::default()),
            [
                Piece::You { turn: 0, queued: false },
                Piece::Report { turn: 0, settled: 0, items: 0 },
                Piece::You { turn: 1, queued: false },
                Piece::Changes { turn: 1 },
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
