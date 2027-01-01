//! What waits on a pull request, and the button that goes on with it. The page Work, the sidebar and the page Reviews
//! use the same.

use super::say;
use crate::{
    client::Ask as _,
    go::{self, Target, Then},
    panel::pull::{other_repos, words_of, workspace_of},
    words,
};
use protocol::{
    Command, EndHow, Pull, PullId, PullNeed, PullState, Refusal, ReviewLaunch, ReviewStage, ReviewerState, Round,
    SendState, Timestamp, Verdict, WorkspaceId, replica::Replica,
};
use ui::prelude::*;

/// The changed lines under which a pull request is small, medium, then big.
const SIZES: [(u32, &str); 3] = [(40, "Small"), (300, "Medium"), (1500, "Big")];
/// After this time without a change, a draft is quiet.
const QUIET: u64 = 14 * 24 * 3600;

#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    /// What the user must know, in one short sentence.
    pub text: String,
    /// Nothing moves until the user acts.
    pub asks: bool,
    /// Claude works on it now.
    pub works: bool,
}

pub fn says(pull: &Pull, cx: &App) -> Said {
    match crate::limits::back_of_pull(pull, cx) {
        Some(text) => Said { text, asks: false, works: true },
        None => said(pull, cx.replica(), cx.now()),
    }
}

/// What the user must know of the pull request, in one short sentence.
pub fn reason(pull: &Pull, cx: &App) -> String {
    says(pull, cx).text
}

fn said(pull: &Pull, replica: &Replica, now: Timestamp) -> Said {
    let answered = replica.is_answered(pull);
    let works = answered || pull.review.stage == ReviewStage::Running;
    let text = match answered {
        true => "Claude answers the comments".into(),
        false => reason_of(pull, &replica.round_of(&pull.id), now),
    };
    Said { text, asks: replica.asks(pull), works }
}

/// The seconds before an action that the user can take back.
pub fn seconds(at: Timestamp, now: Timestamp) -> u64 {
    at.since(now).as_secs().max(1)
}

/// `Merges in 4 s`, or why the forge refused the end that the user asked for.
pub fn end(pull: &Pull, now: Timestamp) -> Option<String> {
    let end = pull.review.end.as_ref()?;
    let verb = |merge: &str, close: &str| if end.how == EndHow::Merge { merge.to_string() } else { close.to_string() };
    Some(match &end.state {
        SendState::Held { at } => format!("{} in {} s", verb("Merges", "Closes"), seconds(*at, now)),
        SendState::Sending => verb("Merges now", "Closes now"),
        SendState::Failed { .. } => verb("The merge did not pass", "The close did not pass"),
        SendState::Idle => return None,
    })
}

fn reason_of(pull: &Pull, round: &Round, now: Timestamp) -> String {
    let is_over = pull.review.end.as_ref().is_some_and(|end| matches!(end.state, SendState::Failed { .. }));
    if let Some(end) = end(pull, now).filter(|_| !(is_over && pull.review.leaves())) {
        return end;
    }
    match &pull.review.send {
        SendState::Held { at } => return format!("Leaves in {} s", seconds(*at, now)),
        SendState::Sending => return "Leaves now".into(),
        SendState::Failed { .. } => return "The review did not leave".into(),
        SendState::Idle => {}
    }
    match pull.review.stage {
        ReviewStage::Running => "Claude reads it".into(),
        ReviewStage::Ready => found(pull, round),
        _ if pull.mine => mine(pull),
        ReviewStage::Sent if pull.is_open() && pull.remarks > 0 => format!("{} answered you", name(&pull.author)),
        ReviewStage::Sent => sent(pull, round),
        ReviewStage::New => arrived(pull, now),
    }
}

/// Why a review has no comment to send, when Claude is not the one who found none.
pub fn nothing_goes(pull: &Pull, round: &Round) -> Option<String> {
    match (round.gone, round.out) {
        (0, 0) if pull.review.is_concluded() => None,
        (0, 0) => Some("Your review is ready".into()),
        (0, out) => Some(format!("You left out {}", words::count(out, "comment"))),
        (1, _) => Some("1 comment lost its line".into()),
        (gone, _) => Some(format!("{gone} comments lost their line")),
    }
}

