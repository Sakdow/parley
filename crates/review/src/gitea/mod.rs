mod actions;
mod http;
mod json;

use crate::{
    Check, Checks, Commit, Commits, FileBytes, Forge, ForgeError, List, Listed, LogText, NewPull, NewReview, Opened,
    PullAt, RemoteRemark, RemoteReview, forge::Result, limits, link, parse_diff, token::Token,
};
use async_trait::async_trait;
use http::Http;
use protocol::{FileDiff, Pull, PullState, Timestamp};
use reqwest::Url;
use std::time::Duration;
use tokio::sync::OnceCell;

/// The API of Gitea 1.25.
pub struct Gitea {
    base: String,
    http: Http,
    me: OnceCell<String>,
    /// The largest page of the server. `None` when it does not say it.
    page: OnceCell<Option<usize>>,
}

impl std::fmt::Debug for Gitea {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gitea").finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Timeouts {
    pub connect: Duration,
    pub read: Duration,
    pub write: Duration,
    /// The pauses before the second and the third try of a read.
    pub retries: [Duration; 2],
    /// The three tries together.
    pub total: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: limits::CONNECT,
            read: limits::READ,
            write: limits::WRITE,
            retries: limits::RETRIES,
            total: limits::TOTAL,
        }
    }
}

impl Gitea {
    pub fn new(base: &str, token: &Token) -> Result<Self> {
        Self::with_timeouts(base, token, Timeouts::default())
    }

    pub fn with_timeouts(base: &str, token: &Token, timeouts: Timeouts) -> Result<Self> {
        let base = link::trimmed(&link::parse_base(base)?);
        Ok(Self { http: Http::new(token, timeouts)?, base, me: OnceCell::new(), page: OnceCell::new() })
    }

    fn api(&self, parts: &[&str]) -> Result<Url> {
        let mut url = link::parse_base(&self.base)?;
        url.path_segments_mut()
            .map_err(|()| ForgeError::Invalid("The address of the forge is not complete.".into()))?
            .pop_if_empty()
            .extend(["api", "v1"])
            .extend(parts);
        Ok(url)
    }

    fn in_repo(&self, slug: &str, parts: &[&str]) -> Result<Url> {
        let wrong = || ForgeError::Invalid(format!("{slug} is not the name of a repository. Use owner/name."));
        let (owner, name) = slug.split_once('/').ok_or_else(wrong)?;
        self.api(&[&["repos", owner, name], parts].concat())
    }

    fn on_pull(&self, at: &PullAt, parts: &[&str]) -> Result<Url> {
        self.in_repo(&at.slug, &[&["pulls", &at.number.to_string()], parts].concat())
    }

    async fn page(&self) -> Option<usize> {
        let read = || async {
            let limits = self.http.get(self.api(&["settings", "api"])?).await?.json::<json::Limits>()?;
            Ok::<_, ForgeError>(limits.max_response_items)
        };
        *self.page.get_or_init(|| async { read().await.ok().flatten().filter(|items| *items > 0) }).await
    }

    fn commits_of(&self, at: &PullAt) -> Result<Url> {
        let mut url = self.on_pull(at, &["commits"])?;
        url.query_pairs_mut().extend_pairs([("files", "false"), ("verification", "false")]);
        Ok(url)
    }

    fn pull_from(&self, remote: json::Pull, slug: &str, me: &str, commits: u32) -> Result<Pull> {
        remote.into_pull(&self.base, slug, me, commits)
    }

    /// Gitea counts the commits only here. It fails on a pull request whose branch is broken, and the rest stays true.
    async fn count_commits(&self, at: &PullAt) -> Result<u32> {
        let mut url = self.commits_of(at)?;
        url.query_pairs_mut().append_pair("limit", "1");
        match self.http.get(url).await {
            Ok(answer) => Ok(answer.total().unwrap_or(0) as u32),
            Err(ForgeError::Broken(_) | ForgeError::NotFound) => Ok(0),
            Err(error) => Err(error),
        }
    }

