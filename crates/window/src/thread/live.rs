//! What Claude does now, between the thread and the message box, and the plan that it follows.

use super::{ThreadView, work};
use crate::{client::Ask as _, words};
use gpui_kit::Task;
use protocol::{PlanItem, PlanState, StepBody, ToolState, Turn, TurnState};
use std::time::Duration;
use ui::prelude::*;

/// The strip counts the seconds.
const TICK: Duration = Duration::from_secs(1);

/// What the strip keeps between two frames.
#[derive(Default)]
pub(super) struct Live {
    pub plan: Vec<PlanItem>,
    pub plan_open: bool,
    tick: Option<Task<()>>,
}

impl ThreadView {
    /// Reads the plan again and counts the seconds while a turn runs.
    pub(super) fn follow(&mut self, plan: Vec<PlanItem>, running: bool, cx: &mut Context<Self>) {
        self.live_strip.plan = plan;
        if !running {
            self.live_strip.tick = None;
        } else if self.live_strip.tick.is_none() {
            self.live_strip.tick = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    /// The plan above the strip, when the user opens it.
    pub(super) fn plan_card(&self, cx: &App) -> Option<Div> {
        let live = &self.live_strip;
        if !live.plan_open || live.plan.is_empty() || self.running(cx).is_none() {
            return None;
        }
        let c = *cx.colors();
        let items = live.plan.iter().map(|item| (SharedString::from(item.text.clone()), mark(item.state)));
        Some(div().card(cx).bg(c.pane).mb(px(8.)).px(px(12.)).py(px(6.)).child(PlanList::new("plan", items)))
    }

    pub(super) fn strip(&self, cx: &mut Context<Self>) -> Option<LiveStrip> {
        let turn = self.running(cx)?;
        let now = cx.now();
        let open = cx.replica().open.get(&self.id)?;
        let step = open.steps_of(&turn.id).filter_map(|step| match &step.body {
            StepBody::Tool(tool) if tool.state == ToolState::Running && tool.parent.is_none() => Some((step, tool)),
            _ => None,
        });
        let strip = match step.last() {
            Some((step, tool)) => LiveStrip::new("live", work::verb(tool))
                .target(tool.target.clone())
                .since(words::elapsed(words::between(step.at, now))),
            None => {
                let doing = self.thread(cx).map(|thread| words::doing(&thread.activity)).unwrap_or_default();
                LiveStrip::new("live", capital(&doing))
            }
        };
        let strip = strip.turn(words::elapsed(words::between(turn.started_at, now)));
        let plan = &self.live_strip.plan;
        if plan.is_empty() || plan.iter().all(|item| item.state == PlanState::Done) {
            return Some(strip);
        }
        let done = plan.iter().filter(|item| item.state == PlanState::Done).count();
        let open = self.live_strip.plan_open;
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.live_strip.plan_open = !this.live_strip.plan_open;
            cx.notify();
        });
        let tip = format!("{} le plan, {done} étapes faites sur {}", if open { "Replier" } else { "Voir" }, plan.len());
        let button = Button::new("plan-toggle", format!("{done} / {}", plan.len()))
            .small()
            .quiet()
            .before(Icon::Goal)
            .selected(open)
            .tip(tip)
            .on_click(toggle);
        Some(strip.end(button))
    }

    fn running<'a>(&self, cx: &'a App) -> Option<&'a Turn> {
        cx.replica().open.get(&self.id)?.turns.values().rev().find(|turn| turn.state == TurnState::Running)
    }
}

fn mark(state: PlanState) -> PlanMark {
    match state {
        PlanState::Todo => PlanMark::Todo,
        PlanState::Doing => PlanMark::Doing,
        PlanState::Done => PlanMark::Done,
    }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}
