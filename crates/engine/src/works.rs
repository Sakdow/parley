//! The work on a ticket, on the side of Claude Code: the message of each step, the agents that it can start and the pull
//! requests that leave at the end.

use crate::{Engine, Shared, delivery};
use claude::{APP_SERVER, WRITERS};
use core_logic::Fact;
use prompts::Values;
use protocol::*;
use serde_json::{Map, Value, json};
use std::{collections::HashSet, path::PathBuf};

/// The tools that an agent has without any right.
const READERS: [&str; 4] = ["Read", "Grep", "Glob", "Skill"];
const RUNNERS: [&str; 2] = ["Bash", "BashOutput"];
/// Each thread with code sends the line of each profile.
const DOES_CHARS: usize = 200;
const WEB: [&str; 2] = ["WebFetch", "WebSearch"];

pub fn of(engine: &Engine, thread: &Thread) -> Option<Work> {
    engine.state().works.get(thread.work.as_ref()?).cloned()
}

/// The message of a turn that belongs to a work. `None` when `text`, the words of the user, is enough.
pub fn message(engine: &Engine, thread: &Thread, turn: &Turn, text: &str) -> Result<Option<String>, Refusal> {
    let Some(work) = of(engine, thread) else { return Ok(None) };
    let scope = engine.scope(thread);
    let Some(step) = turn.step.as_deref().and_then(|key| work.step(key)) else {
        // A message about a step that has its result can change this result.
        let has_result = |step: &&WorkStep| match step.state {
            StepState::Running => step.result.is_some(),
            _ => step.shown().is_some(),
        };
        let about = work.step_of(&turn.id).filter(has_result);
        // A command works only at the start of the message.
        let Some(step) = about.filter(|_| !text.starts_with('/')) else { return Ok(None) };
        let values = Values::default().with("text", text).with("name", &step.model.name).with("key", &step.key);
        return engine.write(&prompts::STEP_TALK, scope.as_deref(), &values).map(Some);
    };
    // The start of a work puts its note in the first step, and the ticket has it too.
    let note = if text.trim() == work.note.trim() { "" } else { text };
    let ticket = engine.state().tickets.get(&work.ticket).map(|ticket| ticket.key.clone());
    let doer = engine.state().settings.crew.doer(&step.model, &thread.workspace);
    let agent = Some(agent_of(step, &doer)).filter(|agent| agent != LEAD);
    let has_shell = doer.rights.run;
    let choices = if step.model.gives == Gives::Steps { choices(engine)? } else { String::new() };
    let ships = step.model.gives == Gives::Pulls;
    let values = Values::default()
        .with("name", &step.model.name)
        .with("key", &step.key)
        .with("ticket", ticket.unwrap_or_default())
        .with("note", note)
        .with("wrong", wrong(&work, step))
        .with("task", task(engine, &step.model, scope.as_deref())?)
        .flag("no_shell", agent.is_some() && !has_shell)
        .with("agent", agent.unwrap_or_default())
        .with("workers", if step.workers > 1 { step.workers.to_string() } else { String::new() })
        .flag("many", step.workers == 0)
        .flag("again", step.runs > 1)
        .with("steps", choices)
        .with("open", if ships { words_of(&open_pulls(engine, &work)) } else { String::new() })
        .flag("ships", ships);
    engine.write(&prompts::STEP, scope.as_deref(), &values).map(Some)
}

fn task(engine: &Engine, step: &StepModel, scope: Option<&str>) -> Result<String, Refusal> {
    let own = step.prompt.trim();
    if !own.is_empty() {
        return Ok(own.into());
    }
    match prompts::original(&format!("step_{}", step.id)) {
        Some(original) => engine.write(original, scope, &Values::default()),
        None => Ok(step.name.clone()),
    }
}

