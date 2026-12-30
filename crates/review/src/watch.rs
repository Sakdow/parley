//! Finds what is new on the forge.

use crate::{
    Event, Forge, ForgeError, List, Listed, PullAt, RemoteReview, RemoteState, discussion_with, forge::Result, limits,
    merge_remote,
};
use futures_util::{StreamExt, stream};
use protocol::{Checks, Pull, PullId, PullState, ReviewStage, Reviewer, ReviewerState, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub at: Timestamp,
    pub kind: NoticeKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeKind {
    /// The first answer of the forge. It is the only notice of this poll.
    Baseline {
        requested: u32,
        mine: u32,
    },
    /// Someone asks the user for a review. `again` if the user already sent one.
    Requested {
        pull: PullId,
        again: bool,
    },
    /// The forge stopped asking, and the app did not send a review. The user answered on the forge, or someone changed
    /// the reviewers.
    Withdrawn {
        pull: PullId,
    },
    /// New commits. The drafts must follow their lines.
    Pushed {
        pull: PullId,
        from: String,
        to: String,
    },
    /// More remarks wait for an answer on a pull request of the user.
    Remarks {
        pull: PullId,
        count: u32,
    },
    Merged {
        pull: PullId,
    },
    Closed {
        pull: PullId,
    },
}

/// Compares two states of the forge. `known` is `None` until the first poll succeeds, and an empty list after a poll
/// that found nothing. A pull request that is missing from `remote` says nothing.
pub fn compare(known: Option<&[Pull]>, remote: &[Pull], now: Timestamp) -> Vec<Notice> {
    let notice = |kind| Notice { at: now, kind };
    let Some(known) = known else {
        let count =
            |test: fn(&Pull) -> bool| remote.iter().filter(|p| p.state == PullState::Open && test(p)).count() as u32;
        return vec![notice(NoticeKind::Baseline {
            requested: count(|p| p.requested && !p.mine),
            mine: count(|p| p.mine),
        })];
    };
    remote
        .iter()
        .flat_map(|new| match known.iter().find(|old| PullAt::from(*old).is(new)) {
            Some(old) => changes(old, new),
            None if asks(new) => vec![NoticeKind::Requested { pull: new.id.clone(), again: false }],
            None => Vec::new(),
        })
        .map(notice)
        .collect()
}

fn asks(pull: &Pull) -> bool {
    pull.state == PullState::Open && pull.requested && !pull.mine
}

fn changes(old: &Pull, new: &Pull) -> Vec<NoticeKind> {
    let pull = || old.id.clone();
    if old.state != PullState::Open {
        return Vec::new();
    }
    match new.state {
        PullState::Merged => return vec![NoticeKind::Merged { pull: pull() }],
        PullState::Closed => return vec![NoticeKind::Closed { pull: pull() }],
        PullState::Open => {}
    }
    let mut out = Vec::new();
    if asks(new) && !old.requested {
        out.push(NoticeKind::Requested { pull: pull(), again: old.review.sent_at.is_some() });
    }
    if asks(old) && !new.requested && old.review.stage != ReviewStage::Sent {
        out.push(NoticeKind::Withdrawn { pull: pull() });
    }
    if old.head.sha != new.head.sha && !new.head.sha.is_empty() {
        out.push(NoticeKind::Pushed { pull: pull(), from: old.head.sha.clone(), to: new.head.sha.clone() });
    }
    if new.mine && new.remarks > old.remarks {
        out.push(NoticeKind::Remarks { pull: pull(), count: new.remarks - old.remarks });
    }
    out
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PollOptions<'a> {
    /// Slugs that the user does not want to see.
    pub muted: &'a [String],
    /// Reads all the pull requests, also the ones whose date did not change. Gitea does not move the date when someone
    /// resolves a remark or when the base branch makes a conflict, so the engine asks for this one time out of ten.
    pub full: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Poll {
    /// The pull requests that are new or different. The review inside comes from `known`: merge each one again with the
    /// version in the store, because the user can write while the poll runs.
    pub changed: Vec<Pull>,
    pub notices: Vec<Notice>,
    /// The pull requests that the forge did not give. Their last known state stays.
    pub failed: Vec<(PullAt, ForgeError)>,
}

/// Asks the forge for the pull requests to review and for the ones of the user, then reads the ones that moved. It also
/// reads each open pull request of `known` that is in no list, to learn if it is merged or closed.
#[tracing::instrument(skip_all, fields(known = known.map(<[Pull]>::len), full = options.full, reads))]
pub async fn poll(forge: &dyn Forge, known: Option<&[Pull]>, options: PollOptions<'_>, now: Timestamp) -> Result<Poll> {
    let (asked, mine) = tokio::try_join!(forge.search(List::Requested), forge.search(List::Mine))?;
    let plan = plan(known.unwrap_or_default(), asked, mine, options);
    tracing::Span::current().record("reads", plan.reads.len());

    let (mut remote, mut failed) = (plan.same, Vec::new());
    let mut reads = stream::iter(plan.reads)
        .map(|read| async move { (fetch(forge, &read.at, read.old.as_ref()).await, read) })
        .buffer_unordered(limits::PARALLEL);
    while let Some((result, read)) = reads.next().await {
        match result {
            Ok(pull) => remote.push(Pull { requested: read.requested, ..pull }),
            Err(error) => failed.push((read.at, error)),
        }
    }
    let notices = compare(known, &remote, now);
    let known = known.unwrap_or_default();
    let changed = remote.into_iter().filter(|p| !known.contains(p)).collect();
    Ok(Poll { changed, notices, failed })
}

/// Reads one pull request with its remarks and keeps what the app knows about it. The forge does not say here if it asks
/// a team of the user, so a known request stays until the next poll.
pub async fn fetch(forge: &dyn Forge, at: &PullAt, old: Option<&Pull>) -> Result<Pull> {
    let mut pull = forge.pull(at).await?;
    let (reviews, checks) = tokio::join!(forge.reviews(at), forge.checks(&at.slug, &pull.head.sha));
    let reviews = reviews?;
    pull.reviewers = reviewers(&pull, &reviews);
    pull.dismissed = dismissed(&pull, &reviews);
    let same = old.filter(|old| old.head.sha == pull.head.sha);
    know_checks(&mut pull, same, checks, Timestamp::now());
    // No commit came, so a conflict that the app knows is still there.
    if pull.conflict_unknown && same.is_some_and(|old| old.conflict && old.base == pull.base) {
        (pull.conflict, pull.conflict_unknown) = (true, false);
    }
    if pull.state == PullState::Open {
        let discussion = discussion_with(forge, at, pull.mine, reviews).await?;
        pull.remarks = discussion.waiting();
        if let Some(old) = old.filter(|_| !discussion.unread.is_empty()) {
            tracing::debug!(parts = discussion.unread.len(), "a part of the remarks did not come");
            pull.remarks = pull.remarks.max(old.remarks);
        }
        pull.requested |= old.is_some_and(|o| o.requested);
    }
    Ok(merge_remote(old, pull))
}

/// Puts the checks that came on the pull request. The checks only inform: without them, the ones that `old` has for the
/// same commit stay, with the date of their read and the reason.
pub fn know_checks(pull: &mut Pull, old: Option<&Pull>, read: Result<Checks>, now: Timestamp) {
    let (known, known_at) = old.map(|old| (old.checks.clone(), old.checks_at)).unwrap_or_default();
    match read {
        Ok(checks) => {
            let is_same = known.as_ref() == Some(&checks) && known_at.is_some();
            pull.checks_at = if is_same { known_at } else { Some(now) };
            (pull.checks, pull.checks_failed) = (Some(checks), None);
        }
        Err(error) => {
            tracing::debug!(%error, "the checks did not come");
            (pull.checks, pull.checks_at, pull.checks_failed) = (known, known_at, Some(error.to_string()));
        }
    }
}

/// The people whose last decision someone dismissed. Their new decision takes its place.
fn dismissed(pull: &Pull, reviews: &[RemoteReview]) -> Vec<Reviewer> {
    let mut decided: Vec<_> = reviews
        .iter()
        .filter(|r| matches!(r.state, RemoteState::Published(Event::Approve | Event::RequestChanges)))
        .collect();
    decided.sort_by_key(|r| (r.at, r.id));
    let is_last = |at: usize, one: &RemoteReview| {
        !decided[at + 1..].iter().any(|later| later.author.eq_ignore_ascii_case(&one.author))
    };
    let last = decided.iter().enumerate().filter(|(at, one)| one.dismissed && is_last(*at, one));
    last.map(|(_, one)| Reviewer {
        login: one.author.clone(),
        state: if one.state == RemoteState::Published(Event::Approve) {
            ReviewerState::Approved
        } else {
            ReviewerState::ChangesRequested
        },
        at: Some(one.at),
        old: one.commit != pull.head.sha,
    })
    .collect()
}

/// Where each person stands. An approval or a request of changes stays until the next one of the same person, and a
/// comment after it does not remove it. A new request of review comes after all of them.
fn reviewers(pull: &Pull, reviews: &[RemoteReview]) -> Vec<Reviewer> {
    let mut published: Vec<_> =
        reviews.iter().filter(|r| !r.dismissed && !r.author.eq_ignore_ascii_case(&pull.author)).collect();
    published.sort_by_key(|r| r.at);
    let mut all: Vec<Reviewer> = Vec::new();
    for review in published {
        let state = match review.state {
            RemoteState::Published(Event::Approve) => ReviewerState::Approved,
            RemoteState::Published(Event::RequestChanges) => ReviewerState::ChangesRequested,
            RemoteState::Published(Event::Comment) => ReviewerState::Commented,
            RemoteState::Pending | RemoteState::Asked | RemoteState::Unknown => continue,
        };
        let old = review.commit != pull.head.sha;
        let reviewer = Reviewer { login: review.author.clone(), state, at: Some(review.at), old };
        match all.iter_mut().find(|known| known.login.eq_ignore_ascii_case(&review.author)) {
            Some(known) if state != ReviewerState::Commented || known.state == ReviewerState::Commented => {
                *known = reviewer;
            }
            Some(_) => {}
            None => all.push(reviewer),
        }
    }
    for asked in &pull.reviewers {
        match all.iter_mut().find(|known| known.login.eq_ignore_ascii_case(&asked.login)) {
            Some(known) => *known = asked.clone(),
            None => all.push(asked.clone()),
        }
    }
    all.sort_by_cached_key(|reviewer| (reviewer.state, reviewer.login.to_lowercase()));
    all
}

#[derive(Debug, Default, PartialEq)]
struct Plan {
    reads: Vec<Read>,
    same: Vec<Pull>,
}

#[derive(Debug, PartialEq)]
struct Read {
    at: PullAt,
    old: Option<Pull>,
    requested: bool,
}

fn plan(known: &[Pull], asked: Vec<Listed>, mine: Vec<Listed>, options: PollOptions) -> Plan {
    let muted = |slug: &str| options.muted.iter().any(|m| m.eq_ignore_ascii_case(slug));
    let mut plan = Plan::default();
    let mut seen: Vec<PullAt> = Vec::new();
    let listed = asked.into_iter().map(|l| (l, true)).chain(mine.into_iter().map(|l| (l, false)));
    for (Listed { at, updated_at }, requested) in listed {
        if muted(&at.slug) || seen.contains(&at) {
            continue;
        }
        seen.push(at.clone());
        let old = known.iter().find(|p| at.is(p));
        match old.filter(|p| {
            let is_settled = !p.conflict && !p.conflict_unknown && p.state == PullState::Open;
            !options.full && p.updated_at == updated_at && is_settled
        }) {
            Some(same) => plan.same.push(Pull { requested, ..same.clone() }),
            None => plan.reads.push(Read { at, old: old.cloned(), requested }),
        }
    }
    let unlisted = |p: &&Pull| p.state == PullState::Open && !muted(&p.slug) && !seen.iter().any(|at| at.is(p));
    let unlisted = known.iter().filter(unlisted);
    plan.reads.extend(unlisted.map(|p| Read { at: p.into(), old: Some(p.clone()), requested: false }));
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;

    const NOW: Timestamp = Timestamp(1_000);

    fn pull(number: u32) -> Pull {
        Pull { number, ..fixtures::pull(&format!("pr_{number}")) }
    }

    fn mine(number: u32) -> Pull {
        Pull { mine: true, requested: false, ..pull(number) }
    }

    fn kinds(known: &[Pull], remote: &[Pull]) -> Vec<NoticeKind> {
        compare(Some(known), remote, NOW).into_iter().map(|n| n.kind).collect()
    }

    #[test]
    fn the_first_poll_gives_one_summary() {
        let remote: Vec<_> = (1..=50).map(pull).chain([mine(60), mine(61)]).collect();
        assert_eq!(
            compare(None, &remote, NOW),
            [Notice { at: NOW, kind: NoticeKind::Baseline { requested: 50, mine: 2 } }]
        );
        assert_eq!(compare(None, &[], NOW).len(), 1);
    }

    #[test]
    fn a_request_after_an_empty_baseline_is_new() {
        assert_eq!(kinds(&[], &[pull(1), mine(2)]), [NoticeKind::Requested { pull: "pr_1".into(), again: false }]);
    }

    #[test]
    fn nothing_new_gives_no_notice() {
        let all = [pull(1), mine(2)];
        assert!(kinds(&all, &all).is_empty());
        assert!(kinds(&all, &[]).is_empty());
    }

    #[test]
    fn a_comment_leaves_the_request_open_and_stays_quiet() {
        let mut old = pull(1);
        (old.review.stage, old.review.sent_at) = (ReviewStage::Sent, Some(Timestamp(5)));
        let new = Pull { updated_at: Timestamp(9), ..old.clone() };
        assert!(kinds(std::slice::from_ref(&old), &[new]).is_empty());
    }

    #[test]
    fn a_second_request_after_an_approval_says_again() {
        let mut old = Pull { requested: false, ..pull(1) };
        (old.review.stage, old.review.sent_at) = (ReviewStage::Sent, Some(Timestamp(5)));
        let new = Pull { requested: true, ..old.clone() };
        assert_eq!(kinds(&[old], &[new]), [NoticeKind::Requested { pull: "pr_1".into(), again: true }]);
    }

    #[test]
    fn the_end_of_a_request_is_a_notice_only_if_the_app_did_not_answer() {
        let old = pull(1);
        let new = Pull { requested: false, ..old.clone() };
        assert_eq!(
            kinds(std::slice::from_ref(&old), std::slice::from_ref(&new)),
            [NoticeKind::Withdrawn { pull: "pr_1".into() }]
        );
        let mut sent = old;
        sent.review.stage = ReviewStage::Sent;
        assert!(kinds(&[sent], &[new]).is_empty());
    }

    #[test]
    fn new_remarks_count_on_the_pull_requests_of_the_user_only() {
        let (old, other) = (mine(1), pull(2));
        let remote = [Pull { remarks: 3, ..old.clone() }, Pull { remarks: 3, ..other.clone() }];
        assert_eq!(kinds(&[old.clone(), other], &remote), [NoticeKind::Remarks { pull: "pr_1".into(), count: 3 }]);
        let answered = Pull { remarks: 1, ..old.clone() };
        assert!(kinds(&[Pull { remarks: 2, ..old }], &[answered]).is_empty());
    }

    #[test]
    fn a_push_gives_both_commits() {
        let mut new = pull(1);
        new.head.sha = "c".repeat(40);
        assert_eq!(
            kinds(&[pull(1)], &[new]),
            [NoticeKind::Pushed { pull: "pr_1".into(), from: "b".repeat(40), to: "c".repeat(40) }]
        );
    }

    #[test]
    fn the_end_of_a_pull_request_hides_its_other_changes() {
        let end = |state| {
            let mut new = Pull { state, remarks: 4, ..mine(1) };
            new.head.sha = String::new();
            kinds(&[mine(1)], &[new])
        };
        assert_eq!(end(PullState::Merged), [NoticeKind::Merged { pull: "pr_1".into() }]);
        assert_eq!(end(PullState::Closed), [NoticeKind::Closed { pull: "pr_1".into() }]);
        let merged = Pull { state: PullState::Merged, ..mine(1) };
        assert!(kinds(std::slice::from_ref(&merged), std::slice::from_ref(&merged)).is_empty());
    }

    fn listed(pull: &Pull) -> Listed {
        Listed { at: pull.into(), updated_at: pull.updated_at }
    }

    #[test]
    fn only_what_moved_is_read() {
        let moved = Listed { updated_at: Timestamp(5), ..listed(&pull(2)) };
        let conflict = Pull { conflict: true, ..mine(3) };
        let unknown = Pull { conflict_unknown: true, ..mine(8) };
        let closed = Pull { state: PullState::Closed, ..pull(6) };
        let known = [pull(1), pull(2), conflict.clone(), pull(5), closed, unknown.clone()];
        let asked = vec![listed(&pull(1)), moved, listed(&pull(4))];
        let plan = plan(&known, asked, vec![listed(&conflict), listed(&unknown)], PollOptions::default());
        assert_eq!(plan.same.iter().map(|p| p.number).collect::<Vec<_>>(), [1]);
        let reads: Vec<_> = plan.reads.iter().map(|r| (r.at.number, r.old.is_some(), r.requested)).collect();
        assert_eq!(reads, [(2, true, true), (4, false, true), (3, true, false), (8, true, false), (5, true, false)]);
    }

    #[test]
    fn a_full_poll_reads_everything_and_a_muted_repository_is_never_read() {
        let known = [pull(1), Pull { slug: "team/noise".into(), ..pull(2) }];
        let asked = || known.iter().map(listed).collect::<Vec<_>>();
        let muted = ["Team/Noise".to_string()];
        let full = plan(&known, asked(), Vec::new(), PollOptions { muted: &muted, full: true });
        assert_eq!(full.reads.len(), 1);
        let light = plan(&known, Vec::new(), Vec::new(), PollOptions { muted: &muted, full: false });
        assert_eq!(light.reads.len(), 1);
        assert!(!light.reads[0].requested);
    }

    fn review(author: &str, state: RemoteState, at: i64, commit: &str) -> RemoteReview {
        let (id, body, url) = (at as u64, String::new(), String::new());
        RemoteReview {
            id,
            author: author.into(),
            state,
            body,
            commit: commit.into(),
            dismissed: false,
            remarks: 0,
            at: Timestamp(at),
            url,
            files: Vec::new(),
        }
    }

    #[test]
    fn each_person_keeps_the_last_verdict_and_a_new_request_comes_after() {
        let head = fixtures::pull("pr_1").head.sha;
        let asked = Reviewer { login: "kite".into(), state: ReviewerState::Asked, at: None, old: false };
        let pull = Pull { author: "heron".into(), reviewers: vec![asked.clone()], ..pull(1) };
        let reviews = [
            review("wren", RemoteState::Published(Event::Approve), 1, "old"),
            review("wren", RemoteState::Published(Event::Comment), 2, &head),
            review("kite", RemoteState::Published(Event::RequestChanges), 3, &head),
            review("Owl", RemoteState::Published(Event::Comment), 4, &head),
            review("heron", RemoteState::Published(Event::Comment), 5, &head),
            review("jay", RemoteState::Pending, 6, &head),
            RemoteReview { dismissed: true, ..review("lark", RemoteState::Published(Event::RequestChanges), 7, &head) },
        ];
        let wren = Reviewer { login: "wren".into(), state: ReviewerState::Approved, at: Some(Timestamp(1)), old: true };
        let owl = Reviewer { login: "Owl".into(), state: ReviewerState::Commented, at: Some(Timestamp(4)), old: false };
        assert_eq!(reviewers(&pull, &reviews), [asked, owl, wren]);
        let lark = Reviewer {
            login: "lark".into(),
            state: ReviewerState::ChangesRequested,
            at: Some(Timestamp(7)),
            old: false,
        };
        assert_eq!(dismissed(&pull, &reviews), [lark]);
        let again = review("Lark", RemoteState::Published(Event::Approve), 8, &head);
        assert!(dismissed(&pull, &[reviews[6].clone(), again]).is_empty(), "the new decision counts");
    }

    #[test]
    fn checks_that_do_not_come_leave_the_ones_of_before_with_their_date() {
        let checks = Checks { state: None, all: Vec::new() };
        let mut first = pull(1);
        know_checks(&mut first, None, Ok(checks.clone()), Timestamp(5));
        assert_eq!((first.checks_at, first.checks_failed.clone()), (Some(Timestamp(5)), None));
        let mut second = pull(1);
        know_checks(&mut second, Some(&first), Ok(checks.clone()), Timestamp(9));
        assert_eq!(second, first, "the same checks change nothing");
        let mut third = pull(1);
        know_checks(&mut third, Some(&second), Err(ForgeError::Broken(502)), Timestamp(12));
        assert_eq!((third.checks.clone(), third.checks_at), (Some(checks), Some(Timestamp(5))));
        assert!(third.checks_failed.as_ref().unwrap().contains("502"));
        let mut other = pull(1);
        know_checks(&mut other, None, Err(ForgeError::Broken(502)), Timestamp(12));
        assert_eq!((other.checks, other.checks_at), (None, None));
    }
}
