//! Who works: the leader of each conversation where Claude works, and the subagents that it started.

use super::Place;
use crate::{client::Ask as _, crew, team::Agent, words};
use protocol::{
    Command, Face, LEAD, Member, Profile, Thread, ThreadId, ThreadKind, ThreadStatus, Timestamp, WorkspaceId,
    replica::{OpenThread, Replica, ThreadGroup},
};
use ui::{AgentState, prelude::*};

/// The subagents that ended and that a conversation still shows.
const ENDED: usize = 8;

/// One agent: the leader of a conversation, or the subagent that this call started.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Who {
    pub thread: ThreadId,
    pub call: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Now {
    Works,
    /// It waits for the user.
    Asks,
    Still,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub who: Who,
    pub profile: Profile,
    /// Agents of one conversation with the same profile have a number.
    pub name: String,
    pub line: String,
    pub now: Now,
    pub ended: Option<Timestamp>,
    /// Such as Explore, for an agent of Claude Code, which has no profile.
    pub kind: Option<String>,
}

impl Row {
    pub fn face(&self) -> AgentFace {
        crew::face(&self.profile).awake(self.now != Now::Still)
    }

    /// The page of the profile exists. An agent of Claude Code has none.
    pub fn is_known(&self) -> bool {
        !self.profile.id.is_empty()
    }
}

/// The agents of one conversation, the leader first.
pub struct Room {
    pub thread: ThreadId,
    pub place: Place,
    pub lead: Row,
    pub helpers: Vec<Row>,
}

impl Now {
    /// What a whole conversation does, from its agents. A question for the user comes first.
    pub fn of(room: &Room) -> Self {
        let has = |now: Now| room.rows().any(|row| row.now == now);
        [Now::Asks, Now::Works].into_iter().find(|now| has(*now)).unwrap_or(Now::Still)
    }
}

/// Claude works in the thread, or something that it started does.
pub fn is_at_work(thread: &Thread) -> bool {
    matches!(thread.status, ThreadStatus::Working | ThreadStatus::Waiting) || thread.launched > 0
}

/// The threads whose agents the page shows: the ones at work, then the others of today, the last one first.
pub fn threads_of(workspace: &WorkspaceId, cx: &App) -> Vec<ThreadId> {
    /// The other threads of today that the page reads, to find the agents that ended.
    const TODAY: usize = 8;
    let (replica, now, zone) = (cx.replica(), cx.now(), cx.zone());
    let mut here: Vec<&Thread> =
        replica.threads.values().filter(|thread| &thread.workspace == workspace && !thread.archived).collect();
    here.sort_by_key(|thread| std::cmp::Reverse(thread.updated_at));
    let (at_work, others): (Vec<_>, Vec<_>) = here.into_iter().partition(|thread| is_at_work(thread));
    let today = others.into_iter().filter(|thread| words::same_day(now, thread.updated_at, zone)).take(TODAY);
    at_work.into_iter().chain(today).map(|thread| thread.id.clone()).collect()
}

impl Room {
    /// With the subagents of its last turn and of today.
    pub fn of(thread: &Thread, cx: &App) -> Self {
        let near = |open: &OpenThread| near(&crate::team::of(open), open, thread, cx);
        Self::with(thread, cx.replica().open.get(&thread.id).map(near).unwrap_or_default(), cx)
    }

    /// With all its subagents, the oldest first.
    pub fn whole(thread: &Thread, cx: &App) -> Self {
        let all = |open: &OpenThread| rows(crate::team::of(open).iter(), thread, cx);
        Self::with(thread, cx.replica().open.get(&thread.id).map(all).unwrap_or_default(), cx)
    }

    fn with(thread: &Thread, helpers: Vec<Row>, cx: &App) -> Self {
        Self { thread: thread.id.clone(), place: Place::of(thread, cx), lead: lead(thread, &helpers, cx), helpers }
    }

    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        std::iter::once(&self.lead).chain(&self.helpers)
    }
}

fn near(team: &[Agent], open: &OpenThread, thread: &Thread, cx: &App) -> Vec<Row> {
    let (now, zone) = (cx.now(), cx.zone());
    let last = open.last_turn().map(|turn| turn.index);
    let is_near = |agent: &Agent| {
        agent.state() == AgentState::Working
            || Some(agent.last_turn()) == last
            || agent.ended_at().is_some_and(|at| words::same_day(now, at, zone))
    };
    let near: Vec<&Agent> = team.iter().filter(|agent| is_near(agent)).collect();
    let ended = near.iter().filter(|agent| agent.state() != AgentState::Working).count();
    let mut hidden = ended.saturating_sub(ENDED);
    let shown = near.into_iter().filter(|agent| {
        let hides = hidden > 0 && agent.state() != AgentState::Working;
        hidden -= usize::from(hides);
        !hides
    });
    rows(shown, thread, cx)
}

fn rows<'a>(agents: impl Iterator<Item = &'a Agent<'a>>, thread: &Thread, cx: &App) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for agent in agents {
        let same =
            rows.iter().filter(|row| row.is_known() && Some(&row.profile) == profile_of(agent, thread, cx).as_ref());
        let number = same.count() + 1;
        rows.push(row(agent, number, thread, cx));
    }
    rows
}

/// The name of a member, as the list of the agents gives it.
pub fn name_in(member: &Member, open: &OpenThread, thread: &Thread, cx: &App) -> String {
    let team = crate::team::of(open);
    let is_it = |row: &Row| matches!(member, Member::Agent(call) if row.who.call.as_ref() == Some(call));
    let known = rows(team.iter(), thread, cx).into_iter().find(is_it);
    known.map_or_else(|| crate::team::name_of(member, &team), |row| row.name)
}

