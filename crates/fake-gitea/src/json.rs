use crate::{
    paging::{Query, page},
    spec::CheckSpec,
    state::{Asked, Pull, Remark, Review, ReviewState, Said, State, sha},
};
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub fn date(secs: i64) -> String {
    OffsetDateTime::from_unix_timestamp(secs).ok().and_then(|d| d.format(&Rfc3339).ok()).unwrap_or_default()
}

pub fn user(state: &State, login: &str) -> Value {
    let id = state.users.iter().position(|u| u == login).map_or(0, |i| i + 1);
    json!({
        "id": id,
        "login": login,
        "username": login,
        "full_name": "",
        "email": format!("{login}@noreply.localhost"),
        "avatar_url": "",
        "html_url": format!("{}/{login}", state.base_url),
        "is_admin": false,
    })
}

fn web(state: &State, pull: &Pull) -> String {
    format!("{}/{}/pulls/{}", state.base_url, pull.spec.slug, pull.spec.number)
}

fn labels(pull: &Pull) -> Vec<Value> {
    let label =
        |(i, name): (usize, &String)| json!({ "id": i + 1, "name": name, "color": "ee0701", "description": "" });
    pull.spec.labels.iter().enumerate().map(label).collect()
}

pub fn repository(slug: &str) -> Value {
    let (owner, name) = slug.split_once('/').unwrap_or(("", slug));
    json!({ "id": 1, "name": name, "owner": owner, "full_name": slug, "default_merge_style": "squash",
            "default_delete_branch_after_merge": true })
}

/// An item of the search. It has no branch and no commit.
pub fn issue(state: &State, pull: &Pull) -> Value {
    json!({
        "id": pull.id,
        "number": pull.spec.number,
        "title": pull.spec.title,
        "body": pull.spec.body,
        "user": user(state, &pull.spec.author),
        "labels": labels(pull),
        "state": if pull.closed { "closed" } else { "open" },
        "comments": pull.said.len(),
        "created_at": date(pull.created),
        "updated_at": date(pull.updated),
        "html_url": web(state, pull),
        "repository": repository(&pull.spec.slug),
        "pull_request": { "merged": pull.merged, "draft": pull.spec.draft, "html_url": web(state, pull), "merged_at": null },
    })
}

pub fn pull(state: &State, pull: &Pull) -> Value {
    let asked = pull.asked.iter().filter_map(|a| a.login.as_deref()).map(|l| user(state, l)).collect::<Vec<_>>();
    let teams = pull.asked.iter().filter(|a| a.login.is_none()).map(team).collect::<Vec<_>>();
    let web = web(state, pull);
    json!({
        "id": pull.id,
        "number": pull.spec.number,
        "title": pull.spec.title,
        "body": pull.spec.body,
        "user": user(state, &pull.spec.author),
        "labels": labels(pull),
        "state": if pull.closed { "closed" } else { "open" },
        "draft": pull.spec.draft,
        "merged": pull.merged,
        "mergeable": !pull.spec.conflict && !pull.spec.draft && !pull.closed,
        "additions": pull.size.added,
        "deletions": pull.size.removed,
        "changed_files": pull.size.files,
        "comments": pull.said.len(),
        "review_comments": pull.reviews.iter().map(|r| r.remarks.len()).sum::<usize>(),
        "requested_reviewers": asked,
        "requested_reviewers_teams": teams,
        "assignee": null,
        "assignees": null,
        "milestone": null,
        "merged_by": pull.merged.then(|| user(state, &pull.spec.author)),
        "merge_base": pull.merge_base,
        "base": { "label": pull.spec.base, "ref": pull.spec.base, "sha": pull.base_sha, "repo_id": 1, "repo": repository(&pull.spec.slug) },
        "head": { "label": pull.spec.head, "ref": pull.spec.head, "sha": pull.head_sha, "repo_id": 1, "repo": repository(pull.spec.fork.as_ref().unwrap_or(&pull.spec.slug)) },
        "html_url": web,
        "diff_url": format!("{web}.diff"),
        "created_at": date(pull.created),
        "updated_at": date(pull.updated),
        "closed_at": pull.closed.then(|| date(pull.updated)),
        "merged_at": pull.merged.then(|| date(pull.updated)),
    })
}

pub fn commit(pull: &Pull, number: u32) -> Value {
    let by = json!({ "name": pull.spec.author, "email": "", "date": date(pull.created) });
    json!({
        "sha": sha(&number.to_string()),
        "commit": { "message": format!("feat: part {number}\n\nWhy part {number}.\n"), "author": by, "committer": by },
    })
}

fn team(asked: &Asked) -> Value {
    json!({ "id": asked.id, "name": "reviewers", "permission": "write" })
}

pub fn review(state: &State, pull: &Pull, review: &Review) -> Value {
    json!({
        "id": review.id,
        "user": user(state, &review.author),
        "team": null,
        "state": review.state.word(),
        "body": review.body,
        "commit_id": review.commit,
        "stale": review.commit != pull.head_sha,
        "official": false,
        "dismissed": review.dismissed,
        "comments_count": review.remarks.len(),
        "submitted_at": date(review.at),
        "updated_at": date(review.at),
        "html_url": format!("{}#issuecomment-{}", web(state, pull), review.id),
        "pull_request_url": web(state, pull),
    })
}

