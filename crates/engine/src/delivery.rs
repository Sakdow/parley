//! The end of a work: commit, push, pull request and the parent repository. The plan has no AI. The user reads it, changes
//! it and starts it.

mod risks;

use crate::{Engine, Shared, blocking, checkpoints, failed, forge, prompt::scope_of};
use core_logic::Fact;
use prompts::{Original, Values};
use protocol::*;
use review::{CheckState, NewPull};
use std::{
    collections::HashSet,
    path::PathBuf,
    time::{Duration, Instant},
};

/// A commit without a check after this time has no CI.
const NO_CHECK: Duration = Duration::from_secs(90);
const TURNS: u32 = 200;

struct Work {
    repo: Repo,
    /// Where Claude works. It can be a worktree.
    folder: PathBuf,
    status: RepoStatus,
    files: Vec<FileDiff>,
    /// The forge has the branch with commits of its own.
    waits: bool,
}

pub async fn plan(engine: &Shared, id: &ThreadId) -> Result<DeliveryPlan, Refusal> {
    let thread = engine.thread(id)?;
    let page = {
        let thread = thread.clone();
        engine.readers.with(move |reader| reader.thread_page(thread, None, TURNS))?
    };
    let (git, folders) = (engine.git.clone(), engine.folders(&thread));
    let work = blocking(move || {
        let read = |(repo, folder): (Repo, PathBuf)| {
            let git = git.repo(&folder);
            let (status, files) = (git.status()?, git.working_diff(None, None)?);
            let is_sent = files.is_empty() && status.ahead == 0 && status.branch != status.default_branch;
            Ok(Work { waits: is_sent && git.ahead_of_base()? > 0, status, files, repo, folder })
        };
        folders.into_iter().map(read).collect::<git::Result<Vec<_>>>().map_err(failed)
    });
    let touched = checkpoints::touched(engine, id, 0)?;
    let touched = touched.into_iter().map(|(repo, path)| (repo.base(), path)).collect();
    let work = work.await?;
    let proposed = work.iter().filter_map(|work| propose(engine, &thread, &page.turns, work, &touched).transpose());
    let mut repos: Vec<RepoDelivery> = proposed.collect::<Result<_, Refusal>>()?;
    let ran = |repo: &RepoId| engine.code.last_test(repo);
    let tested = repos.iter().filter_map(|plan| ran(&plan.repo)).chain(risks::last_test(&page.steps)).max();
    let mut risks: Vec<DeliveryRisk> =
        repos.iter().filter_map(|plan| risks::not_tested(&plan.repo, &page, ran(&plan.repo))).collect();
    for (work, plan) in work.iter().filter_map(|w| Some((w, repos.iter().find(|plan| plan.repo == w.repo.id)?))) {
        let chosen = plan.files.iter().map(String::as_str).collect();
        risks.extend(risks::secrets(&plan.repo, &work.files, &chosen));
    }
    let git = engine.git.clone();
    let bases: Vec<(Work, String)> = work
        .into_iter()
        .filter_map(|work| {
            let base =
                repos.iter().find(|plan| plan.repo == work.repo.id && (plan.push || plan.pull.is_some()))?.base.clone();
            Some((work, base))
        })
        .collect();
    let conflicts = blocking(move || {
        bases.iter().filter_map(|(work, base)| risks::conflict(&git.repo(&work.folder), work, base)).collect::<Vec<_>>()
    });
    risks.extend(conflicts.await);
    // A parent can point only to a commit that exists, so the submodules go first.
    repos.sort_by_key(|repo| engine.repo(&repo.repo).is_ok_and(|known| known.parent.is_none()));
    let follow = engine.state().settings.delivery.follow;
    Ok(DeliveryPlan { thread: thread.id, repos, follow, risks, tested })
}

