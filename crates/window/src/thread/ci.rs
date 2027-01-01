//! What a delivery of the thread sent, one line for each step, and the checks of the pull requests that it opened. A
//! check that failed has a card, whose button asks Claude to correct it.

use super::{Piece, ThreadView};
use crate::{
    client::Ask as _,
    go::{self, Target},
    panel::pull::info::check_mark,
    questions::say,
    words,
};
use protocol::{
    replica::{OpenThread, Replica},
    *,
};
use std::collections::{BTreeSet, HashMap};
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

/// What happened to the pull requests of the deliveries, the last event first: what the colleagues said, then the merge.
pub fn happened(opened: &HashMap<DeliveryId, Vec<PullId>>, replica: &Replica) -> Vec<(Timestamp, Piece)> {
    let pulls: BTreeSet<&PullId> = opened.values().flatten().collect();
    let mut all = Vec::new();
    for pull in pulls.into_iter().filter_map(|pull| replica.pulls.get(pull)) {
        let said =
            pull.reviewers.iter().filter(|one| one.state != ReviewerState::Asked && !replica.is_user(&one.login));
        all.extend(said.filter_map(|one| {
            let (pull, by) = (pull.id.clone(), one.login.clone());
            Some((one.at?, Piece::Opinion { pull, by, state: one.state }))
        }));
        if let Some(at) = pull.closed_at.filter(|_| pull.state == PullState::Merged) {
            all.push((at, Piece::Merged { pull: pull.id.clone() }));
        }
    }
    all.sort_by_key(|(at, _)| *at);
    all.reverse();
    all
}

/// A check failed while the pull request is open, so the user can ask for a correction.
fn is_red(pull: &Pull) -> bool {
    let all = pull.checks.iter().flat_map(|checks| &checks.all);
    pull.state == PullState::Open && all.into_iter().any(|check| check.state == CheckState::Failure)
}

/// The checks of a pull request in one line, with the state that gives its icon.
fn checks_of(pull: &Pull) -> (CheckState, String) {
    let all = pull.checks.as_ref().map(|checks| checks.all.as_slice());
    let count = |state| all.unwrap_or_default().iter().filter(|check| check.state == state).count();
    let (passed, failed) = (count(CheckState::Success), count(CheckState::Failure));
    let checks = |count: usize| words::count(count, "check");
    let name = format!("PR #{}", pull.number);
    match all {
        None => (CheckState::Pending, format!("Checks of {name} not loaded yet")),
        Some([]) => (CheckState::Skipped, format!("No checks on {name}")),
        Some(_) if failed > 0 => (CheckState::Failure, format!("{} failed on {name}", checks(failed))),
        Some(all) if count(CheckState::Pending) > 0 => {
            (CheckState::Pending, format!("{passed} of {} passed on {name}", checks(all.len())))
        }
        Some(all) if passed == 0 => (CheckState::Skipped, format!("{} on {name}", checks(all.len()))),
        Some(_) => (CheckState::Success, format!("{} passed on {name}", checks(passed))),
    }
}

/// The steps of a delivery that have a line. The line of the pull request tells its checks, so the step that follows
/// them goes.
fn told<'a>(delivery: &'a Delivery, replica: &Replica) -> Vec<&'a DeliveryStep> {
    let known: Vec<&RepoId> = opened(delivery, replica).map(|(repo, _)| repo).collect();
    delivery.steps.iter().filter(|step| step.kind != DeliveryKind::Follow || !known.contains(&&step.repo)).collect()
}

impl ThreadView {
    /// The piece is one line, so it stays close to the lines around it.
    pub(super) fn is_line(&self, piece: &Piece, cx: &App) -> bool {
        match piece {
            Piece::Checks { pull } => cx.replica().pulls.get(pull).is_some_and(|pull| !is_red(pull)),
            piece => piece.is_line() || matches!(piece, Piece::Delivery { .. }),
        }
    }

    /// The lines of a delivery, down to the one that failed.
    pub(super) fn sent_lines(&self, id: &DeliveryId, cx: &App) -> usize {
        let replica = cx.replica();
        let delivery = replica.open.get(&self.id).and_then(|open| open.deliveries.get(id));
        let steps = delivery.map(|delivery| told(delivery, replica)).unwrap_or_default();
        let failed = steps.iter().position(|step| matches!(step.state, DeliveryState::Failed { .. }));
        failed.map_or(steps.len(), |failed| failed + 1)
    }

