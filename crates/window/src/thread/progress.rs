//! The plan that Claude follows during a turn. Its button is in the line under the message box, and the plan opens
//! above the message box.

use super::ThreadView;
use crate::client::Ask as _;
use protocol::{PlanItem, PlanState, TurnState};
use ui::prelude::*;

#[derive(Default)]
pub(super) struct Progress {
    items: Vec<PlanItem>,
    open: bool,
}

impl ThreadView {
    pub(super) fn follow(&mut self, items: Vec<PlanItem>) {
        self.progress.items = items;
    }

    /// The plan above the message box, when the user opens it.
    pub(super) fn plan_card(&self, cx: &App) -> Option<Div> {
        let progress = &self.progress;
        if !progress.open || progress.items.is_empty() || !self.is_running(cx) {
            return None;
        }
        let c = *cx.colors();
        let items = progress.items.iter().map(|item| (SharedString::from(item.now().to_string()), mark(item.state)));
        Some(div().card(cx).bg(c.pane).mb(px(8.)).px(px(12.)).py(px(6.)).child(PlanList::new("plan", items)))
    }

    /// How far the plan is, while a turn runs and the plan has steps to do: done and all.
    pub(super) fn plan_count(&self, cx: &App) -> Option<(usize, usize)> {
        let items = &self.progress.items;
        let done = items.iter().filter(|item| item.state == PlanState::Done).count();
        (self.is_running(cx) && done < items.len()).then_some((done, items.len()))
    }

    pub(super) fn plan_open(&self) -> bool {
        self.progress.open
    }

    pub(super) fn toggle_plan(&mut self, cx: &mut Context<Self>) {
        self.progress.open = !self.progress.open;
        cx.notify();
    }

    fn is_running(&self, cx: &App) -> bool {
        let open = cx.replica().open.get(&self.id);
        open.is_some_and(|open| open.turns.values().any(|turn| turn.state == TurnState::Running))
    }
}

pub(crate) fn mark(state: PlanState) -> PlanMark {
    match state {
        PlanState::Todo => PlanMark::Todo,
        PlanState::Doing => PlanMark::Doing,
        PlanState::Done => PlanMark::Done,
    }
}