/// A step that changes the model or the effort of its profile has its own copy of the agent.
fn agent_of(step: &WorkStep, doer: &Profile) -> String {
    let StepModel { model, effort, .. } = &step.model;
    let is_changed = doer.id != LEAD && (model.is_some() || effort.is_some());
    if is_changed { format!("{}-{}", doer.id, step.key) } else { doer.id.clone() }
}

/// The steps that Claude can put after its choice, each one with the first line of its task.
fn choices(engine: &Engine) -> Result<String, Refusal> {
    let crew = engine.state().settings.crew.clone();
    let lines = crew.steps().into_iter().filter(|step| step.gives != Gives::Steps).map(|step| {
        let task = task(engine, &step, None)?;
        Ok(format!("- `{}`: {}. {}", step.id, step.name, task.lines().next().unwrap_or_default()))
    });
    Ok(lines.collect::<Result<Vec<_>, Refusal>>()?.join("\n"))
}

/// What the step that sent the work back to this one found.
fn wrong(work: &Work, step: &WorkStep) -> String {
    let by = step.sent_by.as_deref().and_then(|key| work.step(key));
    let mut lines = Vec::new();
    if let Some(result) = by.and_then(WorkStep::shown) {
        for problem in result.problems.iter().filter(|problem| problem.blocks && !problem.fixed) {
            let place = if problem.place.is_empty() { String::new() } else { format!(" (`{}`)", problem.place) };
            lines.push(format!("- {}{place}. {}", problem.title.trim_end_matches('.'), problem.text));
        }
        for test in result.tests.iter().filter(|test| !test.passes) {
            lines.push(format!("- The test \"{}\" fails. {}", test.name, test.detail));
        }
    }
    lines.join("\n")
}

/// The text after the system prompt: how the leader of a work behaves.
pub fn lead(engine: &Engine, thread: &Thread) -> Result<Option<String>, Refusal> {
    if thread.work.is_none() {
        return Ok(None);
    }
    let lead = engine.state().settings.crew.profile(LEAD).unwrap_or_default();
    prompt_of(engine, &lead, engine.scope(thread).as_deref()).map(Some)
}

fn prompt_of(engine: &Engine, profile: &Profile, scope: Option<&str>) -> Result<String, Refusal> {
    if !profile.prompt.trim().is_empty() {
        return Ok(profile.prompt.trim().into());
    }
    match prompts::original(&format!("profile_{}", profile.id)) {
        Some(original) => engine.write(original, scope, &Values::default()),
        None => Ok(profile.does.clone()),
    }
}

/// The agents that Claude can start in a thread, as `--agents` reads them: the profiles of the user, and the ones of
/// the app if the thread has code. Without a work, an agent that the user keeps in a `.claude` folder comes before the
/// profile of the app that has its name. The main conversation reads only the name, the line and the tools of each one.
pub fn agents(engine: &Engine, thread: &Thread) -> Result<Value, Refusal> {
    if thread.kind != ThreadKind::Work {
        return Ok(Value::Null);
    }
    let crew = engine.state().settings.crew.clone();
    let work = of(engine, thread);
    let scope = engine.scope(thread);
    let ticket = work.as_ref().map(|work| {
        let known = engine.state().tickets.get(&work.ticket).map(|ticket| ticket.key.clone());
        known.unwrap_or_default()
    });
    let agent = |profile: &Profile| agent(engine, profile, ticket.as_deref(), scope.as_deref());
    let hidden = if work.is_some() { HashSet::new() } else { agents_of_folders(engine, thread) };
    let has_code = thread.repos().next().is_some();
    let mut agents = Map::new();
    for profile in crew.profiles(Some(&thread.workspace)) {
        let is_offered = !Profile::is_of_the_app(&profile.id) || has_code && !hidden.contains(&profile.id);
        if profile.id != LEAD && is_offered {
            agents.insert(profile.id.clone(), agent(&profile)?);
        }
    }
    for step in work.iter().flat_map(|work| &work.steps) {
        let profile = crew.doer(&step.model, &thread.workspace);
        let name = agent_of(step, &profile);
        if name == profile.id {
            continue;
        }
        let model = step.model.model.clone().or(profile.model.clone());
        let profile = Profile { model, effort: step.model.effort.or(profile.effort), ..profile };
        agents.insert(name, agent(&profile)?);
    }
    Ok(if agents.is_empty() { Value::Null } else { Value::Object(agents) })
}