pub fn row(agent: &Agent, number: usize, thread: &Thread, cx: &App) -> Row {
    let known = profile_of(agent, thread, cx);
    let name = match &known {
        Some(profile) if number > 1 => format!("{} {number}", profile.name),
        Some(profile) => profile.name.clone(),
        None => agent.name(),
    };
    let working = agent.state() == AgentState::Working;
    let kind = agent.kind().filter(|_| known.is_none()).map(str::to_string);
    Row {
        who: Who { thread: thread.id.clone(), call: Some(agent.call().into()) },
        profile: known.unwrap_or_else(|| Profile { face: face_of(agent.kind()), ..Profile::default() }),
        name,
        line: match agent.state() {
            AgentState::Stopped => "Stopped".into(),
            AgentState::Working if agent.asks > 0 => "Waits for your answer".into(),
            _ => agent.headline(),
        },
        now: match (working, agent.asks) {
            (false, _) => Now::Still,
            (true, 0) => Now::Works,
            (true, _) => Now::Asks,
        },
        ended: agent.ended_at(),
        kind,
    }
}

/// Claude names an agent by its profile. A step that changes the model of its profile adds its own key.
fn profile_of(agent: &Agent, thread: &Thread, cx: &App) -> Option<Profile> {
    let (replica, kind) = (cx.replica(), agent.kind()?);
    let crew = &replica.settings.crew;
    let of_step = || {
        let mut steps = replica.work_of(&thread.id)?.steps.iter();
        steps.find_map(|step| {
            let doer = crew.doer(&step.model, &thread.workspace);
            (kind.strip_suffix(&step.key)?.strip_suffix('-')? == doer.id).then_some(doer)
        })
    };
    crew.profile(kind).or_else(of_step)
}

/// The agents that come with Claude Code look like the ones of the app that do the same work.
fn face_of(kind: Option<&str>) -> Face {
    match kind {
        Some("Explore") => Face::Reader,
        Some("Plan") => Face::Planner,
        _ => Face::Box,
    }
}

fn lead(thread: &Thread, helpers: &[Row], cx: &App) -> Row {
    let replica = cx.replica();
    let work = replica.work_of(&thread.id);
    let working = helpers.iter().filter(|row| row.now != Now::Still).count();
    let is_own = replica.next_decision(&thread.id).is_some() || thread.asks.is_empty();
    let asks = is_own && replica.group_of(thread) == ThreadGroup::Yours;
    let paused = work.is_some_and(|work| work.paused && !work.is_done());
    let line = match &thread.kind {
        _ if asks => "Waits for you".into(),
        _ if thread.goes_on().is_some() => crate::limits::back(thread, cx).unwrap_or_default(),
        _ if !is_at_work(thread) && paused => "Paused".into(),
        _ if !is_at_work(thread) => "Finished".into(),
        _ if paused => "Pauses after this step".into(),
        _ if working > 0 => format!("Leads {}", words::count(working, "agent")),
        ThreadKind::Review { pull } => match replica.pulls.get(pull) {
            Some(pull) => format!("Reads PR #{}", pull.number),
            None => "Reads a PR".into(),
        },
        _ if thread.status != ThreadStatus::Working => {
            format!("Waits for {}", words::launched(0, thread.launched as usize))
        }
        _ => words::sentence(&words::doing(&thread.activity)),
    };
    let profile = crew::profile(LEAD, cx);
    Row {
        who: Who { thread: thread.id.clone(), call: None },
        name: profile.name.clone(),
        profile,
        line,
        now: match (asks, is_at_work(thread)) {
            (true, _) => Now::Asks,
            (_, true) => Now::Works,
            _ => Now::Still,
        },
        ended: Some(thread.updated_at),
        kind: None,
    }
}

/// What the user can do on the work of an agent.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Pause(Command),
    Resume(Command),
    Stop(Command),
}

impl Act {
    /// The steps of a work pause. A conversation and a subagent only stop, because Claude Code cannot pause them.
    pub fn of(who: &Who, replica: &Replica) -> Option<Self> {
        let thread = replica.threads.get(&who.thread)?;
        if let Some(call) = &who.call {
            let open = replica.open.get(&who.thread)?;
            let team = crate::team::of(open);
            let agent = team.iter().find(|agent| agent.call() == call)?;
            let stops = agent.state() == AgentState::Working && agent.run().background;
            let stop = Command::StopAgents { thread: who.thread.clone(), agent: Some(call.clone()) };
            return stops.then_some(Self::Stop(stop));
        }
        if let Some(work) = replica.work_of(&thread.id).filter(|work| !work.is_done()) {
            let pause = Command::PauseWork { work: work.id.clone(), on: !work.paused };
            return Some(if work.paused { Self::Resume(pause) } else { Self::Pause(pause) });
        }
        let id = thread.id.clone();
        match thread.status {
            ThreadStatus::Working | ThreadStatus::Waiting => Some(Self::Stop(Command::Stop { thread: id })),
            // It starts again alone, so the user can only stop this wait.
            ThreadStatus::Failed { .. } if thread.goes_on().is_some() => Some(Self::Stop(Command::Stop { thread: id })),
            ThreadStatus::Interrupted { .. } | ThreadStatus::Failed { .. } => {
                Some(Self::Resume(Command::Resume { thread: id }))
            }
            ThreadStatus::Idle => None,
        }
    }
}
