//! The answers to the windows. A query changes nothing.

use crate::{
    Engine, Shared, blocking, checkpoints, code, config, delivery, failed, files, forge, not_found, prompt, repos,
    sessions,
};
use protocol::*;
use search::Cancel;
use std::path::{Path, PathBuf};
use store::limits::BLOB_BYTES;

const MAX_FILES: usize = 60;
const MAX_SESSIONS: usize = 60;
const MAX_HITS: usize = 12;
/// The folders where people keep their repositories. The app looks there before the user says where.
const USUAL_PLACES: [&str; 10] = ["dev", "Dev", "code", "Code", "src", "work", "projects", "Projects", "git", "repos"];

#[tracing::instrument(name = "query", skip_all, fields(kind = kind(&query)))]
pub async fn answer(engine: &Shared, query: Query) -> Result<Reply, Refusal> {
    Ok(match query {
        Query::Snapshot | Query::Thread { .. } | Query::Opening { .. } | Query::Review { .. } => {
            return Err(Refusal::new(RefusalCode::Invalid, "this query reads the state"));
        }
        Query::Blob { hash } => Reply::Text(blob(engine, hash).await?),
        Query::Discover { roots } => Reply::Repos(discover(engine, roots).await),
        Query::Sessions { workspace } => Reply::Sessions(past_sessions(engine, &workspace).await?),
        Query::RepoStatus { repo } => Reply::RepoStatus(repos::status(engine, &repo).await?),
        Query::MovedRepo { repo } => Reply::Moved(repos::moved(engine, &repo).await?),

        Query::Tree { repo, folder } => Reply::Tree(files::tree(engine, &repo, folder).await?),
        Query::File { repo, path, rev } => Reply::File(files::read(engine, &repo, path, rev).await?),
        Query::Changes { thread } => Reply::Changes(checkpoints::changes(engine, &thread).await?),
        Query::ChangesSince { checkpoint } => Reply::Changes(checkpoints::since(engine, &checkpoint).await?),
        Query::AllChanges { thread } => Reply::Changes(checkpoints::all_changes(engine, &thread).await?),
        Query::FindFile { workspace, text } => Reply::Files(repos::find(engine, &workspace, text, MAX_FILES).await?),
        Query::Grep(grep) => Reply::Places(run_grep(engine, grep).await?),
        Query::Blame { repo, path } => Reply::Blame(blame(engine, &repo, path).await?),
        Query::Tests { repo, path } => Reply::Tests(code::tests_of(engine, &repo, path).await?),

        Query::Hover { at, text } => Reply::Hover(code::hover(engine, at, text).await?),
        Query::Definition { at, text } => Reply::Places(code::definition(engine, at, text).await?),
        Query::References { at, text } => Reply::Places(code::references(engine, at, text).await?),
        Query::Complete { at, text } => Reply::Completions(code::complete(engine, at, text).await?),
        Query::Fixes { problem, text } => Reply::Fixes(code::fixes(engine, problem, text).await?),
        Query::RenameEdits { at, name, text } => Reply::Edits(code::rename(engine, at, name, text).await?),
        Query::Format { repo, path, text } => Reply::Edits(code::format(engine, &repo, path, text).await?),

        Query::PullDiff { pull } => Reply::Diff(Vec::clone(&*forge::diff(engine, &pull).await?)),
        Query::PullMap { pull } => Reply::Map(Box::new(forge::map(engine, &pull).await?)),
        Query::Talks { pull } => Reply::Talks(forge::talks(engine, &pull).await?),
        Query::Templates { slug } => Reply::Templates(templates(engine, &slug)),
        Query::Prompts => Reply::Prompts(config::prompts(engine)?),
        Query::ReviewPrompt(launch) => Reply::Text(review_prompt(engine, launch)?),

        Query::Equipment { thread } => Reply::Equipment(Box::new(equipment(engine, &thread).await?)),
        Query::FolderContext { repo, folder } => {
            Reply::FolderContext(files::folder_context(engine, &repo, folder).await?)
        }
        Query::LimitsDetail => Reply::Limits(sessions::limits(engine).await?),
        Query::Plan { thread } => Reply::Plan(delivery::plan(engine, &thread).await?),
        Query::RestorePlan { checkpoint } => Reply::RestorePlan(checkpoints::plan(engine, &checkpoint).await?),
        Query::Terminals => Reply::Terminals(engine.terminals.list()),
        Query::Terminal { terminal } => Reply::Terminal(engine.terminals.frame(&terminal)?),
        Query::TerminalText { terminal, from, to } => Reply::Text(engine.terminals.text(&terminal, from, to)?),
        Query::Search { workspace, text } => Reply::Hits(palette(engine, &workspace, text).await?),
        Query::EngineStats => Reply::Stats(stats(engine).await?),
        Query::Memory => {
            let (memory, window) = (engine.memory.clone(), engine.hub.window_memory());
            Reply::Memory(Box::new(blocking(move || memory.report(window)).await))
        }
        Query::Trace => Reply::Text(dump(engine).await?),
    })
}

