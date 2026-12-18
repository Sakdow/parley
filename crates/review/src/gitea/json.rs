use crate::{
    Check, CheckState, Checks, Event, ForgeError, Listed, NewPull, NewReview, PullAt, RemoteRemark, RemoteReview,
    RemoteState, forge::Result, pull_id,
};
use protocol::{DiffSide, PullRef, PullState, Review as LocalReview, Reviewer, ReviewerState, Timestamp};
use serde::Deserialize;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

/// Gitea writes `null` for a deleted user.
#[derive(Deserialize, Default)]
pub struct User {
    #[serde(default)]
    pub login: String,
}

fn login(user: Option<User>) -> String {
    user.map(|u| u.login).filter(|l| !l.is_empty()).unwrap_or_else(|| "ghost".into())
}

/// 0 for a date that is missing or not readable.
fn date(text: &Option<String>) -> Timestamp {
    let parsed = text.as_deref().and_then(|t| OffsetDateTime::parse(t, &Rfc3339).ok());
    Timestamp(parsed.map_or(0, |d| (d.unix_timestamp_nanos() / 1_000_000) as i64))
}

#[derive(Deserialize)]
pub struct Issue {
    number: u32,
    updated_at: Option<String>,
    repository: Option<Repository>,
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
}

impl Issue {
    pub fn into_listed(self) -> Result<Listed> {
        let missing = || ForgeError::Unreadable("a pull request without its repository".into());
        let slug = self.repository.ok_or_else(missing)?.full_name;
        Ok(Listed { at: PullAt::new(slug, self.number), updated_at: date(&self.updated_at) })
    }
}

#[derive(Deserialize)]
pub struct Pull {
    number: u32,
    #[serde(default)]
    title: String,
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    user: Option<User>,
    #[serde(default)]
    state: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    merged: bool,
    #[serde(default)]
    mergeable: bool,
    labels: Option<Vec<Label>>,
    additions: Option<u32>,
    deletions: Option<u32>,
    changed_files: Option<u32>,
    requested_reviewers: Option<Vec<User>>,
    assignees: Option<Vec<User>>,
    milestone: Option<Milestone>,
    #[serde(default)]
    merge_base: String,
    head: Branch,
    base: Branch,
    created_at: Option<String>,
    updated_at: Option<String>,
    closed_at: Option<String>,
    merged_by: Option<User>,
}

#[derive(Deserialize)]
struct Label {
    name: String,
}

#[derive(Deserialize)]
struct Milestone {
    title: String,
}

#[derive(Deserialize)]
struct Branch {
    /// The name of the branch, also after someone deleted it. `ref` then points to `refs/pull/N/head`.
    #[serde(default)]
    label: String,
    #[serde(default, rename = "ref")]
    name: String,
    #[serde(default)]
    sha: String,
}

impl Branch {
    fn into_ref(self) -> PullRef {
        PullRef { branch: if self.label.is_empty() { self.name } else { self.label }, sha: self.sha }
    }
}

impl Pull {
    pub fn into_pull(self, base: &str, slug: &str, me: &str, commits: u32) -> Result<protocol::Pull> {
        let state = match self.state.as_str() {
            _ if self.merged => PullState::Merged,
            "closed" => PullState::Closed,
            _ => PullState::Open,
        };
        let is_me = |user: &User| user.login.eq_ignore_ascii_case(me);
        let mine = self.user.as_ref().is_some_and(is_me);
        let mut from = self.base.into_ref();
        // The tip of the base branch moves without the pull request. The merge base is where its changes start.
        if !self.merge_base.is_empty() {
            from.sha = self.merge_base;
        }
        let at = PullAt::new(slug, self.number);
        let requested = self.requested_reviewers.unwrap_or_default();
        let asked =
            |user: &User| Reviewer { login: user.login.clone(), state: ReviewerState::Asked, at: None, old: false };
        Ok(protocol::Pull {
            id: pull_id(base, &at),
            slug: at.slug,
            number: self.number,
            title: self.title,
            body: self.body.unwrap_or_default().replace("\r\n", "\n"),
            url: self.html_url,
            author: login(self.user),
            mine,
            requested: requested.iter().any(is_me),
            head: self.head.into_ref(),
            base: from,
            state,
            draft: self.draft,
            // Gitea also answers "not mergeable" for a draft, and during the seconds after a push.
            conflict: state == PullState::Open && !self.draft && !self.mergeable,
            labels: self.labels.unwrap_or_default().into_iter().map(|l| l.name).collect(),
            added: self.additions.unwrap_or(0),
            removed: self.deletions.unwrap_or(0),
            files: self.changed_files.unwrap_or(0),
            commits,
            remarks: 0,
            created_at: date(&self.created_at),
            updated_at: date(&self.updated_at),
            closed_at: self.closed_at.is_some().then(|| date(&self.closed_at)).filter(|_| state != PullState::Open),
            merged_by: self.merged_by.filter(|_| state == PullState::Merged).map(|user| login(Some(user))),
            assignees: self.assignees.unwrap_or_default().into_iter().map(|user| login(Some(user))).collect(),
            milestone: self.milestone.map(|milestone| milestone.title),
            reviewers: requested.iter().filter(|user| !user.login.is_empty()).map(asked).collect(),
            checks: None,
            repo: None,
            review: LocalReview::default(),
        })
    }
}

