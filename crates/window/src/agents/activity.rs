//! What each agent did in the last hours, minute by minute, with the lines between Claude and the agents that it
//! started.

use super::{
    AgentsPage, Place, Row, Shown, Tab, Who,
    room::{self, Now, Room},
};
use crate::{client::Ask as _, go, words};
use protocol::{Deed, Hours, Minute, ThreadId, Timestamp, ToolVerb, gist};
use std::{cmp::Reverse, collections::HashMap, rc::Rc, time::Duration};
use ui::{
    pixel::{spot_of, word},
    prelude::*,
};

const MINUTE: i64 = 60_000;
/// The minutes that the lanes go back. A window shows the ones that fit.
const BACK: i64 = 8 * 60;
/// The minutes between two marks of the hours, and the ones that the word "Now" covers.
const MARK: i64 = 30;
const NOW: i64 = 10;
/// An agent at work tells something to Claude, then Claude answers it. Then the page is quiet.
const TELLS: Duration = Duration::from_millis(2_000);
const ANSWERS: Duration = Duration::from_millis(900);
const RESTS: Duration = Duration::from_millis(4_100);

struct Lane {
    row: Row,
    minutes: Rc<[Minute]>,
    bars: Rc<[ScoreBar]>,
}

impl Lane {
    /// The part of the names of its elements that no other lane has.
    fn id(&self) -> String {
        match &self.row.who.call {
            Some(call) => format!("agent-{call}"),
            None => format!("lead-{}", self.row.who.thread),
        }
    }

    fn at(&self, minute: i64) -> Option<&Minute> {
        self.minutes.iter().find(|own| own.at == minute)
    }
}

/// The agents of one conversation. Claude is the first one.
struct Group {
    thread: ThreadId,
    place: Place,
    works: bool,
    lanes: Vec<Lane>,
    faces: Rc<[SharedString]>,
    passes: Rc<[ScorePass]>,
}

#[derive(Default)]
pub(super) struct Activity {
    groups: Vec<Group>,
    /// What each thread did. A thread that changes leaves it, and the page reads this one again.
    hours: HashMap<ThreadId, Hours>,
    /// The minute at the right of the lanes.
    now: i64,
    /// The minute that the user looks at, and its agent.
    look: Option<(Who, i64)>,
    scroll: ScrollHandle,
    clock: Option<Task<()>>,
    talk: Option<Task<()>>,
}

impl Activity {
    pub fn forget(&mut self, thread: Option<&ThreadId>) {
        match thread {
            Some(thread) => drop(self.hours.remove(thread)),
            None => self.hours.clear(),
        }
    }

    pub fn rest(&mut self) {
        *self = Self::default();
    }

    pub fn place(&self) -> Bounds<Pixels> {
        self.scroll.bounds()
    }

    fn lanes(&self) -> impl Iterator<Item = &Lane> {
        self.groups.iter().flat_map(|group| &group.lanes)
    }

    /// Scrolls to the lane that the user looks at.
    fn reveal(&self) {
        let Some((who, _)) = &self.look else { return };
        for (part, group) in self.groups.iter().enumerate() {
            if let Some(lane) = group.lanes.iter().position(|lane| lane.row.who == *who) {
                score_reveal(&self.scroll, part, group.lanes.len(), lane);
            }
        }
    }
}

/// The step that says the most about a minute, such as "14:02  Ran npm test, 3 steps".
fn said(minute: &Minute, at: String) -> String {
    let what = match &minute.tool {
        None => "Thought".to_string(),
        Some((verb, target)) => {
            let target = words::first_line(if *verb == ToolVerb::Run { gist(target) } else { target });
            let done = match verb {
                _ if minute.deed == Deed::Fails => "Failed:",
                ToolVerb::Read => "Read",
                ToolVerb::Edit => "Edited",
                ToolVerb::Write => "Wrote",
                ToolVerb::Run => "Ran",
                ToolVerb::Search => "Searched",
                ToolVerb::Fetch => "Fetched",
                ToolVerb::Skill => "Loaded skill",
                ToolVerb::Agent => "Gave a task:",
                ToolVerb::Plan => "Planned",
                ToolVerb::Server => "Called",
                ToolVerb::App | ToolVerb::Other => "Used",
            };
            match target.is_empty() {
                true if minute.deed == Deed::Fails => "Failed".into(),
                true if matches!(verb, ToolVerb::App | ToolVerb::Other) => "Used a tool".into(),
                true => done.trim_end_matches(':').into(),
                false => format!("{done} {target}"),
            }
        }
    };
    match minute.steps {
        0 | 1 => format!("{at}  {what}"),
        steps => format!("{at}  {what}, {steps} steps"),
    }
}