    /// The open pull request that made Gitea refuse a new one. The refusal gives its number. The search by branches is
    /// for a lost answer, and it can return an old closed pull request.
    async fn between(&self, slug: &str, new: &NewPull, error: &ForgeError) -> Result<Option<Pull>> {
        let number = match error {
            ForgeError::Refused(message) => json::number_in_conflict(message),
            _ => None,
        };
        let url = match number {
            Some(number) => self.on_pull(&PullAt::new(slug, number), &[])?,
            None => self.in_repo(slug, &["pulls", &new.base, &new.head])?,
        };
        let remote: json::Pull = match self.http.get(url).await {
            Ok(answer) => answer.json()?,
            Err(ForgeError::NotFound) => return Ok(None),
            Err(error) => return Err(error),
        };
        let pull = self.pull_from(remote, slug, &self.me().await?, 0)?;
        let same = pull.state == PullState::Open && pull.head.branch == new.head && pull.base.branch == new.base;
        Ok(same.then_some(pull))
    }
}

#[async_trait]
impl Forge for Gitea {
    fn base(&self) -> &str {
        &self.base
    }

    async fn me(&self) -> Result<String> {
        let read = || async { Ok(self.http.get(self.api(&["user"])?).await?.json::<json::User>()?.login) };
        self.me.get_or_try_init(read).await.cloned()
    }

    #[tracing::instrument(skip_all, fields(?list))]
    async fn search(&self, list: List) -> Result<Vec<Listed>> {
        let mut url = self.api(&["repos", "issues", "search"])?;
        let filter = match list {
            List::Requested => "review_requested",
            List::Mine => "created",
        };
        url.query_pairs_mut().extend_pairs([("type", "pulls"), ("state", "open"), (filter, "true")]);
        self.http.pages::<json::Issue>(url).await?.into_iter().map(json::Issue::into_listed).collect()
    }

    #[tracing::instrument(skip_all, fields(number = at.number))]
    async fn pull(&self, at: &PullAt) -> Result<Pull> {
        let (me, answer, commits) =
            tokio::try_join!(self.me(), self.http.get(self.on_pull(at, &[])?), self.count_commits(at))?;
        let pull = self.pull_from(answer.json()?, &at.slug, &me, commits)?;
        Ok(json::not_sure_yet(pull, answer.at().unwrap_or_else(Timestamp::now)))
    }

    #[tracing::instrument(skip_all, fields(number = at.number))]
    async fn diff(&self, at: &PullAt) -> Result<Vec<FileDiff>> {
        let url = self.in_repo(&at.slug, &["pulls", &format!("{}.diff", at.number)])?;
        Ok(parse_diff(&self.http.get(url).await?.text()))
    }

    #[tracing::instrument(skip_all, fields(number = at.number))]
    async fn commits(&self, at: &PullAt, max: usize) -> Result<Commits> {
        let all = self.http.pages::<json::Commit>(self.commits_of(at)?).await?;
        let count = all.len();
        // Gitea gives the newest first.
        let mut list: Vec<Commit> = all.into_iter().take(max).map(json::Commit::into_commit).collect();
        list.reverse();
        Ok(Commits { list, count })
    }

    #[tracing::instrument(skip_all, fields(number = at.number))]
    async fn reviews(&self, at: &PullAt) -> Result<Vec<RemoteReview>> {
        let reviews = self.http.pages::<json::Review>(self.on_pull(at, &["reviews"])?).await?;
        Ok(reviews.into_iter().map(|review| review.into_review(&self.base)).collect())
    }

    async fn review_remarks(&self, at: &PullAt, review: u64) -> Result<Vec<RemoteRemark>> {
        let url = self.on_pull(at, &["reviews", &review.to_string(), "comments"])?;
        let remarks: Vec<json::Remark> = self.http.get(url).await?.json()?;
        Ok(remarks.into_iter().map(|remark| remark.into_remark(&self.base)).collect())
    }

    async fn conversation(&self, at: &PullAt) -> Result<Vec<RemoteRemark>> {
        let url = self.in_repo(&at.slug, &["issues", &at.number.to_string(), "comments"])?;
        let remarks: Vec<json::Remark> = self.http.get(url).await?.json()?;
        Ok(remarks.into_iter().map(|remark| remark.into_remark(&self.base)).collect())
    }

