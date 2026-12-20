//! The checks of a pull request that a delivery of the thread opened. The card stays while the pull request lives,
//! and its button asks Claude to correct the checks that failed.

use super::{Piece, ThreadView};
use crate::{client::Ask as _, panel::pull::info::check_mark, words};
use protocol::{
    replica::{OpenThread, Replica},
    *,
};
use std::collections::HashMap;
use ui::prelude::*;

/// The pull requests that the delivery opened and that the state knows, with the repository of each.
pub fn opened<'a>(delivery: &'a Delivery, replica: &'a Replica) -> impl Iterator<Item = (&'a RepoId, &'a Pull)> {
    let done = |step: &&DeliveryStep| step.kind == DeliveryKind::Pull && step.state == DeliveryState::Done;
    let pull = |step: &'a DeliveryStep| replica.pulls.values().find(|pull| pull.url == step.detail);
    delivery.steps.iter().filter(done).filter_map(move |step| Some((&step.repo, pull(step)?)))
}

pub fn opened_by(open: &OpenThread, replica: &Replica) -> HashMap<DeliveryId, Vec<PullId>> {
    let pulls = |delivery: &Delivery| opened(delivery, replica).map(|(_, pull)| pull.id.clone()).collect::<Vec<_>>();
    let all = open.deliveries.values().map(|delivery| (delivery.id.clone(), pulls(delivery)));
    all.filter(|(_, pulls)| !pulls.is_empty()).collect()
}

impl ThreadView {
    pub(super) fn checks_card(&self, pull: &PullId, cx: &mut Context<Self>) -> AnyElement {
        let Some(pull) = cx.replica().pulls.get(pull).cloned() else { return gpui_kit::Empty.into_any_element() };
        let number = pull.number as usize;
        let checks = pull.checks.as_ref();
        let all = checks.map(|checks| checks.all.as_slice()).unwrap_or_default();
        let tone = match checks.and_then(|checks| checks.state) {
            Some(CheckState::Failure) => Tone::Bad,
            Some(CheckState::Success) => Tone::Good,
            _ => Tone::Faint,
        };
        let url = pull.url.clone();
        let open = Button::new(("checks-open", number), "Ouvrir la PR")
            .small()
            .quiet()
            .after(Icon::External)
            .on_click(move |_, _, cx| cx.open_url(&url));
        let mut sorted: Vec<_> = all.iter().enumerate().collect();
        sorted.sort_by_key(|(_, check)| check.state);
        let rows: Vec<_> = sorted.into_iter().map(|(index, check)| check_line(index, check, cx)).collect();
        let note = match (all.is_empty(), checks.is_some()) {
            (false, _) => words::pull_life(&pull),
            (true, true) => format!("Rien ne tourne sur ce commit. {}", words::pull_life(&pull)),
            (true, false) => format!("Les checks ne sont pas encore lus. {}", words::pull_life(&pull)),
        };
        let card = StepCard::new(("pull-checks", number), Icon::Pull, tone, format!("PR #{}", pull.number))
            .detail(pull.title.clone())
            .end(open)
            .rows(rows)
            .note(note);
        let failed = all.iter().find(|check| check.state == CheckState::Failure);
        let Some(failed) = failed.filter(|_| pull.state == PullState::Open) else { return card.into_any_element() };
        let id = pull.id.clone();
        let fix = cx.listener(move |this, _: &ClickEvent, _, cx| this.fix_checks(id.clone(), cx));
        let fix = Button::new(("checks-fix", number), "Corriger avec Claude").small().primary().on_click(fix);
        let log = failed.url.clone();
        let log = Button::new(("checks-log", number), "Voir le log")
            .small()
            .after(Icon::External)
            .disabled(log.is_empty())
            .on_click(move |_, _, cx| cx.open_url(&log));
        card.actions([fix, log]).into_any_element()
    }

    /// The card of a pull request that a delivery of the thread opened takes its new height. A pull request that the
    /// state learns after its delivery brings its card.
    pub(super) fn pull_moved(&mut self, pull: &PullId, cx: &mut Context<Self>) {
        let shown = self
            .pieces
            .iter()
            .enumerate()
            .filter(|(_, piece)| matches!(piece, Piece::Checks { pull: id } if id == pull));
        let shown: Vec<usize> = shown.map(|(at, _)| at).collect();
        if shown.is_empty() {
            let replica = cx.replica();
            let url = replica.pulls.get(pull).map(|pull| pull.url.as_str());
            let deliveries = replica.open.get(&self.id).into_iter().flat_map(|open| open.deliveries.values());
            let mut steps = deliveries.flat_map(|delivery| &delivery.steps);
            if steps.any(|step| step.kind == DeliveryKind::Pull && Some(step.detail.as_str()) == url) {
                self.refresh(cx);
            }
            return;
        }
        for at in shown {
            self.list.remeasure_items(at..at + 1);
        }
        cx.notify();
    }

    fn fix_checks(&mut self, pull: PullId, cx: &mut Context<Self>) {
        cx.command(Command::FixChecks { thread: self.id.clone(), turn: TurnId::new(), pull });
        self.list.set_follow_mode(FollowMode::Tail);
        self.list.scroll_to_end();
    }
}

fn check_line(index: usize, check: &Check, cx: &App) -> StatusLine {
    let sign = match check.state {
        CheckState::Pending => Waves::new().into_any_element(),
        state => {
            let (mark, color) = check_mark(state, cx);
            icon(mark).text_color(color).into_any_element()
        }
    };
    let tone = match check.state {
        CheckState::Failure => Tone::Bad,
        CheckState::Success => Tone::Good,
        CheckState::Warning => Tone::Text,
        CheckState::Pending | CheckState::Skipped => Tone::Faint,
    };
    StatusLine::new(("check", index), sign, check.name.clone())
        .detail(check.detail.trim().to_string())
        .state(words::check_state(check.state), tone)
        .failed(check.state == CheckState::Failure)
}
