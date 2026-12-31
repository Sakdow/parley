//! Where a review stands for the user: the choice on each comment, and the step that moves the pull request on.

use crate::{replica::Replica, *};
use std::{cmp::Reverse, collections::BTreeSet};

/// Where a message of a review goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MessagePlace {
    /// The user did not read this point of Claude.
    Unread,
    Goes,
    /// The user leaves it out.
    Out,
    /// Its line is gone from the pull request.
    Gone,
    /// Claude asks to remove its point.
    TakenBack,
    Sent,
}

/// The messages of a review, counted by where they go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Round {
    pub unread: usize,
    pub goes: usize,
    pub out: usize,
    pub gone: usize,
    pub taken_back: usize,
    pub sent: usize,
    /// Among the unread ones and those that go.
    pub blocks: usize,
    /// Among those that go.
    pub blocks_going: usize,
    /// The reviews that already left.
    pub before: usize,
}

impl Round {
    /// The messages that wait in the review: the user still reads them, or they go.
    pub fn ready(&self) -> usize {
        self.unread + self.goes
    }
}

/// One reading of a pull request by Claude.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pass {
    pub started_at: Timestamp,
    /// `None` while Claude reads.
    pub ended_at: Option<Timestamp>,
    /// What Claude did, by kind, from the first one.
    pub did: Vec<PassLine>,
}

/// The files that Claude read, the commands that it ran, or another kind of action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassLine {
    pub verb: ToolVerb,
    pub targets: Vec<String>,
    pub goes_on: bool,
}

/// The step that moves a pull request on, for the user. A list shows it as one button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PullNeed {
    /// Comments, answers or a fault wait on the page.
    Read,
    /// Nothing is left to choose: the user checks the review and sends it.
    Check,
    Watch,
    /// The review, the merge or the close starts in a few seconds.
    Undo,
    /// Claude did not read it.
    Start,
    Merge,
}

/// Where a review is, between the reading of Claude and the send.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReviewPhase {
    New,
    /// Claude reads the pull request.
    Reading,
    /// The user chooses what goes.
    Choosing,
    /// The review leaves in a few seconds, or it is on its way.
    Leaving,
    Sent,
}

/// What the page of a pull request says of its review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewStand {
    pub phase: ReviewPhase,
    pub round: Round,
    /// Claude read the pull request to its end, at least one time.
    pub is_read: bool,
    /// The comments of Claude, less those that it takes back.
    pub found: usize,
    /// The pull request is merged or closed.
    pub is_over: bool,
}

impl ReviewStand {
    /// The comments of this round that Claude does not take back.
    pub fn held(&self) -> usize {
        self.round.unread + self.round.goes + self.round.out + self.round.gone
    }

    /// The comments of this round that have a choice.
    pub fn chosen(&self) -> usize {
        self.held() - self.round.unread
    }

    /// The number of the round, when a review left before this one.
    pub fn again(&self) -> Option<usize> {
        (self.phase == ReviewPhase::Choosing && self.round.before > 0).then_some(self.round.before + 1)
    }

    /// The user still changes what goes.
    pub fn is_open(&self) -> bool {
        matches!(self.phase, ReviewPhase::New | ReviewPhase::Choosing)
    }
}

impl Review {
    /// The review is on its way to the forge.
    pub fn leaves(&self) -> bool {
        matches!(self.send, SendState::Held { .. } | SendState::Sending)
    }

    /// Claude read the pull request to its end, and the user did not send a review since.
    pub fn is_concluded(&self) -> bool {
        self.conclusion.as_ref().is_some_and(|end| self.sent_at.is_none_or(|sent| end.at > sent))
    }
}

impl Pull {
    pub fn is_open(&self) -> bool {
        self.state == PullState::Open
    }

    /// The pull request is of the user, and something on it has to be corrected.
    pub fn waits_author(&self) -> bool {
        self.mine && (self.remarks > 0 || self.conflict || self.fails())
    }

    /// The date that puts it in its place in a list: its end, or its start while it is open.
    pub fn listed_at(&self) -> Timestamp {
        self.closed_at.unwrap_or(self.created_at)
    }