/// The reviews of a pull request and its open requests of review, in the order of their ids.
pub fn reviews(state: &State, pull: &Pull, reader: &str) -> Vec<Value> {
    let visible = |r: &&Review| r.state != ReviewState::Pending || r.author == reader;
    let mut all: Vec<(u64, Value)> =
        pull.reviews.iter().filter(visible).map(|r| (r.id, review(state, pull, r))).collect();
    all.extend(pull.asked.iter().map(|a| {
        let reviewer = a.login.as_deref().map(|l| user(state, l));
        let request = json!({
            "id": a.id,
            "user": reviewer,
            "team": a.login.is_none().then(|| team(a)),
            "state": "REQUEST_REVIEW",
            "body": "",
            "commit_id": "",
            "dismissed": false,
            "comments_count": 0,
            "submitted_at": date(a.at),
            "updated_at": date(a.at),
            "html_url": "",
        });
        (a.id, request)
    }));
    all.sort_by_key(|(id, _)| *id);
    all.into_iter().map(|(_, value)| value).collect()
}

pub fn remark(state: &State, pull: &Pull, review: &Review, remark: &Remark) -> Value {
    json!({
        "id": remark.id,
        "body": remark.body,
        "user": user(state, &remark.author),
        "resolver": remark.resolver.as_deref().map(|l| user(state, l)),
        "pull_request_review_id": review.id,
        "path": remark.path,
        "commit_id": remark.commit,
        "original_commit_id": "",
        "diff_hunk": remark.hunk,
        "position": if remark.line > 0 { remark.line } else { 0 },
        "original_position": if remark.line < 0 { -remark.line } else { 0 },
        "created_at": date(remark.at),
        "updated_at": date(remark.changed),
        "html_url": format!("{}#issuecomment-{}", web(state, pull), remark.id),
    })
}

pub fn said(state: &State, pull: &Pull, said: &Said) -> Value {
    let asset = |(index, asset): (usize, &crate::state::Asset)| {
        json!({ "id": index + 1, "name": asset.name, "size": asset.bytes.len(), "download_count": 0, "uuid": asset.uuid,
                "browser_download_url": format!("{}/attachments/{}", state.base_url, asset.uuid) })
    };
    json!({
        "assets": said.assets.iter().enumerate().map(asset).collect::<Vec<_>>(),
        "id": said.id,
        "body": said.body,
        "user": user(state, &said.author),
        "created_at": date(said.at),
        "updated_at": date(said.changed),
        "html_url": format!("{}#issuecomment-{}", web(state, pull), said.id),
    })
}

/// The page of a job, from the root of the site: Gitea gives no host here.
fn job_page(pull: &Pull, index: usize) -> String {
    format!("/{}/actions/runs/{}/jobs/{index}", pull.spec.slug, pull.run())
}

/// The jobs of the pull request, each one with its place among all the checks.
pub fn jobs(pull: &Pull) -> impl Iterator<Item = (usize, &CheckSpec)> {
    pull.spec.checks.iter().enumerate().filter(|(_, check)| check.job.is_some())
}

pub fn run(state: &State, pull: &Pull) -> Value {
    let on_base = jobs(pull).any(|(_, check)| check.job.as_ref().is_some_and(|job| job.on_base));
    json!({
        "id": pull.run() + 5_000,
        "run_number": pull.run(),
        "head_sha": if on_base { &pull.base_sha } else { &pull.head_sha },
        "event": if on_base { "pull_request_target" } else { "pull_request" },
        "html_url": format!("{}/{}/actions/runs/{}", state.base_url, pull.spec.slug, pull.run()),
    })
}

pub fn job(state: &State, pull: &Pull, index: usize, check: &CheckSpec) -> Value {
    json!({
        "id": pull.run() * 1_000 + index as u64,
        "run_id": pull.run() + 5_000,
        "name": check.name,
        "conclusion": check.state,
        "html_url": format!("{}{}", state.base_url, job_page(pull, index)),
    })
}

/// One page of the checks. Its state counts the checks of the page only.
pub fn checks(pull: Option<&Pull>, query: &Query) -> Value {
    let all = pull.map(|p| p.spec.checks.as_slice()).unwrap_or_default();
    let checks = page(all.iter().enumerate().collect(), query, 30).items;
    let has = |words: &[&str]| checks.iter().any(|(_, check)| words.contains(&check.state.as_str()));
    let state = match () {
        () if checks.is_empty() => "",
        () if has(&["failure", "error"]) => "failure",
        () if has(&["pending"]) => "pending",
        () => "success",
    };
    let statuses: Vec<_> = checks
        .iter()
        .map(|(i, check)| {
            let url = match pull.filter(|_| check.job.is_some()) {
                Some(pull) => job_page(pull, *i),
                None => check.url.clone(),
            };
            json!({ "id": i + 1, "context": check.name, "status": check.state, "description": check.detail,
                    "target_url": url })
        })
        .collect();
    json!({ "state": state, "total_count": all.len().min(1), "statuses": statuses })
}