/// `None` if nothing is to send in this repository.
fn propose(
    engine: &Engine,
    thread: &Thread,
    turns: &[Turn],
    work: &Work,
    touched: &HashSet<(RepoId, String)>,
) -> Result<Option<RepoDelivery>, Refusal> {
    let Work { repo, status, files, .. } = work;
    let mine: Vec<&FileDiff> =
        files.iter().filter(|file| touched.contains(&(repo.id.clone(), file.path.clone()))).collect();
    // Nobody else works in the own folder of a thread, so all that is there belongs to its work.
    let is_own = work.folder != repo.path;
    let chosen = if mine.is_empty() || is_own { files.iter().collect() } else { mine };
    // A push that stopped before its pull request leaves a branch that no pull request knows.
    let has_pull = || {
        let state = engine.state();
        let mut pulls = state.pulls.values().filter(|pull| repo.slug.as_ref() == Some(&pull.slug));
        pulls.any(|pull| status.branch.as_ref() == Some(&pull.head.branch))
    };
    if chosen.is_empty() && status.ahead == 0 && (!work.waits || has_pull()) {
        return Ok(None);
    }
    let mut paths: Vec<String> =
        chosen.iter().flat_map(|file| file.old_path.iter().chain([&file.path])).cloned().collect();
    paths.sort();
    paths.dedup();
    let moved = paths.iter().filter(|path| !chosen.iter().any(|file| file.path == **path)).count();
    let base = status.default_branch.clone().unwrap_or_else(|| "main".into());
    let branch = match status.branch.clone() {
        Some(branch) if branch != base => branch,
        _ => crate::repos::branch_name(engine, thread, repo)?,
    };
    let longest = engine.state().settings.delivery.title_chars as usize;
    let title = title(&thread.title, longest);
    let done = list(turns, ReportKind::Done);
    let facts = || Values::default().with("title", &title).with("repo", &repo.name).with("branch", &branch);
    let scope = scope_of(repo);
    let write = |original: &Original, values: &Values| engine.write(original, Some(&scope), values);
    let open = engine
        .state()
        .pulls
        .values()
        .find(|pull| {
            pull.state == PullState::Open
                && pull.head.branch == branch
                && repo.slug.as_deref() == Some(pull.slug.as_str())
        })
        .cloned();
    let push = open.is_some();
    let base = open.map_or(base, |pull| pull.base.branch);
    let forge = engine.state().settings.forge.has_token && repo.slug.is_some();
    let pull = if forge && !push {
        let body = facts().with("done", &done).with("not_done", list(last_told(turns), ReportKind::NotDone));
        Some(PullDraft { title: write(&prompts::PULL_TITLE, &facts())?, body: write(&prompts::PULL_BODY, &body)? })
    } else {
        None
    };
    let commit = match paths.is_empty() {
        true => None,
        false => Some(write(&prompts::COMMIT, &facts().with("done", &done))?),
    };
    let parent = repo.parent.clone().filter(|parent| engine.repo(parent).is_ok());
    Ok(Some(RepoDelivery { repo: repo.id.clone(), branch, base, commit, files: paths, moved, pull, push, parent }))
}

/// The first line, cut after a word.
fn title(text: &str, longest: usize) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    match line.char_indices().nth(longest) {
        Some((end, _)) => line[..end].rsplit_once(' ').map_or(&line[..end], |(words, _)| words).to_string(),
        None => line.to_string(),
    }
}

/// A later turn can do what an earlier one left, so only the last report says what is missing.
fn last_told(turns: &[Turn]) -> Option<&Turn> {
    turns.iter().rfind(|turn| !turn.report.is_empty())
}