    pub fn phase(&self) -> ReviewPhase {
        match self.review.stage {
            _ if self.review.leaves() => ReviewPhase::Leaving,
            ReviewStage::New => ReviewPhase::New,
            ReviewStage::Running => ReviewPhase::Reading,
            ReviewStage::Ready => ReviewPhase::Choosing,
            ReviewStage::Sent => ReviewPhase::Sent,
        }
    }

    pub fn fails(&self) -> bool {
        self.checks.as_ref().is_some_and(|checks| checks.state == Some(CheckState::Failure))
    }

    /// Someone approved the last commit and nobody asks for changes.
    pub fn is_approved(&self) -> bool {
        let has = |state| self.reviewers.iter().any(|one| one.state == state && !one.old);
        has(ReviewerState::Approved) && !has(ReviewerState::ChangesRequested)
    }

    /// The user can merge it: a colleague approved it, the checks ended without a failure and nothing waits.
    pub fn is_mergeable(&self) -> bool {
        let checks = self.checks.as_ref().and_then(|checks| checks.state);
        let is_done = !matches!(checks, Some(CheckState::Failure | CheckState::Pending));
        let is_free = self.merge_stop().is_none() && !self.conflict_unknown;
        self.mine && is_free && self.is_approved() && self.remarks == 0 && is_done
    }

    /// The user can merge it and did not say "not yet" to this commit.
    pub fn waits_merge(&self) -> bool {
        let later = &self.review.merge_later;
        self.is_mergeable() && (later.is_empty() || *later != self.head.sha)
    }

    pub fn need(&self, round: &Round) -> Option<PullNeed> {
        match (&self.review.end.as_ref().map(|end| &end.state), &self.review.send) {
            (Some(SendState::Held { .. }), _) | (_, SendState::Held { .. }) => return Some(PullNeed::Undo),
            (Some(SendState::Sending), _) | (_, SendState::Sending) => return None,
            (_, SendState::Failed { .. }) => return Some(PullNeed::Check),
            _ => {}
        }
        match self.review.stage {
            ReviewStage::Running => Some(PullNeed::Watch),
            _ if !self.is_open() => None,
            ReviewStage::Ready if round.unread > 0 => Some(PullNeed::Read),
            ReviewStage::Ready => Some(PullNeed::Check),
            _ if self.waits_author() => Some(PullNeed::Read),
            _ if self.mine => self.waits_merge().then_some(PullNeed::Merge),
            ReviewStage::Sent => (self.remarks > 0).then_some(PullNeed::Read),
            ReviewStage::New => Some(PullNeed::Start),
        }
    }

    /// Nothing moves until the user acts. A review where Claude found nothing asks nothing: the user can send it or
    /// leave it.
    pub fn asks(&self, round: &Round) -> bool {
        match self.need(round) {
            Some(PullNeed::Read | PullNeed::Merge) => true,
            Some(PullNeed::Check) => round.ready() > 0 || matches!(self.review.send, SendState::Failed { .. }),
            Some(PullNeed::Start) => self.requested && !self.draft,
            Some(PullNeed::Watch | PullNeed::Undo) | None => false,
        }
    }
}

impl Replica {
    /// Claude works on the comments of a pull request of the user, in the thread that has it.
    pub fn is_answered(&self, pull: &Pull) -> bool {
        let thread = pull.review.joined.as_ref().and_then(|thread| self.threads.get(thread));
        pull.mine && pull.is_open() && thread.is_some_and(|thread| thread.status == ThreadStatus::Working)
    }

    pub fn need_of(&self, pull: &Pull) -> Option<PullNeed> {
        if self.is_answered(pull) { None } else { pull.need(&self.round_of(&pull.id)) }
    }

    /// Nothing moves on the pull request until the user acts.
    pub fn asks(&self, pull: &Pull) -> bool {
        !self.is_answered(pull) && pull.asks(&self.round_of(&pull.id))
    }

    pub fn place_of(&self, message: &ReviewMessage) -> MessagePlace {
        match message.state {
            MessageState::Sent { .. } => MessagePlace::Sent,
            MessageState::Discarded => MessagePlace::Out,
            MessageState::Lost => MessagePlace::Gone,
            MessageState::Held { .. } | MessageState::Sending => MessagePlace::Goes,
            MessageState::Draft | MessageState::Failed { .. } if message.goes() => MessagePlace::Goes,
            _ if self.withdraw_of(&message.id).is_some() => MessagePlace::TakenBack,
            _ => MessagePlace::Unread,
        }
    }

