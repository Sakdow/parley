//! What the steps of a work did, one line for each event: what, then who and when.

use super::{ThreadView, pieces::Shows};
use crate::{
    client::Ask as _,
    crew,
    go::{self, Target},
    questions::say,
    reviews::act,
    words,
};
use protocol::{PullId, StepDid, Work, WorkEvent};
use std::{collections::BTreeSet, time::Duration};
use ui::prelude::*;

const YOU: &str = "You";
const CLAUDE: &str = "Claude";

/// How an event reads.
struct Told {
    glyph: Icon,
    hue: Option<Hsla>,
    text: String,
    who: String,
    quote: Option<String>,
    pull: Option<PullId>,
}

impl ThreadView {
    pub(super) fn did(&self, at: usize, accepted: bool, cx: &App) -> AnyElement {
        let known = self.own_work(cx).and_then(|work| Some((work, work.log.get(at)?)));
        let Some((work, event)) = known else { return gpui_kit::Empty.into_any_element() };
        let told = self.told(work, at, event, accepted, cx);
        let line = EventLine::new(("did", at), told.glyph, told.text)
            .hue(told.hue)
            .quote(told.quote)
            .who(Some(told.who))
            .at(Some(say::moment(event.at, cx)));
        let shows_all = self.part.as_ref().filter(|part| part.shows == Shows::All);
        match (told.pull, shows_all) {
            (Some(pull), _) => line.on_click(go::go(Target::Review(pull))).into_any_element(),
            (None, Some(part)) => {
                let (open, step) = (part.open.clone(), event.step.clone());
                line.on_click(move |_, window, cx| open(&step, window, cx)).into_any_element()
            }
            (None, None) => line.into_any_element(),
        }
    }

    /// The files that the turns of an event changed.
    fn files_of(&self, work: &Work, at: usize, cx: &App) -> BTreeSet<String> {
        let Some(open) = cx.replica().open.get(&self.id) else { return BTreeSet::new() };
        let turns = work.turns_of_event(at);
        let turns = open.turns.values().filter(|turn| turns.contains(&turn.id));
        turns.flat_map(|turn| turn.changed.iter().map(|file| file.path.clone())).collect()
    }

    fn told(&self, work: &Work, at: usize, event: &WorkEvent, accepted: bool, cx: &App) -> Told {
        let c = cx.colors();
        let step = work.step(&event.step);
        let agent = step.map_or_else(|| CLAUDE.into(), |step| crew::name_of(&step.model.profile, cx));
        let glyph = step.map_or(Icon::Plan, |step| crew::sign(step.model.sign));
        let told = |text: String| Told { glyph, hue: None, text, who: agent.clone(), quote: None, pull: None };
        let bad = |text: String| Told { glyph: Icon::Close, hue: Some(c.removed), ..told(text) };
        let number = |pull: &PullId| cx.replica().pulls.get(pull).map_or(0, |pull| pull.number);
        let count = |count: u32, name: &str| words::count(count as usize, name);
        match &event.did {
            StepDid::Planned { lines } => {
                let text = match lines {
                    0 => "Proposed a plan".to_string(),
                    lines => format!("Proposed a plan in {}", count(*lines, "step")),
                };
                Told { who: if accepted { "You accepted it".into() } else { agent.clone() }, ..told(text) }
            }
            StepDid::Changed { again } => {
                let files = self.files_of(work, at, cx);
                let verb = if *again { "Corrected" } else { "Changed" };
                let what = match files.first() {
                    None => "the code".to_string(),
                    Some(file) if files.len() == 1 => file.rsplit('/').next().unwrap_or(file).to_string(),
                    Some(_) => words::count(files.len(), "file"),
                };
                let is_long = !*again && event.secs >= 60;
                let time = is_long.then(|| words::brief(Duration::from_secs(event.secs.into())));
                let who = words::join([agent.clone()].into_iter().chain(time));
                Told { who, ..told(format!("{verb} {what}")) }
            }
            StepDid::Tested { passed, failed: 0, .. } => {
                told(format!("{} {}", count(*passed, "test"), if *passed == 1 { "passes" } else { "pass" }))
            }
            StepDid::Tested { failed, back, .. } => {
                let verb = if *failed == 1 { "fails" } else { "fail" };
                let end = if *back { ", back to the code" } else { "" };
                bad(format!("{} {verb}{end}", count(*failed, "test")))
            }
            StepDid::Found { open: 0, fixed: 0, .. } => told("Found nothing to correct".into()),
            StepDid::Found { open: 0, fixed, .. } => told(format!("Saw {} corrected", count(*fixed, "problem"))),
            StepDid::Found { open, first, back, .. } => {
                let text = format!("Found {}", count(*open, "problem"));
                let told = if *back { bad(format!("{text}, back to the code")) } else { told(text) };
                Told { quote: Some(first.clone()), ..told }
            }
            StepDid::Wrote => told("Wrote the page".into()),
            StepDid::Chose { steps } => told(format!("Chose {}", count(*steps, "step"))),
            StepDid::Opened { pull } => {
                Told { pull: Some(pull.clone()), ..told(format!("Opened PR #{}", number(pull))) }
            }
            StepDid::Asked { pull, login } => {
                let text = format!("Asked {} to read PR #{}", act::name(login), number(pull));
                Told { glyph: Icon::People, who: YOU.into(), pull: Some(pull.clone()), ..told(text) }
            }
            StepDid::Merged { pull } => {
                let known = cx.replica().pulls.get(pull);
                let base = known.map(|pull| pull.base.branch.clone()).unwrap_or_default();
                let by = known.and_then(|pull| pull.merged_by.clone()).filter(|by| !cx.replica().is_user(by));
                let text = if base.is_empty() { "Merged".to_string() } else { format!("Merged into {base}") };
                Told {
                    glyph: Icon::Merge,
                    hue: Some(c.hues.violet),
                    who: by.map_or_else(|| YOU.into(), |by| act::name(&by)),
                    pull: Some(pull.clone()),
                    ..told(text)
                }
            }
        }
    }

    pub(super) fn read_ticket(&self, asked: usize, cx: &App) -> AnyElement {
        let at = self.own_work(cx).map(|work| say::moment(work.started_at, cx));
        let text = format!("Read the ticket, asked {}", words::count(asked, "question"));
        EventLine::new("read-ticket", Icon::Ticket, text).who(Some(CLAUDE.into())).at(at).into_any_element()
    }
}