#[derive(Deserialize)]
pub struct Review {
    id: u64,
    user: Option<User>,
    #[serde(default)]
    state: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    commit_id: String,
    #[serde(default)]
    dismissed: bool,
    #[serde(default)]
    comments_count: u32,
    submitted_at: Option<String>,
    #[serde(default)]
    html_url: String,
}

impl Review {
    pub fn into_review(self) -> RemoteReview {
        let state = match self.state.as_str() {
            "PENDING" => RemoteState::Pending,
            "COMMENT" => RemoteState::Published(Event::Comment),
            "APPROVED" => RemoteState::Published(Event::Approve),
            "REQUEST_CHANGES" => RemoteState::Published(Event::RequestChanges),
            "REQUEST_REVIEW" => RemoteState::Asked,
            _ => RemoteState::Unknown,
        };
        RemoteReview {
            id: self.id,
            author: login(self.user),
            state,
            body: self.body,
            commit: self.commit_id,
            dismissed: self.dismissed,
            remarks: self.comments_count,
            at: date(&self.submitted_at),
            url: self.html_url,
        }
    }
}

#[derive(Deserialize)]
pub struct Remark {
    id: u64,
    user: Option<User>,
    #[serde(default)]
    body: String,
    resolver: Option<User>,
    path: Option<String>,
    #[serde(default)]
    position: u32,
    #[serde(default)]
    original_position: u32,
    created_at: Option<String>,
    #[serde(default)]
    html_url: String,
}

impl Remark {
    pub fn into_remark(self) -> RemoteRemark {
        let (side, line) = match self.position {
            0 => (DiffSide::Old, self.original_position),
            line => (DiffSide::New, line),
        };
        RemoteRemark {
            id: self.id,
            author: login(self.user),
            body: self.body,
            at: date(&self.created_at),
            url: self.html_url,
            resolved: self.resolver.is_some(),
            place: self.path.map(|path| (path, side, line)),
            verdict: None,
        }
    }
}

#[derive(Deserialize)]
pub struct Status {
    #[serde(default)]
    state: String,
    statuses: Option<Vec<OneStatus>>,
}

#[derive(Deserialize)]
struct OneStatus {
    #[serde(default)]
    context: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    target_url: String,
}

fn check_state(word: &str) -> CheckState {
    match word {
        "success" => CheckState::Success,
        "failure" | "error" => CheckState::Failure,
        "warning" => CheckState::Warning,
        "skipped" => CheckState::Skipped,
        _ => CheckState::Pending,
    }
}

impl Status {
    pub fn into_checks(self) -> Checks {
        let check = |s: OneStatus| Check {
            name: s.context,
            state: check_state(&s.status),
            detail: s.description,
            url: s.target_url,
        };
        let all: Vec<_> = self.statuses.unwrap_or_default().into_iter().map(check).collect();
        Checks { state: (!all.is_empty()).then(|| check_state(&self.state)), all }
    }
}

pub fn new_review(review: &NewReview) -> Value {
    let event = match review.event {
        Event::Comment => "COMMENT",
        Event::Approve => "APPROVED",
        Event::RequestChanges => "REQUEST_CHANGES",
    };
    let comments: Vec<_> = review
        .remarks
        .iter()
        .map(|r| {
            let (old, new) = match r.side {
                DiffSide::Old => (r.line, 0),
                DiffSide::New => (0, r.line),
            };
            json!({ "path": r.path, "body": r.body, "old_position": old, "new_position": new })
        })
        .collect();
    json!({ "event": event, "body": review.body, "commit_id": review.commit, "comments": comments })
}

pub fn new_pull(pull: &NewPull) -> Value {
    json!({ "title": pull.title, "body": pull.body, "head": pull.head, "base": pull.base })
}

