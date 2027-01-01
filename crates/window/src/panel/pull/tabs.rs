//! The tabs of a pull request, the one that opens first, and the three steps of the review.

use super::PullPanel;
use crate::{client::Ask as _, words};
use protocol::{Command, Pull, ReviewPhase, ReviewStand, SendState, Verdict};
use ui::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Pull,
    /// The three steps of the review share one tab.
    Read,
    Comments,
    Send,
    Files,
    Map,
}

/// The tabs. The review is where its phase is.
const TABS: [View; 4] = [View::Pull, View::Read, View::Files, View::Map];
pub(super) const STEPS: [View; 3] = [View::Read, View::Comments, View::Send];

impl View {
    pub fn in_review(self) -> bool {
        STEPS.contains(&self)
    }
}

/// `2 of 5 read`, `Leaves in 4 s`
fn short(pull: &Pull, stand: &ReviewStand, seconds: u64) -> String {
    let (round, held) = (&stand.round, stand.held());
    match stand.phase {
        ReviewPhase::Reading => "Reads it".into(),
        ReviewPhase::Leaving if pull.review.send == SendState::Sending => "Leaves now".into(),
        ReviewPhase::Leaving => format!("Leaves in {seconds} s"),
        ReviewPhase::Choosing if stand.again().is_some() => words::count(round.ready(), "new comment"),
        ReviewPhase::Choosing if !stand.is_read => words::count(held, "comment"),
        ReviewPhase::Choosing if held == 0 => "Nothing found".into(),
        ReviewPhase::Choosing if round.unread > 0 => format!("{} of {held} read", stand.chosen()),
        ReviewPhase::Choosing => "Ready to send".into(),
        ReviewPhase::Sent => "Sent".into(),
        ReviewPhase::New if stand.is_over => String::new(),
        ReviewPhase::New => "Not started".into(),
    }
}

impl PullPanel {
    /// The tab where the review is.
    pub(super) fn home(&self, cx: &App) -> View {
        let Some(stand) = self.stand(cx) else { return View::Pull };
        match stand.phase {
            ReviewPhase::Leaving => View::Send,
            ReviewPhase::Reading => View::Read,
            ReviewPhase::Choosing if !stand.is_read && stand.again().is_none() => View::Pull,
            ReviewPhase::Choosing if self.messages(cx).is_empty() => View::Read,
            ReviewPhase::Choosing => View::Comments,
            ReviewPhase::New | ReviewPhase::Sent => View::Pull,
        }
    }

    /// The tab of the review opens the step where it is.
    fn view_of(&self, tab: View, cx: &App) -> View {
        let Some(stand) = self.stand(cx).filter(|_| tab == View::Read) else { return tab };
        match self.home(cx) {
            View::Pull if stand.phase == ReviewPhase::Sent => View::Send,
            View::Pull if stand.phase == ReviewPhase::Choosing => View::Comments,
            View::Pull => View::Read,
            home => home,
        }
    }

    /// The tabs of the panel. The page of the pull request draws them under its title. None is open while something
    /// else `covers` the pull request.
    pub fn tabs(&self, tight: bool, covers: bool, cx: &mut Context<Self>) -> Option<SubjectTabs> {
        let pull = self.shown(cx)?;
        let stand = self.stand(cx)?;
        let signal = cx.colors().signal;
        let waits = self.talks.read(cx).waiting();
        let about = match waits {
            0 if pull.conflict && !stand.is_over => "Conflict".to_string(),
            0 => String::new(),
            waits => format!("{waits} to answer"),
        };
        let said = match stand.phase {
            ReviewPhase::New if !stand.is_over && cx.replica().is_cut(pull) => "Stopped".into(),
            _ => short(pull, &stand, self.seconds(cx)),
        };
        let chooses = stand.phase == ReviewPhase::Choosing && (stand.is_read || stand.again().is_some());
        let is_on = |tab: View| tab == self.view || tab == View::Read && self.view.in_review();
        let open = TABS.into_iter().position(is_on).filter(|_| !covers);
        let selected = open.unwrap_or(TABS.len());
        let tab = |tab: View| match tab {
            View::Files if pull.files > 0 => {
                SubjectTab::new(Icon::File, "Files").short(pull.files.to_string()).lines(pull.added, pull.removed)
            }
            View::Files => SubjectTab::new(Icon::File, "Files"),
            View::Map => SubjectTab::new(Icon::Diagram, "Map"),
            View::Pull => {
                SubjectTab::new(Icon::Pull, "Pull request").short(about.clone()).tint((waits > 0).then_some(signal))
            }
            View::Read | View::Comments | View::Send => SubjectTab::new(Icon::Eye, "Claude’s review")
                .short(said.clone())
                .works(stand.phase == ReviewPhase::Reading)
                .tint(chooses.then_some(signal)),
        };
        let shown: Vec<_> = TABS.into_iter().map(tab).collect();
        let this = cx.weak_entity();
        let pick = move |index: usize, window: &mut Window, cx: &mut App| {
            let Some(tab) = TABS.get(index).copied() else { return };
            let _ = this.update(cx, |this, cx| {
                let stays = tab == View::Read && this.view.in_review();
                let view = if stays { this.view } else { this.view_of(tab, cx) };
                this.visit(view, window, cx);
            });
        };
        Some(SubjectTabs::new("pull-tabs", selected).tight(tight).tabs(shown).on_pick(pick))
    }