fn ink(deed: Deed) -> ScoreInk {
    match deed {
        Deed::Thinks => ScoreInk::Thinks,
        Deed::Reads => ScoreInk::Reads,
        Deed::Searches => ScoreInk::Searches,
        Deed::Runs => ScoreInk::Runs,
        Deed::Changes => ScoreInk::Changes,
        Deed::Fails => ScoreInk::Fails,
    }
}

impl AgentsPage {
    /// Reads the lanes again. The lanes move at each minute, so a clock asks for the next one.
    pub(super) fn find_activity(&mut self, window: &Window, cx: &mut Context<Self>) {
        let _span = tracing::debug_span!("agents.activity").entered();
        let now = cx.now();
        let minute = now.0.div_euclid(MINUTE);
        if self.activity.now != minute {
            self.activity.hours.clear();
            self.activity.now = minute;
        }
        let threads = self.workspace.as_ref().map(|workspace| room::threads_of(workspace, cx)).unwrap_or_default();
        let mut groups: Vec<Group> = threads.iter().filter_map(|thread| self.group_of(thread, now, cx)).collect();
        groups.sort_by_key(|group| Reverse(group.works));
        self.activity.groups = groups;
        let is_here =
            |(who, at): &(Who, i64)| self.activity.lanes().any(|lane| lane.row.who == *who && lane.at(*at).is_some());
        if !self.activity.look.as_ref().is_some_and(is_here) {
            self.activity.look = None;
        }
        if self.activity.talk.is_none() {
            self.activity.talk = Some(Self::talks(window, cx));
        }
        if self.activity.clock.is_none() {
            self.activity.clock = Some(cx.spawn(async move |this, cx| {
                loop {
                    let Ok(now) = this.update(cx, |_, cx| cx.now()) else { return };
                    let rest = Duration::from_millis((MINUTE - now.0.rem_euclid(MINUTE)) as u64);
                    cx.background_executor().timer(rest).await;
                    this.update(cx, |this, cx| {
                        this.stale = true;
                        cx.notify();
                    })
                    .ok();
                }
            }));
        }
    }