fn agents_of_folders(engine: &Engine, thread: &Thread) -> HashSet<String> {
    let state = engine.state();
    let repos = thread.repos().filter_map(|id| state.repos.get(id));
    let folders: Vec<PathBuf> = repos.map(|repo| repo.path.clone()).chain([engine.options.home.clone()]).collect();
    drop(state);
    context::agent_names(folders.iter().map(PathBuf::as_path))
}

/// The first `most` letters of a line, with a sign where it is cut.
fn short(line: &str, most: usize) -> String {
    match line.char_indices().nth(most) {
        Some((cut, _)) => format!("{}…", line[..cut].trim_end()),
        None => line.into(),
    }
}

/// `ticket` is the key of the ticket of a work. Its agents learn there how to read it.
fn agent(engine: &Engine, profile: &Profile, ticket: Option<&str>, scope: Option<&str>) -> Result<Value, Refusal> {
    // Claude Code refuses all the agents when one of them has an empty text.
    let words =
        |texts: [&str; 3]| texts.into_iter().find(|text| !text.trim().is_empty()).unwrap_or_default().to_string();
    let does = words([&profile.does, &profile.name, &profile.id]);
    let mut prompt = words([&prompt_of(engine, profile, scope)?, &does, &profile.id]);
    if let Some(key) = ticket {
        let values = Values::default().with("prompt", &prompt).with("key", key).flag("run", profile.rights.run);
        prompt = engine.write(&prompts::WORKER, scope, &values)?.trim().into();
    }
    let mut agent = json!({ "description": short(&does, DOES_CHARS), "prompt": prompt });
    let Some(fields) = agent.as_object_mut() else { return Ok(agent) };
    if let Some(model) = &profile.model {
        fields.insert("model".into(), json!(model));
    }
    if let Some(effort) = profile.effort {
        fields.insert("effort".into(), json!(effort.flag()));
    }
    let (name, tools) = tools(profile.rights);
    if !tools.is_empty() {
        fields.insert(name.into(), json!(tools));
    }
    Ok(agent)
}

/// The rights of a profile, as Claude Code reads them. The servers of the workspace are not known here, so an agent that
/// cannot use them has the list of what stays.
fn tools(rights: Rights) -> (&'static str, Vec<String>) {
    let parts = [(rights.edit, &WRITERS[..]), (rights.run, &RUNNERS[..]), (rights.web, &WEB[..])];
    let with = |on: bool| parts.iter().filter(move |(right, _)| *right == on).flat_map(|(_, tools)| tools.iter());
    if rights.tools {
        return ("disallowedTools", with(false).map(|tool| tool.to_string()).collect());
    }
    let app = format!("mcp__{APP_SERVER}__*");
    ("tools", READERS.iter().chain(with(true)).map(|tool| tool.to_string()).chain([app]).collect())
}

/// What Claude must still do before it ends its turn: give the result of the step.
pub fn owes(engine: &Engine, thread: &Thread) -> Result<Option<String>, Refusal> {
    let Some(work) = of(engine, thread) else { return Ok(None) };
    let Some(step) = work.running().filter(|step| step.result.is_none()) else { return Ok(None) };
    let values = Values::default().with("key", &step.key);
    engine.write(&prompts::STEP_END, engine.scope(thread).as_deref(), &values).map(Some)
}