    pub fn round_of(&self, pull: &PullId) -> Round {
        let mut round = Round::default();
        let mut left = BTreeSet::new();
        for message in self.messages.values().filter(|message| &message.pull == pull) {
            let place = self.place_of(message);
            let blocks = usize::from(message.kind == MessageKind::Blocking);
            match place {
                MessagePlace::Unread => round.unread += 1,
                MessagePlace::Goes => round.goes += 1,
                MessagePlace::Out => round.out += 1,
                MessagePlace::Gone => round.gone += 1,
                MessagePlace::TakenBack => round.taken_back += 1,
                MessagePlace::Sent => round.sent += 1,
            }
            if matches!(place, MessagePlace::Unread | MessagePlace::Goes) {
                round.blocks += blocks;
            }
            if place == MessagePlace::Goes {
                round.blocks_going += blocks;
            }
            if let MessageState::Sent { at, .. } = message.state {
                left.insert(at);
            }
        }
        let is_sent = self.pulls.get(pull).is_some_and(|pull| pull.review.sent_at.is_some());
        round.before = left.len().max(usize::from(is_sent));
        round
    }

    pub fn stand_of_review(&self, pull: &Pull) -> ReviewStand {
        let phase = pull.phase();
        let points = self.messages.values().filter(|one| one.pull == pull.id && one.original.is_some());
        let found = points.filter(|one| self.place_of(one) != MessagePlace::TakenBack).count();
        ReviewStand {
            phase,
            round: self.round_of(&pull.id),
            is_read: phase != ReviewPhase::Reading && (pull.review.conclusion.is_some() || found > 0),
            found,
            is_over: !pull.is_open(),
        }
    }

    /// Claude asks to remove this point, and the user did not answer.
    pub fn withdraw_of(&self, message: &MessageId) -> Option<&Decision> {
        self.open_decision(|kind| matches!(kind, DecisionKind::Withdraw { point, .. } if point == message))
    }

    /// Claude asks to change this text, that the user wrote, and the user did not answer.
    pub fn rewrite_of(&self, message: &MessageId) -> Option<&Decision> {
        self.open_decision(|kind| matches!(kind, DecisionKind::Rewrite { point, .. } if point == message))
    }

    /// Claude started to read the pull request and stopped before its conclusion.
    pub fn is_cut(&self, pull: &Pull) -> bool {
        let is_over = pull.review.stage != ReviewStage::Running && pull.review.conclusion.is_none();
        is_over && self.pass_of(pull).is_some()
    }

    /// The last pass of Claude, from the conversation of the review. `None` until a window has the conversation.
    pub fn pass_of(&self, pull: &Pull) -> Option<Pass> {
        let open = self.open.get(pull.review.thread.as_ref()?)?;
        let is_pass = |turn: &&Turn| matches!(turn.origin, Origin::Review { .. });
        let turn = open.turns.values().rev().find(is_pass)?;
        let mut did: Vec<PassLine> = Vec::new();
        for step in open.steps_of(&turn.id) {
            let StepBody::Tool(tool) = &step.body else { continue };
            if tool.parent.is_some() || matches!(tool.verb, ToolVerb::Plan | ToolVerb::Other) {
                continue;
            }
            let goes_on = tool.state == ToolState::Running;
            let line = match did.iter_mut().find(|line| line.verb == tool.verb) {
                Some(line) => line,
                None => {
                    did.push(PassLine { verb: tool.verb, targets: Vec::new(), goes_on: false });
                    let Some(line) = did.last_mut() else { continue };
                    line
                }
            };
            line.goes_on |= goes_on;
            if !tool.target.is_empty() && !line.targets.contains(&tool.target) {
                line.targets.push(tool.target.clone());
            }
        }
        Some(Pass { started_at: turn.started_at, ended_at: turn.ended_at, did })
    }

    /// The thread that corrects the code of this comment, while a window has its conversation.
    pub fn fix_of(&self, message: &MessageId) -> Option<&ThreadId> {
        let is_fix = |turn: &Turn| matches!(&turn.origin, Origin::Fix { message: fixed } if fixed == message);
        self.open.iter().find(|(_, open)| open.turns.values().any(is_fix)).map(|(thread, _)| thread)
    }