/// Reads `issue_id: 12` in the refusal of a second pull request between the same branches. This field holds the number.
pub fn number_in_conflict(message: &str) -> Option<u32> {
    let (_, rest) = message.split_once("issue_id: ")?;
    rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pull(changes: Value) -> protocol::Pull {
        let mut value = json!({
            "number": 7, "title": "A change", "body": "a\r\nb", "html_url": "https://forge.test/team/app/pulls/7",
            "user": { "login": "heron" }, "state": "open", "draft": false, "merged": false, "mergeable": true,
            "labels": null, "additions": 3, "deletions": null, "changed_files": 1, "merge_base": "c0",
            "requested_reviewers": [{ "login": "Wren" }],
            "head": { "label": "topic", "ref": "refs/pull/7/head", "sha": "a1" },
            "base": { "label": "main", "ref": "main", "sha": "b1" },
            "created_at": "2026-03-01T10:00:00+02:00", "updated_at": "2026-03-01T08:00:01Z",
        });
        for (key, new) in changes.as_object().unwrap() {
            value[key] = new.clone();
        }
        let remote: Pull = serde_json::from_value(value).unwrap();
        remote.into_pull("https://forge.test", "team/app", "wren", 2).unwrap()
    }

    #[test]
    fn a_pull_request_of_gitea_becomes_one_of_the_app() {
        let pull = pull(json!({}));
        assert_eq!((pull.slug.as_str(), pull.number, pull.body.as_str()), ("team/app", 7, "a\nb"));
        assert_eq!(pull.head, PullRef { branch: "topic".into(), sha: "a1".into() });
        assert_eq!(pull.base, PullRef { branch: "main".into(), sha: "c0".into() });
        assert_eq!(pull.updated_at.0 - pull.created_at.0, 1000);
        assert!(pull.requested && !pull.mine && !pull.conflict);
        assert_eq!((pull.added, pull.removed, pull.commits), (3, 0, 2));
    }

    #[test]
    fn only_an_open_pull_request_that_is_ready_can_have_a_conflict() {
        assert!(pull(json!({ "mergeable": false })).conflict);
        assert!(!pull(json!({ "mergeable": false, "draft": true })).conflict);
        assert!(!pull(json!({ "mergeable": false, "state": "closed", "merged": true })).conflict);
    }

    #[test]
    fn the_state_and_the_author_survive_a_deleted_user() {
        assert_eq!(pull(json!({ "state": "closed" })).state, PullState::Closed);
        assert_eq!(pull(json!({ "state": "closed", "merged": true })).state, PullState::Merged);
        assert_eq!(pull(json!({ "user": null })).author, "ghost");
        assert!(pull(json!({ "user": { "login": "WREN" } })).mine);
    }

    #[test]
    fn the_people_and_the_milestone_come_with_the_pull_request() {
        let open = pull(json!({ "assignees": [{ "login": "heron" }], "milestone": { "title": "v2.3" } }));
        assert_eq!(open.assignees, ["heron"]);
        assert_eq!(open.milestone.as_deref(), Some("v2.3"));
        assert_eq!(
            open.reviewers,
            [Reviewer { login: "Wren".into(), state: ReviewerState::Asked, at: None, old: false }]
        );
        assert_eq!((open.closed_at, open.merged_by), (None, None));

        let merged = json!({ "state": "closed", "merged": true, "closed_at": "2026-03-02T08:00:00Z", "merged_by": { "login": "kite" } });
        let merged = pull(merged);
        assert_eq!((merged.closed_at.is_some(), merged.merged_by.as_deref()), (true, Some("kite")));
    }

    #[test]
    fn a_remark_sits_on_one_side_of_the_diff() {
        let remark = |position: u32, original: u32| {
            let value = json!({ "id": 1, "user": null, "resolver": null, "path": "a.ts", "position": position, "original_position": original });
            serde_json::from_value::<Remark>(value).unwrap().into_remark()
        };
        assert_eq!(remark(12, 0).place, Some(("a.ts".into(), DiffSide::New, 12)));
        assert_eq!(remark(0, 9).place, Some(("a.ts".into(), DiffSide::Old, 9)));
        assert!(!remark(1, 0).resolved);
    }

    #[test]
    fn a_new_review_uses_the_field_names_of_gitea() {
        let remark = |side, line| crate::NewRemark { path: "a.ts".into(), side, line, body: "b".into() };
        let review = NewReview {
            event: Event::RequestChanges,
            body: "General".into(),
            commit: "a1".into(),
            remarks: vec![remark(DiffSide::New, 4), remark(DiffSide::Old, 9)],
        };
        assert_eq!(
            new_review(&review),
            json!({ "event": "REQUEST_CHANGES", "body": "General", "commit_id": "a1", "comments": [
                { "path": "a.ts", "body": "b", "old_position": 0, "new_position": 4 },
                { "path": "a.ts", "body": "b", "old_position": 9, "new_position": 0 },
            ] })
        );
    }

    #[test]
    fn the_refusal_of_a_second_pull_request_gives_the_number_of_the_first() {
        let message = "pull request already exists for these targets [id: 40, issue_id: 12, head_branch: topic]";
        assert_eq!(number_in_conflict(message), Some(12));
        assert_eq!(number_in_conflict("no change"), None);
    }

    #[test]
    fn a_commit_without_a_check_has_no_state() {
        let status = |value: Value| serde_json::from_value::<Status>(value).unwrap().into_checks();
        assert_eq!(status(json!({ "state": "pending", "statuses": null })).state, None);
        let one = json!({ "context": "ci", "status": "error", "description": "", "target_url": "" });
        let checks = status(json!({ "state": "failure", "statuses": [one] }));
        assert_eq!((checks.state, checks.all[0].state), (Some(CheckState::Failure), CheckState::Failure));
    }
}