/// The work whose change must leave now. The user can end it or start the step again before that.
fn leaving(engine: &Engine, id: &WorkId) -> Option<Work> {
    let work = engine.state().works.get(id).cloned()?;
    let is_leaving = !work.is_done() && work.running().is_some_and(WorkStep::leaves);
    is_leaving.then_some(work)
}

/// Sends the change of a work with the words of Claude. Nothing leaves when something in it must not.
pub async fn ship(engine: &Shared, id: &WorkId) -> Result<(), Refusal> {
    let Some(work) = leaving(engine, id) else { return Ok(()) };
    if let Err(refusal) = deliver(engine, &work).await {
        let fact = Fact::NotShipped { thread: work.thread, reason: refusal.detail };
        return engine.brain.told(fact).await;
    }
    Ok(())
}

/// The pull requests of the work that wait for their merge, each with its repository.
fn open_pulls(engine: &Engine, work: &Work) -> Vec<(Repo, Pull)> {
    let Ok(thread) = engine.thread(&work.thread) else { return Vec::new() };
    let pulls: Vec<Pull> = work.pulls(&thread).filter_map(|id| engine.pull(id).ok()).collect();
    let of = |repo: Repo| {
        let is_its = |pull: &&Pull| pull.state == PullState::Open && repo.slug.as_ref() == Some(&pull.slug);
        let pull = pulls.iter().find(is_its)?.clone();
        Some((repo, pull))
    };
    engine.folders(&thread).into_iter().filter_map(|(repo, _)| of(repo)).collect()
}

/// The words that these pull requests have now, for the step that gives them new ones.
fn words_of(open: &[(Repo, Pull)]) -> String {
    let words = |(repo, pull): &(Repo, Pull)| {
        let facts = [("repo", repo.name.as_str()), ("link", &pull.url)];
        prompts::quote("pull_request", &facts, &format!("Title: {}\n\n{}", pull.title, pull.body.trim()))
    };
    open.iter().map(words).collect::<Vec<_>>().join("\n")
}

/// The open pull requests that get new words and no new commit. Without a change, words without a name can only be for
/// the one that is open.
fn only_words<'a>(
    open: &'a [(Repo, Pull)],
    sent: &'a [RepoId],
    drafts: &'a [PullText],
) -> impl Iterator<Item = &'a (Repo, Pull)> {
    let is_only = sent.is_empty() && open.len() == 1;
    let is_named = move |repo: &Repo| is_only || drafts.iter().any(|words| words.repo == repo.name);
    open.iter().filter(move |(repo, _)| !sent.contains(&repo.id) && is_named(repo))
}