    pub(super) fn delivery(&self, id: &DeliveryId, cx: &App) -> AnyElement {
        let replica = cx.replica();
        let Some(delivery) = replica.open.get(&self.id).and_then(|open| open.deliveries.get(id)) else {
            return gpui_kit::Empty.into_any_element();
        };
        let c = *cx.colors();
        let pulls: HashMap<&RepoId, &Pull> = opened(delivery, replica).collect();
        let lines = told(delivery, replica).into_iter().enumerate().map(|(index, step)| {
            let (title, detail) = words::step(step, replica);
            let name = words::join([title.clone(), detail.clone()]);
            let end = Some(detail.clone()).filter(|detail| !detail.is_empty());
            let line = |glyph: Icon, hue: Hsla| {
                EventLine::new(("delivery", index), glyph, title.clone()).hue(Some(hue)).name(Some(name.clone()))
            };
            match &step.state {
                DeliveryState::Failed { .. } => {
                    let reason = result_note(detail, cx).type_code().line_clamp(6);
                    line(Icon::Warning, c.removed).below(Some(reason)).into_any_element()
                }
                DeliveryState::Waiting => line(Icon::Clock, c.text_faint).who(end).into_any_element(),
                DeliveryState::Running if step.kind == DeliveryKind::Follow => {
                    let (mark, color) = check_mark(CheckState::Pending, cx);
                    line(mark, color).who(end).into_any_element()
                }
                DeliveryState::Running => line(Icon::Check, c.claude).running(true).who(end).into_any_element(),
                DeliveryState::Done => match pulls.get(&step.repo).filter(|_| step.kind == DeliveryKind::Pull) {
                    Some(pull) => line(Icon::Pull, c.text_soft)
                        .at(Some(say::moment(delivery.at, cx)))
                        .on_click(go::go(Target::Review(pull.id.clone())))
                        .into_any_element(),
                    None => line(Icon::Check, c.added).who(end).into_any_element(),
                },
            }
        });
        event_lines(lines).into_any_element()
    }

    /// The checks of a pull request: one line that opens on them, or a card when one of them failed.
    pub(super) fn checks(&self, index: usize, id: &PullId, cx: &mut Context<Self>) -> AnyElement {
        let Some(pull) = cx.replica().pulls.get(id).cloned() else { return gpui_kit::Empty.into_any_element() };
        if is_red(&pull) {
            return self.checks_card(&pull, cx);
        }
        let (state, text) = checks_of(&pull);
        let (mark, color) = check_mark(state, cx);
        let line = EventLine::new(("checks", pull.number as usize), mark, text)
            .hue(Some(color))
            .who(Some(words::pull_life(&pull)));
        let rows = check_lines(&pull, cx);
        if rows.is_empty() {
            return line.into_any_element();
        }
        let open = self.checks.contains(id);
        let id = id.clone();
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
            if !this.checks.remove(&id) {
                this.checks.insert(id.clone());
            }
            this.resize(index, cx);
        });
        line.folds(open).below(open.then(|| card_rows(rows, cx))).on_click(toggle).into_any_element()
    }

    fn checks_card(&self, pull: &Pull, cx: &mut Context<Self>) -> AnyElement {
        let number = pull.number as usize;
        let checks = pull.checks.as_ref();
        let all = checks.map(|checks| checks.all.as_slice()).unwrap_or_default();
        let tone = match checks.and_then(|checks| checks.state) {
            Some(CheckState::Failure) => Tone::Bad,
            Some(CheckState::Success) => Tone::Good,
            _ => Tone::Faint,
        };
        let url = pull.url.clone();
        let open = Button::new(("checks-open", number), "Open PR")
            .small()
            .quiet()
            .after(Icon::External)
            .on_click(move |_, _, cx| cx.open_url(&url));
        let card = StepCard::new(("pull-checks", number), Icon::Pull, tone, format!("PR #{}", pull.number))
            .detail(pull.title.clone())
            .end(open)
            .rows(check_lines(pull, cx))
            .note(words::pull_life(pull));
        let failed = all.iter().find(|check| check.state == CheckState::Failure);
        let Some(failed) = failed else { return card.into_any_element() };
        let id = pull.id.clone();
        let fix = cx.listener(move |this, _: &ClickEvent, _, cx| this.fix_checks(id.clone(), cx));
        let fix = Button::new(("checks-fix", number), "Fix with Claude").small().primary().on_click(fix);
        let log = failed.url.clone();
        let log = Button::new(("checks-log", number), "View log")
            .small()
            .after(Icon::External)
            .disabled(log.is_empty())
            .on_click(move |_, _, cx| cx.open_url(&log));
        card.actions([fix, log]).into_any_element()
    }

    /// The line of a pull request that a delivery of the thread opened takes its new height. A pull request that the
    /// state learns after its delivery brings its card.
    pub(super) fn pull_moved(&mut self, pull: &PullId, window: &mut Window, cx: &mut Context<Self>) {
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
                self.refresh_with(window, cx);
            }
            return;
        }
        self.refresh_with(window, cx);
        // The space over a card is not the one over a line.
        for at in shown {
            self.list.remeasure_items(at.saturating_sub(1)..at + 1);
        }
        cx.notify();
    }

    fn fix_checks(&mut self, pull: PullId, cx: &mut Context<Self>) {
        cx.command(Command::FixChecks { thread: self.id.clone(), turn: TurnId::new(), pull });
        self.list.set_follow_mode(FollowMode::Tail);
        self.list.scroll_to_end();
    }
}

/// The checks that need a look come first.
fn check_lines(pull: &Pull, cx: &App) -> Vec<StatusLine> {
    let all = pull.checks.as_ref().map(|checks| checks.all.as_slice()).unwrap_or_default();
    let mut sorted: Vec<_> = all.iter().enumerate().collect();
    sorted.sort_by_key(|(_, check)| check.state);
    sorted.into_iter().map(|(index, check)| check_line(index, check, cx)).collect()
}

fn check_line(index: usize, check: &Check, cx: &App) -> StatusLine {
    let (mark, color) = check_mark(check.state, cx);
    let sign = icon(mark).text_color(color);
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