/// What the reports of the turns say about one kind of work.
fn list<'a>(turns: impl IntoIterator<Item = &'a Turn>, kind: ReportKind) -> String {
    let items = turns.into_iter().flat_map(|turn| &turn.report).filter(|item| item.kind == kind && !item.settled);
    let lines = items.map(|item| {
        let detail = if item.detail.is_empty() { String::new() } else { format!(" : {}", item.detail) };
        format!("- {}{detail}", item.title)
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Runs the steps in the order that `core_logic` gave them. The first failure stops the delivery.
#[tracing::instrument(name = "delivery", skip_all)]
pub async fn run(engine: &Shared, id: DeliveryId, plan: DeliveryPlan) {
    let mut run = Run { engine, id, step: 0 };
    if let Err(stop) = run.all(plan).await {
        run.stopped(stop, String::new()).await;
    }
}

/// Why a step stopped, in words and as a code.
struct Stopped {
    reason: String,
    failure: DeliveryFailure,
}

impl From<Refusal> for Stopped {
    fn from(Refusal { code, detail }: Refusal) -> Self {
        Self { reason: detail.clone(), failure: DeliveryFailure::Other { code, detail } }
    }
}

impl From<git::Error> for Stopped {
    fn from(error: git::Error) -> Self {
        let reason = error.to_string();
        let failure = match error {
            git::Error::NoMessage => DeliveryFailure::NoMessage,
            git::Error::NothingToCommit => DeliveryFailure::NothingToCommit,
            git::Error::NoIdentity => DeliveryFailure::NoIdentity,
            git::Error::Busy { operation } => DeliveryFailure::Busy { operation: operation.into() },
            git::Error::Hook { hook, output } => DeliveryFailure::Hook { hook, output },
            git::Error::Rejected { output } => DeliveryFailure::Rejected { output },
            git::Error::Failed { output, .. } => DeliveryFailure::Git { output },
            _ => DeliveryFailure::Other { code: RefusalCode::Failed, detail: reason.clone() },
        };
        Self { reason, failure }
    }
}

struct Run<'a> {
    engine: &'a Shared,
    id: DeliveryId,
    step: u32,
}

impl Run<'_> {
    async fn tell(&self, state: DeliveryState, detail: String, failure: Option<DeliveryFailure>) {
        let fact = Fact::DeliveryMoved { delivery: self.id.clone(), step: self.step, state, detail, failure };
        let _ = self.engine.brain.told(fact).await;
    }

    async fn starts(&self) {
        self.tell(DeliveryState::Running, String::new(), None).await;
    }

    async fn stopped(&self, Stopped { reason, failure }: Stopped, detail: String) {
        self.tell(DeliveryState::Failed { reason }, detail, Some(failure)).await;
    }

    async fn done(&mut self, detail: String) {
        self.tell(DeliveryState::Done, detail, None).await;
        self.step += 1;
    }

    async fn all(&mut self, plan: DeliveryPlan) -> Result<(), Stopped> {
        let thread = self.engine.thread(&plan.thread)?;
        let folders = self.engine.folders(&thread);
        let engine = self.engine;
        let place = |id: &RepoId| match folders.iter().find(|(known, _)| known.id == *id) {
            Some(place) => Ok(place.clone()),
            None => engine.repo(id).map(|known| (known.clone(), known.path)),
        };
        for repo in plan.repos {
            let parent = repo.parent.as_ref().map(place).transpose()?;
            self.one(&place(&repo.repo)?, parent, repo, plan.follow).await?;
        }
        Ok(())
    }

    async fn one(
        &mut self,
        (known, folder): &(Repo, PathBuf),
        parent: Option<(Repo, PathBuf)>,
        plan: RepoDelivery,
        follow: bool,
    ) -> Result<(), Stopped> {
        let git = self.engine.git.repo(folder);
        if let Some(message) = plan.commit {
            self.starts().await;
            let (git, branch, files) = (git.clone(), plan.branch.clone(), plan.files);
            let commit = blocking(move || {
                on_branch(&git, &branch)?;
                git.commit(&files, &message)
            });
            self.done(commit.await?.chars().take(10).collect()).await;
        }
        let head = {
            let git = git.clone();
            blocking(move || git.head()).await?.unwrap_or_default()
        };
        let sends = plan.push || plan.pull.is_some();
        if sends {
            self.starts().await;
            let (git, branch) = (git.clone(), plan.branch.clone());
            let push = blocking(move || {
                on_branch(&git, &branch)?;
                git.push(&branch)
            });
            push.await?;
            if let (true, Some(words), Some(slug)) = (plan.push, &plan.pull, &known.slug) {
                forge::edit(self.engine, slug, &plan.branch, words).await?;
            }
            self.done(plan.branch.clone()).await;
        }
        if let Some(draft) = plan.pull.as_ref().filter(|_| !plan.push) {
            self.starts().await;
            let slug = known.slug.as_deref().ok_or_else(|| Stopped {
                reason: "the remote of this repository is not on the forge".into(),
                failure: DeliveryFailure::NotOnForge,
            })?;
            let (title, body) = (draft.title.clone(), draft.body.clone());
            let new = NewPull { title, body, head: plan.branch.clone(), base: plan.base.clone() };
            let pull = forge::open(self.engine, slug, &new).await?;
            self.done(pull.url).await;
        }
        if let Some((parent, folder)) = parent {
            self.starts().await;
            let path = known.path.strip_prefix(&parent.path).map_err(failed)?.display().to_string();
            let (git, module, head) = (self.engine.git.repo(folder), git.clone(), head.clone());
            let short: String = head.chars().take(10).collect();
            let values = Values::default().with("name", &known.name).with("commit", short);
            let message = self.engine.write(&prompts::SUBMODULE_COMMIT, Some(&scope_of(&parent)), &values)?;
            let commit = blocking(move || git.bump_submodule(&path, &module, &head, &message)).await?;
            self.done(commit.chars().take(10).collect()).await;
        }
        if follow
            && sends
            && let Some(slug) = known.slug.clone()
        {
            self.starts().await;
            let watch = Run { engine: self.engine, id: self.id.clone(), step: self.step };
            let (engine, id, step) = (watch.engine.clone(), watch.id, watch.step);
            tokio::spawn(async move {
                let run = Run { engine: &engine, id, step };
                match follow_checks(&engine, &slug, &head).await {
                    Ok(detail) => run.tell(DeliveryState::Done, detail, None).await,
                    Err((stop, url)) => run.stopped(stop, url).await,
                }
            });
            self.step += 1;
        }
        Ok(())
    }
}

/// The branch can exist: an earlier delivery of the same thread made it.
fn on_branch(git: &git::Repo, branch: &str) -> git::Result<()> {
    if git.status()?.branch.as_deref() == Some(branch) { Ok(()) } else { git.create_branch(branch) }
}

/// The number of checks. On a failure, the address of the check that failed comes with the reason.
async fn follow_checks(engine: &Shared, slug: &str, sha: &str) -> Result<String, (Stopped, String)> {
    let start = Instant::now();
    let settings = engine.state().settings.delivery.clone();
    let limit = Duration::from_secs(u64::from(settings.check_limit_mins) * 60);
    while start.elapsed() < limit {
        match forge::checks(engine, slug, sha).await {
            Ok(checks) => match checks.state {
                Some(CheckState::Failure) => {
                    let failed = checks.all.into_iter().find(|check| check.state == CheckState::Failure);
                    let (name, detail, url) =
                        failed.map(|check| (check.name, check.detail, check.url)).unwrap_or_default();
                    let reason = format!("{name} {detail}").trim().to_string();
                    return Err((Stopped { reason, failure: DeliveryFailure::CheckFailed { name, detail } }, url));
                }
                Some(CheckState::Pending) => {}
                None if start.elapsed() < NO_CHECK => {}
                None => return Ok("no_check".into()),
                Some(_) => return Ok(checks.all.len().to_string()),
            },
            Err(refusal) => tracing::debug!(%refusal, "the checks are not readable now"),
        }
        tokio::time::sleep(Duration::from_secs(settings.check_every_secs.into())).await;
    }
    let minutes = settings.check_limit_mins;
    let reason = format!("the checks did not end in {minutes} minutes");
    Err((Stopped { reason, failure: DeliveryFailure::ChecksLate { minutes } }, String::new()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;

    #[test]
    fn a_long_title_stops_at_a_word() {
        let title = title(&"word ".repeat(30), 72);
        assert!(title.len() <= 72 && title.ends_with("word"), "{title}");
    }

    #[test]
    fn the_body_says_what_is_done_and_what_is_not() {
        let thread = fixtures::thread("a");
        let item = |kind, title: &str| ReportItem::new(kind, title, "");
        let turn = |index, report| Turn { report, ..fixtures::turn(&format!("t{index}"), &thread, index) };
        let turns = [
            turn(0, vec![item(ReportKind::Done, "Search reads the whole text"), item(ReportKind::NotDone, "Pages")]),
            turn(
                1,
                vec![
                    item(ReportKind::Done, "Search counts the pages"),
                    item(ReportKind::NotDone, "Tests"),
                    ReportItem { settled: true, ..item(ReportKind::NotDone, "Seen before") },
                ],
            ),
            turn(2, Vec::new()),
        ];
        let body = |turns: &[Turn]| {
            let values = Values::default()
                .with("done", list(turns, ReportKind::Done))
                .with("not_done", list(last_told(turns), ReportKind::NotDone))
                .with("title", "")
                .with("repo", "")
                .with("branch", "");
            prompts::template::render(prompts::PULL_BODY.text, &values).unwrap()
        };
        let done = "- Search reads the whole text\n- Search counts the pages";
        assert_eq!(body(&turns), format!("{done}\n\nNot done yet\n\n- Tests"));
        assert_eq!(body(&[]), "");
    }
}