    /// One agent after the other.
    fn talks(window: &Window, cx: &Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            for turn in 0.. {
                for (after, tells) in [(TELLS, true), (ANSWERS, false)] {
                    cx.background_executor().timer(after).await;
                    if this.update_in(cx, |this, window, cx| this.tell(turn, tells, window, cx)).is_err() {
                        return;
                    }
                }
                cx.background_executor().timer(RESTS).await;
            }
        })
    }

    fn tell(&self, turn: usize, tells: bool, window: &mut Window, cx: &mut App) {
        if self.tab != Tab::Activity || motion::is_still(cx) {
            return;
        }
        let pairs = self.activity.groups.iter().flat_map(|group| {
            let (lead, helpers) = group.lanes.split_first().unzip();
            let works = helpers.into_iter().flatten().filter(|lane| lane.row.now == Now::Works);
            works.filter_map(move |lane| Some((lead?.id(), lane.id())))
        });
        let pairs: Vec<(String, String)> = pairs.collect();
        let Some((lead, agent)) = turn.checked_rem(pairs.len()).and_then(|at| pairs.get(at)) else { return };
        let place = self.activity.place();
        let face = |id: &str| spot_of(face_of(id), window, cx).filter(|face| place.contains(&face.center()));
        let (Some(lead), Some(agent)) = (face(lead), face(agent)) else { return };
        let c = *cx.colors();
        let (from, to, color) = if tells { (agent, lead, c.claude) } else { (lead, agent, c.text_soft) };
        word(from, to, color, window, cx);
    }

    fn group_of(&mut self, id: &ThreadId, now: Timestamp, cx: &App) -> Option<Group> {
        let replica = cx.replica();
        let (thread, open) = (replica.threads.get(id)?, replica.open.get(id)?);
        let since = Timestamp(now.0 - BACK * MINUTE);
        let hours = self.activity.hours.entry(id.clone()).or_insert_with(|| Hours::of(open, since, now));
        let minute = self.activity.now;
        let ago = |at: i64| (minute - at).max(0) as u32;
        let Room { place, lead, helpers, .. } = Room::of(thread, cx);
        let works = room::is_at_work(thread);
        let lane = |row: Row| {
            let minutes: Rc<[Minute]> = hours.lane(row.who.call.as_deref()).into();
            let bar = |own: &Minute| ScoreBar { ago: ago(own.at), steps: own.steps, ink: ink(own.deed) };
            let bars = minutes.iter().map(bar).collect();
            Lane { row, minutes, bars }
        };
        let helpers = helpers.into_iter().map(lane).filter(|lane| !lane.bars.is_empty() || lane.row.now != Now::Still);
        let lanes: Vec<Lane> = std::iter::once(lane(lead)).chain(helpers).collect();
        if !works && lanes.iter().all(|lane| lane.bars.is_empty()) {
            return None;
        }
        let passes = hours.passes.iter().filter_map(|pass| {
            let lane = lanes.iter().position(|lane| lane.row.who.call.as_ref() == Some(&pass.agent))?;
            Some(ScorePass { ago: ago(pass.at), lane, is_result: pass.is_result })
        });
        let passes = passes.collect();
        let faces = lanes.iter().map(|lane| face_of(&lane.id())).collect();
        Some(Group { thread: id.clone(), place, works, lanes, faces, passes })
    }

    /// The pointer is over this minute. The bar beside it counts too, because a bar is narrow.
    fn look_at(&mut self, who: &Who, ago: Option<u32>, cx: &mut Context<Self>) {
        let is_mine = self.activity.look.as_ref().is_some_and(|(own, _)| own == who);
        let found = ago.and_then(|ago| {
            let lane = self.activity.lanes().find(|lane| lane.row.who == *who)?;
            let at = self.activity.now - i64::from(ago);
            [at, at - 1, at + 1].into_iter().find(|at| lane.at(*at).is_some())
        });
        let look = found.map(|at| (who.clone(), at));
        if look != self.activity.look && (look.is_some() || is_mine) {
            self.activity.look = look;
            cx.notify();
        }
    }

    /// The arrows go from a minute to another one. Without a minute, left and right change the tab.
    pub(super) fn activity_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let lanes: Vec<&Lane> = self.activity.lanes().filter(|lane| !lane.minutes.is_empty()).collect();
        let look = self.activity.look.clone();
        let here = look.as_ref().and_then(|(who, _)| lanes.iter().position(|lane| lane.row.who == *who));
        let last = |lane: &&Lane| lane.minutes.last().map(|minute| (lane.row.who.clone(), minute.at));
        let next = match (key, look, here) {
            ("down", None, _) => lanes.first().and_then(last),
            ("up", None, _) => lanes.last().and_then(last),
            ("down" | "up", Some((_, at)), Some(here)) => {
                let to = if key == "down" { (here + 1).min(lanes.len() - 1) } else { here.saturating_sub(1) };
                lanes.get(to).and_then(|lane| {
                    let near = lane.minutes.iter().min_by_key(|minute| (minute.at - at).abs())?;
                    Some((lane.row.who.clone(), near.at))
                })
            }
            ("left" | "right", Some((who, at)), Some(here)) => {
                let minutes = lanes.get(here).into_iter().flat_map(|lane| lane.minutes.iter()).map(|minute| minute.at);
                let to = match key {
                    "left" => minutes.rev().find(|own| *own < at),
                    _ => minutes.into_iter().find(|own| *own > at),
                };
                Some((who, to.unwrap_or(at)))
            }
            ("enter", Some((who, _)), _) => {
                self.show(Shown::Agent(who), window, cx);
                return true;
            }
            ("escape", Some(_), _) => None,
            _ => return false,
        };
        self.activity.look = next;
        self.activity.reveal();
        cx.notify();
        true
    }

    pub(super) fn activity_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rise = score_rise(window, cx);
        let activity = &self.activity;
        if activity.groups.is_empty() {
            return Empty::calm("No agent worked today", "Each minute of work shows here.").into_any_element();
        }
        let zone = cx.zone().clone();
        let time = |minute: i64| words::time(Timestamp(minute * MINUTE), &zone);
        let marks: Vec<i64> = (0..=BACK / MARK)
            .map(|index| (activity.now.div_euclid(MARK) - index) * MARK)
            .filter(|at| activity.now - at >= NOW)
            .collect();
        let hours = marks.iter().map(|at| ((activity.now - at) as u32, time(*at).into())).collect();
        let marks: Rc<[u32]> = marks.iter().map(|at| (activity.now - at) as u32).collect();
        let mut parts = Vec::new();
        let mut last = None;
        for (part, group) in activity.groups.iter().enumerate() {
            let split = (last != Some(group.works)).then(|| {
                let name = if group.works { "At work" } else { "Earlier today" };
                score_title(split_title(name, last.is_none(), cx))
            });
            let title = RoomTitle::new(group.thread.to_string(), group.place.mark.clone(), group.place.title.clone())
                .tight(last != Some(group.works))
                .on_click(go::go(group.place.target.clone()));
            last = Some(group.works);
            let seen = score_seen(&activity.scroll, part, group.lanes.len(), window);
            let first = seen.start;
            let lanes =
                group.lanes.iter().skip(first).take(seen.len()).map(|lane| self.lane(lane, &time, cx)).collect();
            let (faces, passes) = (group.faces.clone(), group.passes.clone());
            let lanes = ScoreGroup { lanes, first, faces, passes, hours: marks.clone(), rise };
            parts.push(score_part(split, score_title(title), score_group(lanes, window, cx)));
        }
        score_lanes("activity", &activity.scroll, score_hours(hours, cx), parts).into_any_element()
    }

    fn lane(&self, lane: &Lane, time: &impl Fn(i64) -> String, cx: &Context<Self>) -> ScoreLane {
        let who = lane.row.who.clone();
        let look = self.activity.look.as_ref().filter(|(own, _)| *own == who).and_then(|(_, at)| lane.at(*at));
        let look = look.map(|minute| ((self.activity.now - minute.at) as u32, said(minute, time(minute.at))));
        let (page, looked) = (cx.weak_entity(), who.clone());
        let open = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.show(Shown::Agent(who.clone()), window, cx);
        });
        ScoreLane::new(lane.id(), lane.row.name.clone(), lane.bars.clone())
            .line(lane.row.line.clone())
            .until(lane.minutes.last().map(|minute| format!("Until {}", time(minute.at))))
            .works(lane.row.now != Now::Still)
            .look(look)
            .on_look(move |ago, _, cx| {
                page.update(cx, |this, cx| this.look_at(&looked, ago, cx)).ok();
            })
            .on_click(open)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minute_says_its_strongest_step() {
        let minute = |deed, steps, tool: Option<(ToolVerb, &str)>| {
            let tool = tool.map(|(verb, target)| (verb, target.to_string()));
            said(&Minute { at: 0, deed, steps, tool }, "14:02".into())
        };
        let runs = Some((ToolVerb::Run, "cd /orbit && npm test\nnpm run lint"));
        assert_eq!(minute(Deed::Runs, 4, runs), "14:02  Ran npm test, 4 steps");
        assert_eq!(minute(Deed::Fails, 1, runs), "14:02  Failed: npm test");
        assert_eq!(minute(Deed::Thinks, 1, None), "14:02  Thought");
        assert_eq!(minute(Deed::Runs, 1, Some((ToolVerb::Other, ""))), "14:02  Used a tool");
    }
}