    /// The forge gives the login of the user as the author of their own pull requests.
    pub fn is_user(&self, login: &str) -> bool {
        self.pulls.values().any(|pull| pull.mine && pull.author == login)
    }

    /// The people who can read a pull request, from what the app saw in its repository. The flag says that the forge
    /// asked the person already.
    pub fn readers_for(&self, pull: &Pull) -> Vec<(String, bool)> {
        let same = self.pulls.values().filter(|other| other.slug == pull.slug);
        let mut people = BTreeSet::new();
        for other in same {
            people.insert(other.author.as_str());
            people.extend(other.reviewers.iter().map(|one| one.login.as_str()));
        }
        people.remove(pull.author.as_str());
        let is_asked =
            |login: &str| pull.reviewers.iter().any(|one| one.login == login && one.state == ReviewerState::Asked);
        people.into_iter().map(|login| (login.to_string(), is_asked(login))).collect()
    }

    fn open_decision(&self, is_about: impl Fn(&DecisionKind) -> bool) -> Option<&Decision> {
        self.decisions.values().find(|decision| decision.is_open() && is_about(&decision.kind))
    }

    /// The messages of a review as the user reads them: what blocks first, and the comments of the user last.
    pub fn messages_by_weight(&self, pull: &PullId) -> Vec<&ReviewMessage> {
        let mut messages = self.messages_of(pull);
        messages.sort_by_key(|message| (message.original.is_none(), message.kind.rank()));
        messages
    }

    /// The pull requests of the page Reviews, in its order.
    pub fn pulls_in_order(&self) -> Vec<&Pull> {
        let mut pulls: Vec<_> = self.pulls.values().map(|pull| (replica::group_of_pull(pull), pull)).collect();
        pulls.sort_by_key(|(group, pull)| (*group, Reverse(pull.listed_at())));
        pulls.into_iter().map(|(_, pull)| pull).collect()
    }
}