async fn blob(engine: &Engine, hash: String) -> Result<String, Refusal> {
    if hash.len() < 8 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(Refusal::new(RefusalCode::Invalid, "this is not the name of an output"));
    }
    let blobs = engine.blobs.clone();
    let text = blocking(move || blobs.read(&hash)).await;
    let text = text.map_err(|_| not_found("this output is too old. The app deleted it"))?;
    debug_assert!(text.len() <= BLOB_BYTES);
    Ok(text)
}

async fn discover(engine: &Engine, roots: Vec<PathBuf>) -> Vec<FoundRepo> {
    let roots = if roots.is_empty() { search_roots(engine) } else { roots };
    let git = engine.git.clone();
    blocking(move || git.discover(&roots)).await
}

/// The folders where the app looks for repositories: those of the settings, or else the usual places.
pub fn search_roots(engine: &Engine) -> Vec<PathBuf> {
    let roots = engine.state().settings.roots.clone();
    if roots.is_empty() { usual_places(&engine.options.home) } else { roots }
}

fn usual_places(home: &Path) -> Vec<PathBuf> {
    let places: Vec<PathBuf> = USUAL_PLACES.iter().map(|name| home.join(name)).filter(|path| path.is_dir()).collect();
    if places.is_empty() { vec![home.to_path_buf()] } else { places }
}

/// The sessions that the user had with Claude Code outside the app.
async fn past_sessions(engine: &Engine, workspace: &WorkspaceId) -> Result<Vec<PastSession>, Refusal> {
    let (folders, known) = {
        let state = engine.state();
        let workspace = state.workspaces.get(workspace).ok_or_else(|| not_found("this workspace does not exist"))?;
        let folders: Vec<PathBuf> =
            workspace.repos.iter().filter_map(|id| state.repos.get(id)).map(|repo| repo.path.clone()).collect();
        let known: Vec<String> = state.threads.values().filter_map(|thread| thread.session.clone()).collect();
        (folders, known)
    };
    let projects = engine.options.home.join(".claude/projects");
    let mut sessions = blocking(move || {
        folders.iter().flat_map(|folder| claude::past_sessions(&projects, folder)).collect::<Vec<_>>()
    })
    .await;
    sessions.retain(|session| !known.contains(&session.session));
    sessions.sort_by_key(|session| std::cmp::Reverse(session.at));
    sessions.truncate(MAX_SESSIONS);
    Ok(sessions)
}

async fn run_grep(engine: &Engine, grep: Grep) -> Result<Vec<Place>, Refusal> {
    let roots =
        grep.repos.iter().map(|id| Ok((id.clone(), engine.place(id)?.path))).collect::<Result<Vec<_>, Refusal>>()?;
    let cancel = Cancel::default();
    // Each key of the user starts a search, and only the last one has a use.
    engine.repos.next_search(cancel.clone()).cancel();
    let found = blocking(move || search::grep(&roots, &grep, &cancel)).await;
    found.map_err(|error| Refusal::new(RefusalCode::Invalid, error.to_string()))
}