    pub(super) fn set_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.view, view);
        self.commits.update(cx, |commits, _| commits.show(view == View::Pull));
        match view {
            // The forge does not move the date of a pull request for a check, so the poll can skip it.
            View::Pull if before != View::Pull => {
                if let Some(url) = self.shown(cx).map(|pull| pull.url.clone()) {
                    cx.command(Command::WatchPull { url });
                }
            }
            View::Map => self.open_map(window, cx),
            View::Comments if before != View::Comments => self.open_waiting(cx),
            // The check lists all that leaves.
            View::Send if self.stand(cx).is_some_and(|stand| stand.is_open()) => {
                self.add_written(cx);
            }
            _ => {}
        }
        self.make_launch(window, cx);
        self.sort_comments(window, cx);
        cx.notify();
    }

    /// The steps of the review. A pull request that ended without a review has none.
    pub(super) fn track(&self, pull: &Pull, cx: &mut Context<Self>) -> Option<AnyElement> {
        let stand = self.stand(cx)?;
        let (round, phase) = (stand.round, stand.phase);
        let has_steps = stand.is_read || phase != ReviewPhase::New || self.again || !stand.is_over;
        if !has_steps {
            return None;
        }
        let mark = |number: usize, works: bool, done: bool| match (works, done) {
            (true, _) => TrackMark::Works,
            (_, true) => TrackMark::Done,
            _ => TrackMark::Number(number),
        };
        let (reads, is_sent) = (phase == ReviewPhase::Reading, phase == ReviewPhase::Sent);
        let read = TrackStep::new("Claude reads", self.reading(pull, &stand, cx), mark(1, reads, stand.is_read));
        let has_comments = !self.messages(cx).is_empty();
        let is_chosen = !reads && if has_comments { round.unread + round.taken_back == 0 } else { stand.is_read };
        let waits = phase == ReviewPhase::Choosing;
        let choose = TrackStep::new("You choose", chosen(&stand), mark(2, false, is_chosen)).waits(waits && !is_chosen);
        let send = TrackStep::new("You send", self.sending(pull, &stand, cx), mark(3, false, is_sent))
            .waits(waits && is_chosen);
        let selected = STEPS.iter().position(|view| *view == self.view);
        let this = cx.weak_entity();
        let pick = move |index: usize, window: &mut Window, cx: &mut App| {
            let Some(view) = STEPS.get(index).copied() else { return };
            let _ = this.update(cx, |this, cx| this.visit(view, window, cx));
        };
        let track = RoundTrack::new("round-track", selected).step(read).step(choose).step(send).on_pick(pick);
        Some(track.into_any_element())
    }

    /// `For 41 s`, then `In 7 min, 3 comments`
    fn reading(&self, pull: &Pull, stand: &ReviewStand, cx: &App) -> String {
        let pass = cx.replica().pass_of(pull);
        let found = if stand.found == 0 { "no comment".into() } else { words::count(stand.found, "comment") };
        match (stand.phase, pass) {
            (ReviewPhase::Reading, Some(pass)) => {
                format!("For {}", words::brief(words::between(pass.started_at, cx.now())))
            }
            (ReviewPhase::Reading, None) => "Now".into(),
            _ if cx.replica().is_cut(pull) && stand.found == 0 => "Stopped".into(),
            _ if cx.replica().is_cut(pull) => format!("Stopped, {found}"),
            _ if !stand.is_read => "Not started".into(),
            (_, Some(pass)) if pass.ended_at.is_some() => {
                let ended = pass.ended_at.unwrap_or(pass.started_at);
                format!("In {}, {found}", words::brief(words::between(pass.started_at, ended)))
            }
            _ => words::sentence(&found),
        }
    }

    /// What leaves, or when it left.
    fn sending(&self, pull: &Pull, stand: &ReviewStand, cx: &App) -> String {
        match (stand.phase, pull.review.sent_at) {
            (ReviewPhase::Leaving, _) if pull.review.send == SendState::Sending => "Leaves now".into(),
            (ReviewPhase::Leaving, _) => format!("Leaves in {} s", self.seconds(cx)),
            (ReviewPhase::Sent, Some(at)) => words::sentence(&words::ago(cx.now(), at, cx.zone())),
            _ if pull.mine => "Only if you want".into(),
            (ReviewPhase::Choosing, _) => super::kind::verdict_name(pull.review.verdict).into(),
            _ => "Nothing sent".into(),
        }
    }
}