/// `3 comments, 1 blocks the merge`
fn found(pull: &Pull, round: &Round) -> String {
    let comments = words::count(round.ready(), "comment");
    match (round.ready(), round.unread, round.blocks) {
        (0, ..) => nothing_goes(pull, round).unwrap_or_else(|| "Claude found nothing".into()),
        (_, 0, _) => format!("{comments} ready to send"),
        (.., 0) => comments,
        (.., 1) => format!("{comments}, 1 blocks the merge"),
        (.., blocks) => format!("{comments}, {blocks} block the merge"),
    }
}

/// `You approved`, `You commented`, `You asked for changes`
pub fn verdict_said(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Approve => "You approved",
        Verdict::Comment => "You commented",
        Verdict::RequestChanges => "You asked for changes",
    }
}

fn sent(pull: &Pull, round: &Round) -> String {
    let said = verdict_said(pull.review.verdict);
    match (pull.state, pull.review.verdict) {
        (PullState::Merged, _) => format!("{said}, merged"),
        (PullState::Closed, _) => format!("{said}, closed"),
        (PullState::Open, Verdict::Approve) => said.into(),
        (PullState::Open, _) if round.sent > 0 => {
            format!("{} has your {}", name(&pull.author), words::count(round.sent, "comment"))
        }
        (PullState::Open, _) => format!("{} has your comments", name(&pull.author)),
    }
}

/// The people who wrote a review and did not approve the pull request.
fn critics(pull: &Pull) -> Vec<String> {
    let wrote = |state| matches!(state, ReviewerState::Commented | ReviewerState::ChangesRequested);
    pull.reviewers.iter().filter(|one| wrote(one.state)).map(|one| name(&one.login)).collect()
}

fn mine(pull: &Pull) -> String {
    let conflict = if pull.conflict { ", conflict" } else { "" };
    let asked = pull.reviewers.iter().find(|one| one.state == ReviewerState::Asked);
    match pull.state {
        PullState::Merged => return "Merged".into(),
        PullState::Closed => return "Closed".into(),
        PullState::Open => {}
    }
    if pull.remarks > 0 {
        let comments = words::count(pull.remarks as usize, "comment");
        return match critics(pull).as_slice() {
            [one] => format!("{one} left {comments}{conflict}"),
            _ => format!("{comments} to answer{conflict}"),
        };
    }
    if pull.conflict {
        return format!("Conflict with {}", pull.base.branch);
    }
    if pull.fails() {
        return "Tests failed".into();
    }
    match asked {
        _ if pull.draft => "Draft".into(),
        _ if pull.is_mergeable() => "Approved, ready to merge".into(),
        _ if pull.is_approved() => "Approved, the checks run".into(),
        Some(person) => format!("{} has not read it yet", name(&person.login)),
        None if pull.reviewers.is_empty() => "Nobody has read it yet".into(),
        None => "Read, not approved".into(),
    }
}

/// A pull request that nobody read here yet: what makes a review useless now, or its size.
fn arrived(pull: &Pull, now: Timestamp) -> String {
    let approved = pull.reviewers.iter().any(|one| one.state == ReviewerState::Approved);
    match pull.state {
        PullState::Merged if approved => return "Others approved it, merged".into(),
        PullState::Merged => return "Merged".into(),
        PullState::Closed => return "Closed".into(),
        PullState::Open => {}
    }
    if pull.draft {
        let is_quiet = now.since(pull.updated_at).as_secs() >= QUIET;
        let quiet = if is_quiet { format!(", quiet for {}", say::age(now, pull.updated_at)) } else { String::new() };
        return format!("Draft{quiet}{}", if pull.conflict { ", conflict" } else { "" });
    }
    if pull.fails() {
        return "Tests failed".into();
    }
    if pull.conflict {
        return format!("Conflict with {}", pull.base.branch);
    }
    let lines = pull.added + pull.removed;
    let size = SIZES.iter().find(|(under, _)| lines < *under).map_or("Very big", |(_, size)| *size);
    format!("{size}, {}", words::count(pull.files as usize, "file"))
}

/// A login starts with a capital, as a name does.
pub fn name(login: &str) -> String {
    words::sentence(login)
}