async fn deliver(engine: &Shared, work: &Work) -> Result<(), Refusal> {
    let refuse = |detail: String| Refusal::new(RefusalCode::Invalid, detail);
    let drafts = work.running().and_then(|step| step.result.as_ref()).map(|result| result.drafts.clone());
    let drafts = drafts.unwrap_or_default();
    let mut plan = delivery::plan(engine, &work.thread).await?;
    let sent: Vec<RepoId> = plan.repos.iter().map(|repo| repo.repo.clone()).collect();
    let open = open_pulls(engine, work);
    plan.repos.extend(only_words(&open, &sent, &drafts).map(|(repo, pull)| RepoDelivery {
        repo: repo.id.clone(),
        branch: pull.head.branch.clone(),
        base: pull.base.branch.clone(),
        files: Vec::new(),
        moved: 0,
        commit: None,
        pull: None,
        push: true,
        parent: None,
    }));
    if plan.repos.is_empty() {
        return Err(refuse("Nothing changed, so there is nothing to send".into()));
    }
    for risk in &plan.risks {
        match risk {
            DeliveryRisk::Secret { path, line, what, .. } => {
                return Err(refuse(format!("{path}:{line} looks like a secret ({what})")));
            }
            DeliveryRisk::Conflict { paths, .. } => {
                return Err(refuse(format!("The branch has a conflict in {}", paths.join(", "))));
            }
            DeliveryRisk::NotTested { .. } => {}
        }
    }
    let alone = plan.repos.len() == 1;
    for repo in &mut plan.repos {
        // The work changed nothing in this parent, so its folder can be the one of the user.
        repo.parent = repo.parent.take().filter(|parent| sent.contains(parent));
        if repo.pull.is_none() && !repo.push {
            return Err(refuse("Gitea is not connected. Add its token in Settings, Reviews".into()));
        }
        let name = engine.repo(&repo.repo)?.name;
        let Some(words) = drafts.iter().find(|words| words.repo == name || alone) else {
            return Err(refuse(format!("{name} changed too, and it has no words for its pull request")));
        };
        if repo.commit.is_some() && !words.commit.trim().is_empty() {
            repo.commit = Some(words.commit.trim().into());
        }
        repo.pull = Some(PullDraft { title: words.title.trim().into(), body: words.body.trim().into() });
    }
    // Claude can give new words during the reads. The end of its turn sends them.
    let now = leaving(engine, &work.id).and_then(|work| work.running()?.result.clone());
    if now.map(|result| result.drafts) != Some(drafts) {
        return Ok(());
    }
    engine.brain.commanded(Command::Deliver(plan)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rights_of_a_profile_become_the_tools_of_its_agent() {
        let all = Rights { edit: true, own_copy: true, run: true, web: true, tools: true };
        assert_eq!(tools(all), ("disallowedTools", Vec::new()));
        let (name, denied) = tools(Rights { edit: false, ..all });
        assert_eq!((name, denied), ("disallowedTools", WRITERS.map(String::from).to_vec()));
        let (name, given) = tools(Rights { tools: false, web: false, ..all });
        assert_eq!(name, "tools");
        assert!(given.contains(&"Edit".to_string()) && given.contains(&"mcp__app__*".into()));
        assert!(!given.contains(&"WebFetch".to_string()));
    }

    #[test]
    fn an_open_pull_request_that_nobody_named_keeps_its_words() {
        let repo = |name: &str| Repo { id: name.into(), name: name.into(), ..fixtures::repo(name, "") };
        let open = [(repo("shop"), fixtures::pull("a")), (repo("stock"), fixtures::pull("b"))];
        let words = |name: &str| PullText { repo: name.into(), ..PullText::default() };
        let changed = |open: &[(Repo, Pull)], sent: &[RepoId], drafts: &[PullText]| -> Vec<String> {
            only_words(open, sent, drafts).map(|(repo, _)| repo.name.clone()).collect()
        };
        let one = &open[..1];
        assert_eq!(changed(one, &[], &[words("")]), ["shop"]);
        assert_eq!(changed(one, &["stock".into()], &[words("stock")]), [""; 0], "only the second one has a change");
        assert_eq!(changed(one, &["stock".into()], &[words("stock"), words("shop")]), ["shop"]);
        assert_eq!(changed(&open, &["shop".into()], &[words("shop"), words("stock")]), ["stock"]);
        assert_eq!(changed(&open, &[], &[words("stock")]), ["stock"]);
    }

    #[test]
    fn a_step_with_its_own_model_has_its_own_agent() {
        let model = StepModel::all_of_the_app().into_iter().find(|step| step.id == "review").unwrap();
        let step = |model| WorkStep {
            key: "review".into(),
            model,
            back: None,
            max: 0,
            workers: 0,
            state: StepState::Waiting,
            runs: 0,
            notes: Vec::new(),
            turns: Vec::new(),
            result: None,
            before: None,
            sent_by: None,
            started_at: None,
            ended_at: None,
        };
        let doer = CrewSettings::default().profile("reviewer").unwrap();
        assert_eq!(agent_of(&step(model.clone()), &doer), "reviewer");
        assert_eq!(agent_of(&step(StepModel { model: Some("sonnet".into()), ..model }), &doer), "reviewer-review");
    }
}