fn chosen(stand: &ReviewStand) -> String {
    let round = &stand.round;
    match stand.phase {
        ReviewPhase::Reading => "After that".into(),
        ReviewPhase::Sent => {
            let sent = format!("{} sent", words::count(round.sent, "comment"));
            if round.out > 0 { format!("{sent}, {} left out", round.out) } else { sent }
        }
        _ if stand.held() == 0 && stand.is_read => "Nothing to choose".into(),
        _ if stand.held() == 0 => "No comment yet".into(),
        _ if round.unread > 0 => format!("{} of {} read", stand.chosen(), stand.held()),
        _ => format!("{} to send", words::count(round.goes, "comment")),
    }
}

/// A review that says nothing cannot leave.
pub(super) fn can_leave(stand: &ReviewStand, general: &str, verdict: Verdict) -> bool {
    stand.is_open() && (stand.round.ready() > 0 || !general.trim().is_empty() || verdict != Verdict::Comment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Round, fixtures};
    use std::prelude::v1::test;

    fn said(phase: ReviewPhase, is_read: bool, round: Round) -> String {
        let stand = ReviewStand { phase, round, is_read, found: round.ready(), is_over: false };
        short(&fixtures::pull("p"), &stand, 4)
    }

    #[test]
    fn the_tab_of_the_review_says_what_is_left_to_do() {
        let round = |unread, goes, before| Round { unread, goes, before, ..Round::default() };
        assert_eq!(said(ReviewPhase::New, false, round(0, 0, 0)), "Not started");
        assert_eq!(said(ReviewPhase::Reading, false, round(0, 0, 0)), "Reads it");
        assert_eq!(said(ReviewPhase::Choosing, true, round(2, 1, 0)), "1 of 3 read");
        assert_eq!(said(ReviewPhase::Choosing, true, round(0, 3, 0)), "Ready to send");
        assert_eq!(said(ReviewPhase::Choosing, true, round(0, 0, 0)), "Nothing found");
        assert_eq!(said(ReviewPhase::Choosing, false, round(0, 1, 0)), "1 comment");
        assert_eq!(said(ReviewPhase::Choosing, true, round(1, 0, 1)), "1 new comment");
        assert_eq!(said(ReviewPhase::Leaving, true, round(0, 3, 0)), "Leaves in 4 s");
    }

    #[test]
    fn a_review_without_a_word_does_not_leave() {
        let stand = |goes, phase| ReviewStand {
            phase,
            round: Round { goes, ..Round::default() },
            is_read: true,
            found: 0,
            is_over: false,
        };
        assert!(!can_leave(&stand(0, ReviewPhase::Choosing), " ", Verdict::Comment));
        assert!(can_leave(&stand(0, ReviewPhase::Choosing), "", Verdict::Approve));
        assert!(can_leave(&stand(0, ReviewPhase::New), "Fine", Verdict::Comment));
        assert!(!can_leave(&stand(2, ReviewPhase::Leaving), "", Verdict::Approve));
    }
}