/// The one button of the row. A row that waits for nothing has none: a click on it opens the page.
pub fn button(pull: &Pull, cx: &App) -> Option<Button> {
    let id = pull.id.clone();
    let act = |label: &'static str| Button::new(SharedString::from(format!("act-{id}")), label);
    let open = go::go(Target::Review(id.clone()));
    let send = |command: Command| move |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(command.clone());
    Some(match cx.replica().need_of(pull)? {
        PullNeed::Read => act("Read").on_click(open),
        PullNeed::Check => act("Check").on_click(open),
        PullNeed::Watch => act("Watch").on_click(open),
        PullNeed::Undo => act("Undo").on_click(send(undo(pull))),
        PullNeed::Merge => act("Merge").on_click(send(Command::MergePull { pull: id.clone() })),
        PullNeed::Start => {
            let id = id.clone();
            act("Start").on_click(move |_, window, cx| start(&id, window, cx))
        }
    })
}

/// Takes back what leaves in a few seconds. An end that the forge refused leaves no more, so the review comes first.
pub fn undo(pull: &Pull) -> Command {
    let id = pull.id.clone();
    let is_held = |send: &SendState| matches!(send, SendState::Held { .. });
    match &pull.review.end {
        Some(end) if is_held(&end.state) || !is_held(&pull.review.send) => Command::CancelEnd { pull: id },
        _ => Command::CancelSend { pull: id },
    }
}

/// Claude reads the pull request at once, with the other repositories of the workspace. `None` without a workspace.
pub fn launch(pull: &PullId, cx: &mut App) -> Option<Task<Result<(), Refusal>>> {
    let workspace = workspace_of(pull, cx)?;
    Some(launch_in(pull, workspace, cx))
}

/// The same from a workspace, with the words that the user typed on the page of the pull request.
pub fn launch_in(pull: &PullId, workspace: WorkspaceId, cx: &mut App) -> Task<Result<(), Refusal>> {
    let repos = other_repos(pull, &workspace, cx).into_iter().map(|(repo, _)| repo).collect();
    let (intent, focus) = words_of(pull, cx);
    let (intent, focus) = (intent.trim().to_string(), focus.trim().to_string());
    let launch = ReviewLaunch { pull: pull.clone(), workspace, intent, focus, repos, fresh: false };
    cx.command_result(Command::LaunchReview(launch))
}