async fn blame(engine: &Engine, id: &RepoId, path: String) -> Result<Vec<BlameLine>, Refusal> {
    let repo = engine.place(id)?;
    files::inside(&repo.path, &path)?;
    let git = engine.git.clone();
    blocking(move || git.repo(repo.path).blame(&path)).await.map_err(failed)
}

fn templates(engine: &Engine, slug: &str) -> Vec<ObjectiveTemplate> {
    let state = engine.state();
    let pulls: Vec<Pull> = state.pulls.values().cloned().collect();
    let objectives: Vec<Objective> = state.objectives.values().cloned().collect();
    let saved: Vec<ObjectiveTemplate> = state.templates.values().cloned().collect();
    review::objectives::choices(slug, &pulls, &objectives, &saved, state.settings.review.objective.as_deref())
}

/// The objectives get their identifiers at the start, so here they have their place in the list.
fn review_prompt(engine: &Engine, launch: ReviewLaunch) -> Result<String, Refusal> {
    let pull = engine.pull(&launch.pull)?;
    let objectives = launch.objectives.into_iter().enumerate().map(|(index, draft)| Objective {
        id: format!("ob_{}", index + 1).into(),
        pull: pull.id.clone(),
        title: draft.title,
        detail: draft.detail,
        repos: launch.repos.clone(),
        turn: None,
        prompt: None,
        answer: None,
        at: Timestamp::now(),
    });
    let objectives: Vec<Objective> = objectives.collect();
    prompt::review(engine, &pull, &objectives, &launch.repos, launch.prompt.as_deref())
}

async fn equipment(engine: &Shared, id: &ThreadId) -> Result<Equipment, Refusal> {
    let thread = engine.thread(id)?;
    let repos = crate::bridge::folders_as_repos(engine, &thread);
    let tracker = engine.sessions.tracker(engine, id);
    let home = engine.options.home.clone();
    let muted = thread.muted;
    let (shared, age) = (engine.clone(), crate::files::tree_age(engine));
    let mut equipment = blocking(move || {
        let trees: Vec<_> = repos
            .into_iter()
            .map(|repo| {
                let tree = shared.repos.tree(&repo.id, &repo.path, age);
                (repo, tree)
            })
            .collect();
        let mut equipment = tracker.equipment(&context::inventory_of(&home, &trees), &muted);
        let all = shared.sessions.trackers(&shared);
        for skill in &mut equipment.skills {
            skill.threads = all.iter().filter(|tracker| tracker.has_used(&skill.name)).count() as u32;
        }
        equipment
    })
    .await;
    if let Some(usage) = engine.sessions.weights(engine, id) {
        (equipment.weights, equipment.server_weights) = (usage.weights, usage.servers);
    }
    Ok(equipment)
}

/// One list for all the objects of the workspace.
async fn palette(engine: &Shared, workspace: &WorkspaceId, text: String) -> Result<Vec<Hit>, Refusal> {
    let mut hits = Vec::new();
    let needle = text.to_lowercase();
    {
        let state = engine.state();
        let here = |thread: &ThreadId| state.threads.get(thread).is_some_and(|thread| thread.workspace == *workspace);
        let found = engine.readers.with(|reader| reader.search(&text, MAX_HITS as u32 * 2))?;
        hits.extend(found.into_iter().filter(|found| here(&found.thread)).take(MAX_HITS).map(|found| {
            let title = state.threads[&found.thread].title.clone();
            Hit::Thread { thread: found.thread, title, excerpt: found.excerpt }
        }));
        let about =
            |pull: &&Pull| format!("{} #{} {}", pull.slug, pull.number, pull.title).to_lowercase().contains(&needle);
        let pulls = state.pulls.values().filter(about).take(MAX_HITS);
        hits.extend(
            pulls.map(|pull| Hit::Pull { pull: pull.id.clone(), title: format!("#{} {}", pull.number, pull.title) }),
        );
        let steps = state.deliveries.values().filter(|delivery| here(&delivery.thread)).flat_map(|delivery| {
            let done =
                delivery.steps.iter().filter(|step| step.state == DeliveryState::Done && !step.detail.is_empty());
            done.map(|step| (delivery.thread.clone(), step.detail.clone()))
        });
        let work = steps.filter(|(_, detail)| detail.to_lowercase().contains(&needle)).take(MAX_HITS);
        hits.extend(work.map(|(thread, label)| {
            let url = label.starts_with("http").then(|| label.clone());
            Hit::Work { thread, label, url }
        }));
    }
    hits.extend(repos::find(engine, workspace, text, MAX_HITS).await?.into_iter().map(Hit::File));
    Ok(hits)
}

