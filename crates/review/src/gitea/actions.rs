//! The logs of the jobs that Gitea Actions runs.

use super::{Gitea, json};
use crate::{Check, ForgeError, LogText, forge::Result, limits};
use futures_util::{StreamExt, stream};

/// A run of `pull_request_target` has the commit of the base, so it is among the last runs of this event.
const OTHER_EVENT: (&str, &str) = ("event", "pull_request_target");

/// The address of a job: `{forge}/{owner}/{name}/actions/runs/{run}/jobs/{job}`.
struct JobAt {
    run: String,
    url: String,
}

impl Gitea {
    /// Where the job of a check is on this forge. `None` for the check of another program.
    fn job_at(&self, slug: &str, check: &Check) -> Option<JobAt> {
        let start = format!("{}/{slug}/actions/runs/", self.base);
        let rest = check.url.get(start.len()..).filter(|_| check.url[..start.len()].eq_ignore_ascii_case(&start))?;
        let mut parts = rest.split(['/', '?', '#']);
        let (run, word, job) = (parts.next()?, parts.next()?, parts.next()?);
        let is_job = word == "jobs" && [run, job].iter().all(|id| id.bytes().all(|byte| byte.is_ascii_digit()));
        is_job.then(|| JobAt { run: run.into(), url: format!("/actions/runs/{run}/jobs/{job}") })
    }

    pub(super) async fn read_logs(&self, slug: &str, sha: &str, checks: &[Check]) -> Vec<Result<Option<LogText>>> {
        let places: Vec<Option<JobAt>> = checks.iter().map(|check| self.job_at(slug, check)).collect();
        let mut wanted: Vec<&str> = places.iter().flatten().map(|place| place.run.as_str()).collect();
        wanted.sort_unstable();
        wanted.dedup();
        let jobs = if wanted.is_empty() { Ok(Vec::new()) } else { self.jobs_of(slug, sha, &wanted).await };
        let ids: Vec<Result<Option<u64>>> = places
            .iter()
            .map(|place| {
                let Some(place) = place else { return Ok(None) };
                let job = jobs.as_ref().map_err(Clone::clone)?.iter().find(|job| job.html_url.ends_with(&place.url));
                job.map(|job| Some(job.id)).ok_or_else(|| missing("The forge does not have the job of this check."))
            })
            .collect();
        let read = |id: Result<Option<u64>>| async {
            match id? {
                Some(id) => self.log_of(slug, id).await.map(Some),
                None => Ok(None),
            }
        };
        let reads: Vec<_> = ids.into_iter().map(read).collect();
        stream::iter(reads).buffered(limits::PARALLEL).collect().await
    }

    async fn jobs_of(&self, slug: &str, sha: &str, wanted: &[&str]) -> Result<Vec<json::Job>> {
        let is_in = |runs: &[json::Run], number: &str| runs.iter().any(|run| run.is(number));
        let mut runs = self.runs(slug, ("head_sha", sha)).await?;
        if !wanted.iter().all(|number| is_in(&runs, number)) {
            runs.extend(self.runs(slug, OTHER_EVENT).await?);
        }
        let mut jobs = Vec::new();
        for run in runs.iter().filter(|run| wanted.iter().any(|number| run.is(number))) {
            let url = self.in_repo(slug, &["actions", "runs", &run.id.to_string(), "jobs"])?;
            let pages: Vec<json::Jobs> = self.http.until_the_end(url, self.page().await).await?;
            jobs.extend(pages.into_iter().flat_map(|page| page.jobs.unwrap_or_default()));
        }
        Ok(jobs)
    }

    async fn runs(&self, slug: &str, (filter, value): (&str, &str)) -> Result<Vec<json::Run>> {
        let mut url = self.in_repo(slug, &["actions", "runs"])?;
        url.query_pairs_mut().extend_pairs([(filter, value), ("limit", &limits::PAGE.to_string())]);
        let read = self.http.get(url).await.and_then(|answer| answer.json::<json::Runs>());
        let runs = read.map_err(|error| match error {
            ForgeError::NotFound => missing(
                "The forge does not give its runs. This needs Gitea 1.25 and a token that can read the repository.",
            ),
            error => error,
        })?;
        Ok(runs.workflow_runs.unwrap_or_default())
    }

    async fn log_of(&self, slug: &str, job: u64) -> Result<LogText> {
        let url = self.in_repo(slug, &["actions", "jobs", &job.to_string(), "logs"])?;
        let log = self.http.end_of(url, limits::LOG).await.map_err(|error| match error {
            ForgeError::NotFound => missing("The job did not start, or the forge deleted its log."),
            error => error,
        })?;
        Ok(LogText { text: without_colors(&log.text), ..log })
    }
}

fn missing(why: &str) -> ForgeError {
    ForgeError::Invalid(why.into())
}

/// The text without the codes that color it in a terminal.
fn without_colors(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("\u{1b}[") {
        out.push_str(&rest[..at]);
        let code = &rest[at + 2..];
        let end = code.find(|c: char| !matches!(c, '0'..='9' | ';' | '?')).unwrap_or(code.len());
        rest = &code[end..];
        rest = rest.strip_prefix(|c: char| c.is_ascii_alphabetic()).unwrap_or(rest);
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CheckState, token::Token};

    #[test]
    fn only_a_job_of_the_repository_on_this_forge_has_a_log() {
        let forge = Gitea::new("https://forge.test/git/", &Token::new("t")).unwrap();
        let run = |url: &str| {
            let check = Check { name: "ci".into(), state: CheckState::Failure, detail: String::new(), url: url.into() };
            forge.job_at("team/app", &check).map(|at| (at.run, at.url))
        };
        let found = Some(("12".to_string(), "/actions/runs/12/jobs/3".to_string()));
        assert_eq!(run("https://forge.test/git/Team/App/actions/runs/12/jobs/3"), found);
        assert_eq!(run("https://forge.test/git/team/app/actions/runs/12/jobs/3#step"), found);
        for other in [
            "",
            "https://ci.test/team/app/actions/runs/12/jobs/3",
            "https://forge.test/git/team/other/actions/runs/12/jobs/3",
            "https://forge.test/git/team/app/actions/runs/12",
            "https://forge.test/git/team/app/actions/runs/../jobs/3",
        ] {
            assert_eq!(run(other), None, "{other}");
        }
    }

    #[test]
    fn a_log_has_no_color_codes() {
        assert_eq!(without_colors("a \u{1b}[1;31mfailed\u{1b}[0m é \u{1b}[K\u{1b}["), "a failed é ");
    }
}