/// Starts a review from a list. The page of the pull request has the options.
pub fn start(pull: &PullId, window: &mut Window, cx: &mut App) {
    let Some(answer) = launch(pull, cx) else {
        return window.dispatch_action(Box::new(go::Go(Target::Launch(pull.clone()))), cx);
    };
    let pull = pull.clone();
    window
        .spawn(cx, async move |cx| {
            if answer.await.is_err() {
                return;
            }
            let _ = cx.update(|window, cx| {
                let Some(shown) = cx.replica().pulls.get(&pull) else { return };
                let text = format!("Claude reads PR #{}", shown.number);
                let stop = shown.review.thread.clone().map(|thread| ("Stop", Then::send(Command::Stop { thread })));
                go::tell(text, stop, window, cx);
            });
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Conclusion, PullEnd, Reviewer, fixtures};

    const NOW: Timestamp = Timestamp(1_000_000_000_000);

    fn said(change: impl FnOnce(&mut Pull)) -> String {
        said_with(Round::default(), change)
    }

    fn said_with(round: Round, change: impl FnOnce(&mut Pull)) -> String {
        let mut pull = Pull { draft: false, conflict: false, checks: None, ..fixtures::pull("p") };
        change(&mut pull);
        reason_of(&pull, &round, NOW)
    }

    #[test]
    fn a_new_pull_request_says_its_size_or_why_it_waits() {
        let size = |added: u32| said(move |pull| (pull.added, pull.removed, pull.files) = (added, 0, 3));
        assert_eq!(
            [39, 40, 300, 1500].map(size),
            ["Small, 3 files", "Medium, 3 files", "Big, 3 files", "Very big, 3 files"]
        );
        assert_eq!(said(|pull| pull.conflict = true), "Conflict with main");
        let draft =
            |age: i64| said(move |pull| (pull.draft, pull.updated_at) = (true, Timestamp(NOW.0 - age * 86_400_000)));
        assert_eq!([draft(2), draft(50)], ["Draft", "Draft, quiet for 7 weeks"]);
        assert_eq!(said(|pull| pull.state = PullState::Merged), "Merged");
    }

    #[test]
    fn a_pull_request_of_the_user_says_who_holds_it() {
        let reviewer = |state| Reviewer { login: "robin".into(), state, at: None, old: false };
        let with = |state, remarks| {
            said(move |pull| (pull.mine, pull.remarks, pull.reviewers) = (true, remarks, vec![reviewer(state)]))
        };
        assert_eq!(with(ReviewerState::Asked, 0), "Robin has not read it yet");
        assert_eq!(with(ReviewerState::Approved, 0), "Approved, ready to merge");
        assert_eq!(with(ReviewerState::Commented, 2), "Robin left 2 comments");
        assert_eq!(said(|pull| (pull.mine, pull.remarks) = (true, 2)), "2 comments to answer");
        assert_eq!(said(|pull| (pull.mine, pull.reviewers) = (true, Vec::new())), "Nobody has read it yet");
    }

    #[test]
    fn a_review_says_what_claude_found_and_when_it_leaves() {
        let ready = |unread, goes, blocks| {
            let round = Round { unread, goes, blocks, ..Round::default() };
            said_with(round, |pull| {
                pull.review.stage = ReviewStage::Ready;
                pull.review.conclusion = Some(conclusion());
            })
        };
        assert_eq!(ready(0, 0, 0), "Claude found nothing");
        assert_eq!(ready(2, 1, 1), "3 comments, 1 blocks the merge");
        assert_eq!(ready(0, 3, 1), "3 comments ready to send");
        assert_eq!(said(|pull| pull.review.stage = ReviewStage::Running), "Claude reads it");
        let held = SendState::Held { at: Timestamp(NOW.0 + 4_000) };
        assert_eq!(said(|pull| pull.review.send = held.clone()), "Leaves in 4 s");
        let merge = PullEnd { how: EndHow::Merge, state: held };
        assert_eq!(said(|pull| pull.review.end = Some(merge)), "Merges in 4 s");
    }

    fn conclusion() -> Conclusion {
        let (verdict, reason) = (Verdict::Comment, "Nothing blocks".into());
        Conclusion { verdict, reason, holds: Vec::new(), not_run: Vec::new(), at: NOW }
    }

    #[test]
    fn claude_found_nothing_only_when_it_read_all_and_wrote_nothing() {
        let ready = |gone, out| {
            let round = Round { gone, out, ..Round::default() };
            said_with(round, |pull| pull.review.stage = ReviewStage::Ready)
        };
        assert_eq!(ready(0, 0), "Your review is ready", "only the words of the user leave");
        assert_eq!(ready(1, 0), "1 comment lost its line");
        assert_eq!(ready(2, 1), "2 comments lost their line");
        assert_eq!(ready(0, 3), "You left out 3 comments");
        let sent = said(|pull| {
            pull.review.stage = ReviewStage::Ready;
            pull.review.conclusion = Some(conclusion());
            pull.review.sent_at = Some(Timestamp(NOW.0 + 1));
        });
        assert_eq!(sent, "Your review is ready", "the conclusion is of the review that left");
    }

    #[test]
    fn undo_takes_back_the_review_that_leaves_after_a_merge_that_failed() {
        let end = |state| Some(PullEnd { how: EndHow::Merge, state });
        let held = || SendState::Held { at: Timestamp(NOW.0 + 4_000) };
        let failed = || SendState::Failed { reason: "Conflict.".into() };
        let mut pull = fixtures::pull("p");
        (pull.review.end, pull.review.send) = (end(failed()), held());
        assert!(matches!(undo(&pull), Command::CancelSend { .. }));
        assert_eq!(reason_of(&pull, &Round::default(), NOW), "Leaves in 4 s");
        (pull.review.end, pull.review.send) = (end(held()), SendState::Idle);
        assert!(matches!(undo(&pull), Command::CancelEnd { .. }));
        pull.review.end = end(failed());
        assert!(matches!(undo(&pull), Command::CancelEnd { .. }), "the user reads why, and the card leaves");
        assert_eq!(reason_of(&pull, &Round::default(), NOW), "The merge did not pass");
    }
}