async fn stats(engine: &Shared) -> Result<EngineStats, Refusal> {
    let (blobs, database) = (engine.blobs.clone(), engine.readers.path.clone());
    let (blob_bytes, db_bytes) = blocking(move || {
        let size = |path: &Path| std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        (blobs.size(), size(&database) + size(&database.with_extension("db-wal")))
    })
    .await;
    Ok(EngineStats {
        pid: std::process::id(),
        uptime_secs: ((Timestamp::now().0 - engine.started.0) / 1000).max(0) as u64,
        memory_bytes: trace::memory::usage().bytes(),
        db_bytes,
        blob_bytes,
        claude_processes: engine.sessions.count(),
        windows: engine.hub.windows(),
        journal_rows: engine.readers.with(|reader| reader.count("journal"))?,
        timings: trace::timings(),
    })
}

async fn dump(engine: &Engine) -> Result<String, Refusal> {
    let file = engine.options.folder.join("traces").join(format!("engine-{}.json", Timestamp::now().0));
    blocking(move || {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        trace::dump(&file).map(|_| file.display().to_string())
    })
    .await
    .map_err(failed)
}

/// Only the forge has the answer, so it takes the time of the network.
pub fn by_forge(query: &Query) -> bool {
    matches!(query, Query::Talks { .. })
}

pub fn kind(query: &Query) -> &'static str {
    match query {
        Query::Snapshot => "snapshot",
        Query::Thread { .. } => "thread",
        Query::Opening { .. } => "opening",
        Query::Blob { .. } => "blob",
        Query::Discover { .. } => "discover",
        Query::Sessions { .. } => "sessions",
        Query::RepoStatus { .. } => "repo_status",
        Query::MovedRepo { .. } => "moved_repo",
        Query::Tree { .. } => "tree",
        Query::File { .. } => "file",
        Query::Changes { .. } => "changes",
        Query::ChangesSince { .. } => "changes_since",
        Query::AllChanges { .. } => "all_changes",
        Query::FindFile { .. } => "find_file",
        Query::Grep(_) => "grep",
        Query::Blame { .. } => "blame",
        Query::Tests { .. } => "tests",
        Query::Hover { .. } => "hover",
        Query::Definition { .. } => "definition",
        Query::References { .. } => "references",
        Query::Complete { .. } => "complete",
        Query::Fixes { .. } => "fixes",
        Query::RenameEdits { .. } => "rename_edits",
        Query::Format { .. } => "format",
        Query::PullDiff { .. } => "pull_diff",
        Query::PullMap { .. } => "pull_map",
        Query::Talks { .. } => "talks",
        Query::Templates { .. } => "templates",
        Query::Prompts => "prompts",
        Query::ReviewPrompt(_) => "review_prompt",
        Query::Review { .. } => "review",
        Query::Equipment { .. } => "equipment",
        Query::FolderContext { .. } => "folder_context",
        Query::LimitsDetail => "limits_detail",
        Query::Plan { .. } => "plan",
        Query::RestorePlan { .. } => "restore_plan",
        Query::Terminals => "terminals",
        Query::Terminal { .. } => "terminal",
        Query::TerminalText { .. } => "terminal_text",
        Query::Search { .. } => "search",
        Query::EngineStats => "engine_stats",
        Query::Memory => "memory",
        Query::Trace => "trace",
    }
}