impl MessageKind {
    /// From what blocks the merge to the smallest remark.
    pub fn rank(self) -> u8 {
        match self {
            Self::Blocking => 0,
            Self::Issue => 1,
            Self::Question => 2,
            Self::Suggestion => 3,
            Self::Nitpick => 4,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    fn pull(change: impl FnOnce(&mut Pull)) -> Pull {
        let mut pull = Pull { draft: false, conflict: false, checks: None, remarks: 0, ..fixtures::pull("p") };
        change(&mut pull);
        pull
    }

    fn message(id: &str, change: impl FnOnce(&mut ReviewMessage)) -> ReviewMessage {
        let mut message = fixtures::message(id, "p");
        change(&mut message);
        message
    }

    #[test]
    fn a_point_of_claude_waits_for_the_user_and_a_comment_of_the_user_goes() {
        let mut replica = Replica::default();
        let messages = [
            message("unread", |one| one.kind = MessageKind::Blocking),
            message("kept", |one| one.kept = true),
            message("mine", |one| one.original = None),
            message("out", |one| one.state = MessageState::Discarded),
            message("gone", |one| one.state = MessageState::Lost),
            message("sent", |one| one.state = MessageState::Sent { at: Timestamp(5), remote: 1 }),
        ];
        replica.messages.extend(messages.into_iter().map(|one| (one.id.clone(), one)));
        let expected = Round { unread: 1, goes: 2, out: 1, gone: 1, sent: 1, blocks: 1, before: 1, ..Round::default() };
        assert_eq!(replica.round_of(&"p".into()), expected);
        assert_eq!(expected.ready(), 3);
    }

    #[test]
    fn what_blocks_comes_first_and_the_words_of_the_user_last() {
        let mut replica = Replica::default();
        let kind = |id: &str, kind| message(id, |one| one.kind = kind);
        let mine = ReviewMessage { original: None, ..kind("mine", MessageKind::Blocking) };
        let messages = [kind("a", MessageKind::Question), mine, kind("c", MessageKind::Blocking)];
        replica.messages.extend(messages.into_iter().map(|one| (one.id.clone(), one)));
        let order: Vec<_> = replica.messages_by_weight(&"p".into()).iter().map(|one| one.title.clone()).collect();
        assert_eq!(order, ["c", "a", "mine"]);
    }

    #[test]
    fn a_comment_of_the_user_does_not_say_that_claude_read_the_pull_request() {
        let mut replica = Replica::default();
        let ready = pull(|one| one.review.stage = ReviewStage::Ready);
        let add = |replica: &mut Replica, one: ReviewMessage| replica.messages.insert(one.id.clone(), one);
        add(&mut replica, message("mine", |one| one.original = None));
        let stand = replica.stand_of_review(&ready);
        assert_eq!((stand.phase, stand.is_read, stand.found), (ReviewPhase::Choosing, false, 0));
        add(&mut replica, message("point", |_| {}));
        add(&mut replica, message("out", |one| one.state = MessageState::Discarded));
        let stand = replica.stand_of_review(&ready);
        assert_eq!((stand.is_read, stand.found, stand.held(), stand.chosen()), (true, 2, 3, 2));
        let reads = pull(|one| one.review.stage = ReviewStage::Running);
        assert!(!replica.stand_of_review(&reads).is_read);
    }

    #[test]
    fn a_comment_after_a_send_starts_a_new_round() {
        let mut replica = Replica::default();
        let sent = message("sent", |one| one.state = MessageState::Sent { at: Timestamp(5), remote: 1 });
        let next = message("next", |one| one.original = None);
        let ready = pull(|one| one.review.stage = ReviewStage::Ready);
        replica.messages.extend([sent, next].map(|one| (one.id.clone(), one)));
        assert_eq!(replica.stand_of_review(&ready).again(), Some(2));
        let held = pull(|one| one.review.send = SendState::Held { at: Timestamp(1) });
        let stand = replica.stand_of_review(&held);
        assert_eq!((stand.phase, stand.again(), stand.is_open()), (ReviewPhase::Leaving, None, false));
    }

    #[test]
    fn the_people_of_a_repository_can_read_a_pull_request() {
        let reviewer = |login: &str, state| Reviewer { login: login.into(), state, at: None, old: false };
        let mine = pull(|one| {
            (one.id, one.slug, one.author) = ("mine".into(), "a/pages".into(), "you".into());
            one.reviewers = vec![reviewer("robin", ReviewerState::Asked)];
        });
        let other = pull(|one| {
            (one.id, one.slug, one.author) = ("other".into(), "a/pages".into(), "camille".into());
            one.reviewers = vec![reviewer("you", ReviewerState::Approved), reviewer("robin", ReviewerState::Approved)];
        });
        let far = pull(|one| (one.id, one.slug, one.author) = ("far".into(), "a/other".into(), "alex".into()));
        let mut replica = Replica::default();
        replica.pulls.extend([mine.clone(), other, far].map(|one| (one.id.clone(), one)));
        assert_eq!(replica.readers_for(&mine), [("camille".to_string(), false), ("robin".to_string(), true)]);
        assert!(replica.pulls.values().all(|one| !one.mine) && !replica.is_user("you"));
        replica.pulls.values_mut().filter(|one| one.author == "you").for_each(|one| one.mine = true);
        assert!(replica.is_user("you") && !replica.is_user("camille"));
    }

    #[test]
    fn the_last_pass_says_what_claude_did_by_kind() {
        let thread = fixtures::thread("t");
        let pass = Turn { origin: Origin::Review { pull: "p".into() }, ..fixtures::turn("pass", &thread, 0) };
        let step = |index: u32, verb, target: &str, parent: Option<&str>| Step {
            id: format!("s{index}").as_str().into(),
            thread: thread.id.clone(),
            turn: pass.id.clone(),
            index,
            at: Timestamp(0),
            body: StepBody::Tool(ToolStep {
                call: format!("c{index}"),
                name: "tool".into(),
                verb,
                target: target.into(),
                input: serde_json::Value::Null,
                output: None,
                state: if index == 3 { ToolState::Running } else { ToolState::Done },
                ended_at: None,
                parent: parent.map(Into::into),
                cause: None,
                background: false,
                stopped: false,
                resumes: None,
            }),
        };
        let steps = [
            step(0, ToolVerb::Read, "a.rs", None),
            step(1, ToolVerb::Read, "a.rs", None),
            step(2, ToolVerb::Read, "inside.rs", Some("c9")),
            step(3, ToolVerb::Run, "make check", None),
            step(4, ToolVerb::Read, "b.rs", None),
        ];
        let mut open = replica::OpenThread::default();
        open.steps.insert(pass.id.clone(), steps.into_iter().map(|step| (step.index, step)).collect());
        open.turns.insert(0, pass);
        let mut replica = Replica::default();
        replica.open.insert(thread.id.clone(), open);
        let pull = pull(|one| one.review.thread = Some(thread.id.clone()));
        let did = replica.pass_of(&pull).map(|pass| pass.did).unwrap_or_default();
        let line = |verb, targets: &[&str], goes_on| PassLine {
            verb,
            targets: targets.iter().map(ToString::to_string).collect(),
            goes_on,
        };
        assert_eq!(did, [line(ToolVerb::Read, &["a.rs", "b.rs"], false), line(ToolVerb::Run, &["make check"], true)]);
    }

    #[test]
    fn a_new_pull_request_asks_only_the_people_it_names() {
        let new = Round::default();
        assert_eq!(pull(|one| one.requested = true).need(&new), Some(PullNeed::Start));
        assert!(pull(|one| one.requested = true).asks(&new));
        assert!(!pull(|one| one.requested = false).asks(&new));
        assert!(!pull(|one| (one.requested, one.draft) = (true, true)).asks(&new));
        assert_eq!(pull(|one| one.state = PullState::Merged).need(&new), None);
    }

    #[test]
    fn a_ready_review_waits_until_each_point_has_a_choice() {
        let ready = pull(|one| one.review.stage = ReviewStage::Ready);
        assert_eq!(ready.need(&Round { unread: 1, goes: 2, ..Round::default() }), Some(PullNeed::Read));
        assert_eq!(ready.need(&Round { goes: 3, ..Round::default() }), Some(PullNeed::Check));
        let held = pull(|one| one.review.send = SendState::Held { at: Timestamp(1) });
        assert_eq!((held.need(&Round::default()), held.asks(&Round::default())), (Some(PullNeed::Undo), false));
    }

    #[test]
    fn a_review_without_a_comment_asks_nothing() {
        let ready = pull(|one| one.review.stage = ReviewStage::Ready);
        let none = Round { out: 2, ..Round::default() };
        assert_eq!((ready.need(&none), ready.asks(&none)), (Some(PullNeed::Check), false));
        assert!(ready.asks(&Round { goes: 1, ..Round::default() }));
        let refused = pull(|one| one.review.send = SendState::Failed { reason: "no".into() });
        assert!(refused.asks(&none), "the user must know that it did not leave");
    }

    #[test]
    fn the_user_merges_only_what_a_colleague_approved() {
        let reviewer = |state| Reviewer { login: "robin".into(), state, at: None, old: false };
        let mine = |reviewers: Vec<Reviewer>| pull(|one| (one.mine, one.reviewers) = (true, reviewers));
        let round = Round::default();
        assert_eq!(mine(vec![reviewer(ReviewerState::Approved)]).need(&round), Some(PullNeed::Merge));
        assert_eq!(mine(vec![reviewer(ReviewerState::Asked)]).need(&round), None);
        let mut later = mine(vec![reviewer(ReviewerState::Approved)]);
        later.review.merge_later.clone_from(&later.head.sha);
        assert_eq!((later.need(&round), later.is_mergeable()), (None, true), "the user can still merge it");
        later.head.sha = "next".into();
        assert_eq!(later.need(&round), Some(PullNeed::Merge), "the question is about one commit");
        let blocked = vec![reviewer(ReviewerState::Approved), reviewer(ReviewerState::ChangesRequested)];
        assert_eq!(mine(blocked).need(&round), None);
        let unknown = Pull { conflict_unknown: true, ..mine(vec![reviewer(ReviewerState::Approved)]) };
        assert_eq!(unknown.need(&round), None, "the forge does not know yet if it can merge");
        let conflict = Pull { conflict: true, ..mine(vec![reviewer(ReviewerState::Approved)]) };
        assert_eq!(conflict.need(&round), Some(PullNeed::Read));
    }
}