    #[tracing::instrument(skip_all, fields(number = at.number))]
    async fn comment(&self, at: &PullAt, body: &str) -> Result<RemoteRemark> {
        let url = self.in_repo(&at.slug, &["issues", &at.number.to_string(), "comments"])?;
        let answer = self.http.post(url, &serde_json::json!({ "body": body })).await?;
        let remark: json::Remark = answer.json().map_err(|e| ForgeError::Unsure(e.to_string()))?;
        Ok(remark.into_remark(&self.base))
    }

    #[tracing::instrument(skip_all, fields(number = at.number, remarks = review.remarks.len()))]
    async fn submit(&self, at: &PullAt, review: &NewReview) -> Result<RemoteReview> {
        let answer = self.http.post(self.on_pull(at, &["reviews"])?, &json::new_review(review)).await?;
        let review: json::Review = answer.json().map_err(|e| ForgeError::Unsure(e.to_string()))?;
        Ok(review.into_review(&self.base))
    }

    async fn delete_review(&self, at: &PullAt, review: u64) -> Result<()> {
        self.http.delete(self.on_pull(at, &["reviews", &review.to_string()])?).await
    }

    #[tracing::instrument(skip_all)]
    async fn open(&self, slug: &str, new: &NewPull) -> Result<Opened> {
        let error = match self.http.post(self.in_repo(slug, &["pulls"])?, &json::new_pull(new)).await {
            Ok(answer) => {
                let pull = self.pull_from(answer.json()?, slug, &self.me().await?, 0)?;
                return Ok(Opened { pull, existed: false });
            }
            Err(error @ (ForgeError::Refused(_) | ForgeError::Unsure(_) | ForgeError::Broken(_))) => error,
            Err(error) => return Err(error),
        };
        let existed = matches!(error, ForgeError::Refused(_));
        let found = self.between(slug, new, &error).await.ok().flatten();
        found.map(|pull| Opened { pull, existed }).ok_or(error)
    }

    #[tracing::instrument(skip_all)]
    async fn checks(&self, slug: &str, sha: &str) -> Result<Checks> {
        let url = self.in_repo(slug, &["commits", sha, "status"])?;
        // The header with the number of items is wrong here: it counts the statuses of the first check only.
        let pages = self.http.until_the_end::<json::Status>(url, self.page().await).await?;
        Ok(json::checks(pages, &self.base))
    }

    #[tracing::instrument(skip_all, fields(checks = checks.len()))]
    async fn logs(&self, slug: &str, sha: &str, checks: &[Check]) -> Vec<Result<Option<LogText>>> {
        self.read_logs(slug, sha, checks).await
    }

    #[tracing::instrument(skip_all)]
    async fn file(&self, id: &str) -> Result<FileBytes> {
        let mut url = link::parse_base(&self.base)?;
        url.path_segments_mut()
            .map_err(|()| ForgeError::Invalid("The address of the forge is not complete.".into()))?
            .pop_if_empty()
            .extend(["attachments", id]);
        self.http.file(url, limits::FILE).await
    }

    #[tracing::instrument(skip_all, fields(number = at.number))]
    async fn merge(&self, at: &PullAt, head: &str) -> Result<()> {
        let repo: json::MergeStyle = self.http.get(self.in_repo(&at.slug, &[])?).await?.json()?;
        self.http.post(self.on_pull(at, &["merge"])?, &repo.merge_of(head)).await.map(drop)
    }

    #[tracing::instrument(skip_all, fields(number = at.number))]
    async fn close(&self, at: &PullAt) -> Result<()> {
        self.http.patch(self.on_pull(at, &[])?, &serde_json::json!({ "state": "closed" })).await.map(drop)
    }

    #[tracing::instrument(skip_all, fields(number = at.number))]
    async fn edit(&self, at: &PullAt, title: &str, body: &str) -> Result<()> {
        let words = serde_json::json!({ "title": title, "body": body });
        self.http.patch(self.on_pull(at, &[])?, &words).await.map(drop)
    }

    #[tracing::instrument(skip_all, fields(number = at.number))]
    async fn ask(&self, at: &PullAt, login: &str) -> Result<()> {
        let asked = serde_json::json!({ "reviewers": [login] });
        self.http.post(self.on_pull(at, &["requested_reviewers"])?, &asked).await.map(drop)
    }
}
