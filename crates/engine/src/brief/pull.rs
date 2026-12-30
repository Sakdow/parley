//! A pull request for Claude: all that the forge and the clone know about it.

use super::{Brief, Moment, Unread, reads, ticket};
use crate::{Shared, blocking, failed, files::replace, forge};
use protocol::*;
use review::{
    Commit, Commits, Discussion, OnDisk,
    news::Mark,
    pass::{self, Folder, Known, Place},
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// The commits whose message goes to Claude. The text counts the others.
const COMMITS: usize = 100;

/// A pull request as the app read it now.
struct Read {
    pull: Pull,
    files: Option<Arc<Vec<FileDiff>>>,
    commits: Option<Commits>,
    map: Option<ArchMap>,
    discussion: Option<Discussion>,
    tickets: Vec<String>,
    dates: Vec<(String, Timestamp)>,
    points: Vec<ReviewMessage>,
    clone: Option<Repo>,
    /// The current folder of the conversation is on the head commit.
    here: bool,
    /// The whole diff, for a computer without a clone.
    patch: Option<PathBuf>,
    submodules: Vec<String>,
    disk: Option<OnDisk>,
    unread: Unread,
}

impl Read {
    /// `knows` is the head commit that the conversation read. It then needs only what can be new, not the parts that
    /// come from the commits.
    async fn new(
        engine: &Shared,
        thread: &Thread,
        id: &PullId,
        moment: &Moment,
        knows: Option<&str>,
    ) -> Result<Self, Refusal> {
        let read = Self::once(engine, thread, id, moment, knows).await?;
        if engine.pull(id)?.head.sha == read.pull.head.sha {
            return Ok(read);
        }
        // A poll brought a new commit in the middle, so the parts can be of two commits.
        Self::once(engine, thread, id, moment, knows).await
    }

    async fn once(
        engine: &Shared,
        thread: &Thread,
        id: &PullId,
        moment: &Moment,
        knows: Option<&str>,
    ) -> Result<Self, Refusal> {
        let mut unread = Unread::default();
        let old = moment.old.as_ref();
        if let Some(refusal) = old {
            let part = "The state of now. The facts, the people and the checks are the last ones that the app read";
            unread.add(part, refusal);
        }
        let clone = "The clone on this computer, with the map of the change";
        let clone = unread.keep(clone, forge::have_commits(engine, id).await).map(|(_, repo)| repo);
        let pull = engine.pull(id)?;
        let here = is_here(engine, thread, &pull.head.sha).await;
        if let Some(refusal) = moment.no_folder.as_ref().filter(|_| !here) {
            unread.add("The files of the pull request in the current folder", refusal);
        }
        let discussion = async {
            match old.filter(|refusal| refusal.code == RefusalCode::Offline) {
                // A forge that did not answer a moment ago costs the time of all its tries one more time.
                Some(refusal) => Err(refusal.clone()),
                None => moment.soon(forge::everything(engine, &pull)).await,
            }
        };
        let is_whole = knows.is_none();
        let files = async {
            let needs = is_whole || clone.is_none() && knows != Some(&pull.head.sha);
            if needs { forge::diff(engine, id).await.map(Some) } else { Ok(None) }
        };
        let path = clone.as_ref().filter(|_| is_whole).map(|repo| repo.path.clone());
        let (files, discussion, commits) = tokio::join!(files, discussion, async {
            if is_whole { commits(engine, &pull, path.clone()).await } else { Ok(Commits::default()) }
        });
        let files = unread.keep("The diff", files).flatten();
        let discussion = unread.keep("The comments and the reviews", discussion);
        let commits = unread.keep("The commits", commits).filter(|_| is_whole);
        let map = match path {
            Some(_) => unread.keep("The map of the change", forge::map(engine, id).await),
            None => None,
        };
        let (mut tickets, mut dates) = (Vec::new(), Vec::new());
        if is_whole {
            let mut named = vec![
                (ticket::Named::Title, pull.title.clone()),
                (ticket::Named::Branch, pull.head.branch.clone()),
                (ticket::Named::Description, pull.body.clone()),
            ];
            let messages = commits.iter().flat_map(|commits| &commits.list).map(|commit| commit.message.clone());
            named.extend(messages.map(|message| (ticket::Named::Commit, message)));
            for ticket::Linked { key, at, text } in ticket::linked(engine, &thread.id, &named, &mut unread).await {
                tickets.push(text);
                dates.push((key, at));
            }
        }
        let mut submodules = Vec::new();
        if let Some(repo) = clone.as_ref().filter(|_| is_whole && here) {
            let read = submodules_of(engine, &repo.path, &pull.head.sha).await;
            submodules = unread.keep("The submodules", read).unwrap_or_default();
        }
        let disk = match old.filter(|refusal| refusal.code == RefusalCode::Offline) {
            Some(_) => None,
            None => moment.soon(on_disk(engine, thread, &pull, discussion.as_ref())).await.ok(),
        };
        let mut patch = None;
        if let Some(files) = files.as_deref().filter(|_| clone.is_none()) {
            patch = unread.keep("The file with the whole diff", write_patch(engine, thread, &pull, files).await);
        }
        let mut points: Vec<ReviewMessage> =
            engine.state().messages.values().filter(|message| message.pull == *id).cloned().collect();
        points.sort_by(|a, b| (&a.anchor.path, a.anchor.line, a.at).cmp(&(&b.anchor.path, b.anchor.line, b.at)));
        Ok(Self {
            pull,
            files,
            commits,
            map,
            discussion,
            tickets,
            dates,
            points,
            clone,
            here,
            patch,
            submodules,
            disk,
            unread,
        })
    }

    fn known<'a>(&'a self, before: Option<&'a str>) -> Known<'a> {
        let place = match (&self.clone, &self.patch) {
            _ if self.here => Place::Here,
            (Some(clone), _) => Place::Clone(&clone.path),
            (None, Some(patch)) => Place::Patch(patch),
            (None, None) => Place::Nowhere,
        };
        Known {
            pull: &self.pull,
            files: self.files.as_deref().map(Vec::as_slice),
            commits: self.commits.as_ref(),
            map: self.map.as_ref(),
            discussion: self.discussion.as_ref(),
            tickets: &self.tickets,
            dates: &self.dates,
            points: &self.points,
            before: before.filter(|before| *before != self.pull.head.sha),
            place,
            submodules: &self.submodules,
            disk: self.disk.as_ref(),
            unread: &self.unread.0,
        }
    }
}

/// Whether the folder of a review is on the commit. It can stay on an old one, for example when Git refuses to move it.
async fn is_here(engine: &Shared, thread: &Thread, head: &str) -> bool {
    let Some(cwd) = thread.cwd.clone().filter(|_| thread.reviewed().is_some()) else { return false };
    let git = engine.git.clone();
    let at = blocking(move || git.repo(cwd).head()).await;
    at.ok().flatten().as_deref() == Some(head)
}

async fn on_disk(
    engine: &Shared,
    thread: &Thread,
    pull: &Pull,
    discussion: Option<&Discussion>,
) -> Result<OnDisk, Refusal> {
    Ok(forge::on_disk(engine, &thread.id, pull, discussion).await)
}

/// Without a clone, they come from the forge.
async fn commits(engine: &Shared, pull: &Pull, clone: Option<PathBuf>) -> Result<Commits, Refusal> {
    let Some(clone) = clone else { return forge::commits(engine, pull, COMMITS).await };
    let (git, base, head) = (engine.git.clone(), pull.base.sha.clone(), pull.head.sha.clone());
    let read = blocking(move || git.repo(clone).commits_between(&base, &head, COMMITS)).await;
    let (list, count) = read.map_err(failed)?;
    let list = list.into_iter().map(|commit| Commit {
        sha: commit.sha,
        author: commit.author,
        at: Timestamp::from_secs(commit.at),
        message: commit.message,
    });
    Ok(Commits { list: list.collect(), count })
}

/// A worktree has no file of its submodules. The clone of the user can have them, at any commit.
async fn submodules_of(engine: &Shared, clone: &Path, head: &str) -> Result<Vec<String>, Refusal> {
    let (git, clone, head) = (engine.git.clone(), clone.to_path_buf(), head.to_string());
    let read = blocking(move || {
        let line = |(path, commit): (String, String)| {
            let folder = clone.join(&path);
            let has = git.repo(&folder).has_commit(&commit).unwrap_or(false);
            let place = match has {
                true => format!("Read a file of it with `git -C {} show {commit}:<file>`.", folder.display()),
                false => "Its files are not on this computer.".into(),
            };
            format!("- `{path}` at the commit {commit}. {place}")
        };
        Ok::<_, git::Error>(git.repo(&clone).submodules(&head)?.into_iter().map(line).collect())
    });
    read.await.map_err(failed)
}

async fn write_patch(engine: &Shared, thread: &Thread, pull: &Pull, files: &[FileDiff]) -> Result<PathBuf, Refusal> {
    let head = pull.head.sha.get(..12).unwrap_or(&pull.head.sha);
    let folder = reads::attached(engine, &thread.id);
    let path = folder.join(format!("{}-{}-{head}.diff", pull.slug.replace('/', "-"), pull.number));
    let (text, file) = (pass::patch(files), path.clone());
    let written = blocking(move || {
        std::fs::create_dir_all(&folder)?;
        replace(&file, text.as_bytes())
    });
    written.await.map_err(failed)?;
    Ok(path)
}

fn last(engine: &Shared, thread: &Thread, before: u32, moment: &Moment) -> Option<Mark> {
    reads::last(engine, thread, before, moment).and_then(|read| serde_json::from_str(&read).ok())
}

fn stored(mark: &Mark) -> Result<Option<String>, Refusal> {
    serde_json::to_string(mark).map(Some).map_err(failed)
}

/// The message that starts a pass.
pub async fn pass(engine: &Shared, thread: &Thread, turn: &Turn, moment: &Moment) -> Result<Brief, Refusal> {
    let Origin::Review { pull: id } = &turn.origin else { return Ok(Brief::default()) };
    let read = Read::new(engine, thread, id, moment, None).await?;
    let copy = match &read.clone {
        Some(repo) => forge::copy(engine, &read.pull, repo).await,
        None => Err(Refusal::new(RefusalCode::NoClone, "no clone")),
    };
    let copy = copy.inspect_err(|refusal| tracing::info!(%refusal, "a pass starts without a copy")).ok();
    let is_new = moment.recap || thread.session.is_none();
    let mark = if is_new { None } else { last(engine, thread, turn.index, moment) };
    let known = read.known(mark.as_ref().map(|mark| mark.head.as_str()));
    let (repos, settings) = {
        let state = engine.state();
        let repos = read.pull.review.repos.iter().filter_map(|repo| state.repos.get(repo)).cloned();
        (repos.collect::<Vec<Repo>>(), state.settings.review.clone())
    };
    let slug = Some(read.pull.slug.as_str());
    let about = engine.write(&prompts::PULL, slug, &pass::about(&known))?;
    let since = mark.as_ref().map(|mark| mark.since(&known)).unwrap_or_default();
    let values = pass::values(&known, &about, &repos, copy.as_deref(), &settings).with("since", since);
    let text = engine.write(&prompts::REVIEW, slug, &values)?;
    Ok(Brief { text, read: stored(&mark.clone().unwrap_or_default().then(&known))? })
}

/// What goes before a message of the user in the conversation of a review: the whole pull request the first time, then
/// what changed.
pub(super) async fn before(
    engine: &Shared,
    thread: &Thread,
    (id, turn): (&PullId, &Turn),
    fresh: bool,
    moment: &Moment,
) -> Result<Brief, Refusal> {
    let mark = if fresh { None } else { last(engine, thread, turn.index, moment) };
    let mut read = Read::new(engine, thread, id, moment, mark.as_ref().map(|mark| mark.head.as_str())).await?;
    if let Some(mark) = &mark {
        read.dates = ticket::dates(engine, mark.tickets(), moment, &mut read.unread).await;
    }
    let known = read.known(None);
    let slug = Some(read.pull.slug.as_str());
    let values = match &mark {
        None => {
            let about = engine.write(&prompts::PULL, slug, &pass::about(&known))?;
            Some(pass::talk(&known, &about, None))
        }
        Some(mark) => mark.news(&known).map(|news| pass::talk(&known, "", Some(news))),
    };
    let text = values.map(|values| engine.write(&prompts::REVIEW_TALK, slug, &values)).transpose()?;
    Ok(Brief { text: text.unwrap_or_default(), read: stored(&mark.unwrap_or_default().then(&known))? })
}

/// Where the code of an open pull request is for a conversation that changes it. Empty for another one.
pub async fn place(engine: &Shared, thread: &Thread, pull: &Pull) -> Result<String, Refusal> {
    if pull.state != PullState::Open {
        return Ok(String::new());
    }
    let (repo, why) = match forge::have_commits(engine, &pull.id).await {
        Ok((_, repo)) => (Some(repo.id), String::new()),
        Err(refusal) => {
            tracing::info!(%refusal, "a correction starts without the commits");
            (pull.repo.clone(), refusal.detail.trim_end_matches('.').to_string() + ".")
        }
    };
    let pull = engine.pull(&pull.id)?;
    let folder = engine.folders(thread).into_iter().find(|(known, _)| Some(&known.id) == repo.as_ref());
    let values = match folder {
        None => pass::place(&pull, None),
        Some((_, path)) => {
            let (git, head, own) = (engine.git.clone(), pull.head.sha.clone(), pull.head.branch.clone());
            let is_base = own == pull.base.branch;
            let folder = blocking(move || {
                let repo = git.repo(&path);
                let commit = repo.head().ok().flatten();
                let branch = repo.status().ok().and_then(|status| status.branch);
                let apart = branch.as_ref() != Some(&own);
                let on = match (branch, commit) {
                    (Some(branch), _) => format!("the branch `{branch}`"),
                    (None, Some(commit)) => format!("the commit {commit}, without a branch"),
                    (None, None) => "no commit".into(),
                };
                let has = repo.merge_base(&head, "HEAD").ok().flatten().is_some_and(|base| base == head);
                let shares_name = is_base || repo.is_base(&own).unwrap_or(true);
                Folder { path, on, has, shares_name, apart, why }
            });
            pass::place(&pull, Some(folder.await))
        }
    };
    engine.write(&prompts::PLACE, Some(&pull.slug), &values)
}

/// The answer of `read_review`: the pull request as the forge has it now, then the points.
pub async fn read_review(engine: &Shared, thread: &ThreadId, id: &PullId) -> Result<String, Refusal> {
    let thread = engine.thread(thread)?;
    let moment = Moment { old: forge::refresh(engine, id).await.err(), ..Moment::default() };
    let read = Read::new(engine, &thread, id, &moment, None).await?;
    let mark = if thread.reviewed() == Some(id) { last(engine, &thread, u32::MAX, &moment) } else { None };
    let known = Known { points: &[], ..read.known(mark.as_ref().map(|mark| mark.head.as_str())) };
    let about = engine.write(&prompts::PULL, Some(&read.pull.slug), &pass::about(&known))?;
    let points = serde_json::to_string_pretty(&points(&read)).unwrap_or_default();
    Ok(format!(
        "The pull request {}#{}.\n\n{}\n\n### The review\n\n{points}",
        read.pull.slug,
        read.pull.number,
        about.trim()
    ))
}

/// The points with the ids that the other tools take.
fn points(read: &Read) -> Value {
    let point = |message: &ReviewMessage| {
        json!({
            "id": message.id, "path": message.anchor.path, "side": message.anchor.side, "line": message.anchor.line,
            "line_text": message.anchor.text, "kind": message.kind, "title": message.title, "text": message.text,
            "proof": message.proof, "state": review::state_of(message),
            "by": if message.original.is_some() { "claude" } else { "user" },
            "edited_by_user": message.original.as_ref().is_some_and(|original| *original != message.text),
        })
    };
    let points = read.points.iter().filter(|message| message.state != MessageState::Discarded);
    let review = &read.pull.review;
    json!({
        "points": points.map(point).collect::<Vec<_>>(), "general": review.general, "verdict": review.verdict,
        "end_of_last_pass": review.conclusion,
    })
}
