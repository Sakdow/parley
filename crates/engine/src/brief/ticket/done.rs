//! What the work on a ticket has until now, for Claude: the answers of the user, the results of the steps and the folders.

use crate::{Engine, Shared, blocking, prompt, queries};
use prompts::{line, name, quote};
use protocol::*;
use std::{fmt::Write as _, path::PathBuf};

/// The answers of the user in one conversation, the newest first.
const ANSWERS: u32 = 200;

/// The questions that the user answered in the conversation of the work, from the oldest.
pub(super) fn answers(engine: &Shared, workspace: &WorkspaceId, thread: &ThreadId) -> Result<String, Refusal> {
    let page = queries::questions(engine, (workspace, Some(thread)), "", None, ANSWERS)?;
    let lines = page.questions.iter().rev().filter_map(|decision| {
        let (question, _, _) = decision.question()?;
        let answer = decision.words(decision.answer.as_ref()?);
        (!answer.trim().is_empty())
            .then(|| format!("- {}\n  Answer: {}", line(question), answer.trim().replace('\n', "\n  ")))
    });
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

/// What the user wrote in the conversation of the work, each message with its step. The note of the start has its own
/// place. A message that Claude did not get is not here: the user took it back, or it leaves later.
pub(super) fn said(engine: &Engine, work: &Work) -> Result<String, Refusal> {
    let thread = work.thread.clone();
    let (turns, begun) =
        engine.readers.with(move |reader| Ok((reader.turns_from(&thread, 0)?, reader.begun(&thread)?)))?;
    let is_said = |turn: &&Turn| {
        let is_empty = turn.text.trim().is_empty() && turn.attachments.is_empty();
        let is_user = matches!(turn.origin, Origin::You | Origin::Remote | Origin::Post { .. });
        let is_got = turn.state == TurnState::Running
            || turn.has_read(turn.state == TurnState::Done)
            || !turn.state.is_open() && begun.contains(&turn.id);
        is_user && is_got && !is_empty && !prompt::is_local(turn) && turn.text.trim() != work.note.trim()
    };
    let words = turns.iter().filter(is_said).map(|turn| {
        let step = work.step_of(&turn.id).map(|step| step.model.name.as_str()).unwrap_or_default();
        let on = turn.started_at.utc();
        // A repository that left the app has no place any more, and the words of the user stay.
        let text = prompt::written(engine, turn, true).unwrap_or_else(|_| turn.text.clone());
        quote("user_message", &[("step", step), ("on", &on)], &text)
    });
    Ok(words.collect::<Vec<_>>().join("\n"))
}

/// The step whose agent judges the work now. A question of the user after it goes to the leader, who has read all.
fn judge(work: &Work) -> Option<&WorkStep> {
    work.running().filter(|step| step.model.gives == Gives::Problems)
}

/// The pull requests of the ticket: the ones of its works, and the ones that name it. A judge does not get what the work
/// says of itself.
pub(super) fn pulls(engine: &Engine, work: &Work, key: &str, asked: bool) -> String {
    let (made, all) = {
        let state = engine.state();
        let of_ticket = state.works.values().filter(|one| one.ticket == work.ticket);
        let made = of_ticket.filter_map(|one| Some(one.pulls(state.threads.get(&one.thread)?).cloned().collect()));
        let made: Vec<Vec<PullId>> = made.collect();
        (made.concat(), state.pulls.values().cloned().collect::<Vec<Pull>>())
    };
    let judges = asked && judge(work).is_some();
    let its = all.iter().filter(|pull| made.contains(&pull.id) || !key.is_empty() && pull.names(key));
    let written = its.map(|pull| {
        let state = match pull.state {
            PullState::Open if pull.draft => "open, a draft",
            PullState::Open => "open",
            PullState::Merged => "merged",
            PullState::Closed => "closed without a merge",
        };
        let place = format!("{}#{}", pull.slug, pull.number);
        let branch = format!("{} into {}", pull.head.branch, pull.base.branch);
        let facts = [("place", place.as_str()), ("state", state), ("branch", &branch), ("link", &pull.url)];
        let by = if pull.mine { "the user".to_string() } else { name(&pull.author) };
        let body = if judges && made.contains(&pull.id) { "" } else { pull.body.trim() };
        quote("pull_request", &facts, format!("Title: {}\nAuthor: {by}\n\n{body}", pull.title).trim_end())
    });
    written.collect::<Vec<_>>().join("\n")
}

/// Why the result of a step is not the one of now. Empty if it is.
fn age(step: &WorkStep) -> &'static str {
    match (step.state, step.result.is_some()) {
        (StepState::Stale, _) => "old, a step before it ran again",
        (_, true) => "",
        (StepState::Running, false) => "old, this step runs again now",
        (StepState::Stopped, false) => "old, this step ran again and stopped before its end",
        (_, false) => "old, this step has to run again",
    }
}

/// The results of the steps. A step without a new result has the one of its run before. The agent of a review gets what
/// the work must do, such as the plan or a page, and its own earlier problems. It does not get what the steps of the
/// code say of their own work.
pub(super) fn steps(engine: &Engine, work: &Work, asked: bool) -> String {
    let judge = judge(work).filter(|_| asked).map(|step| &step.key);
    let mut parts = Vec::new();
    for step in &work.steps {
        let Some(result) = step.result.as_ref().or(step.before.as_ref()) else { continue };
        let is_code = matches!(step.model.gives, Gives::Code | Gives::Tests | Gives::Problems | Gives::Pulls);
        let is_opinion = is_code && judge.is_some_and(|judge| *judge != step.key);
        let text = match is_opinion {
            true => {
                let command = StepResult { command: result.command.clone(), ..StepResult::default() };
                let left_out =
                    "A review runs now, so the app leaves out what this step says of its work. Judge the code itself.";
                format!("{left_out}\n\n{}", gave(engine, &command)).trim().into()
            }
            false => gave(engine, result),
        };
        parts.push(quote("step", &[("name", &step.model.name), ("key", &step.key), ("state", age(step))], &text));
    }
    parts.join("\n")
}

/// All the parts of the result of a step.
fn gave(engine: &Engine, result: &StepResult) -> String {
    let mut text = format!("{}\n\n{}", result.summary, result.text).trim().to_string();
    let mut list = |title: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            let _ = write!(text, "\n\n{title}:\n{}", lines.join("\n"));
        }
    };
    list("It is done when", result.criteria.iter().map(|point| format!("- {point}")).collect());
    let problem = |one: &StepProblem| {
        let state = match (one.fixed, one.blocks) {
            (true, _) => "corrected",
            (false, true) => "open, it blocks",
            (false, false) => "open",
        };
        let place = if one.place.is_empty() { String::new() } else { format!(" `{}`", one.place) };
        format!("- ({state}){place} {}. {}", one.title.trim_end_matches('.'), one.text)
    };
    list("Problems", result.problems.iter().map(problem).collect());
    let test = |one: &StepTest| {
        let state = if one.passes { "passes" } else { "fails" };
        let proves = if one.proves.is_empty() {
            String::new()
        } else {
            format!(" It proves: {}.", one.proves.trim_end_matches('.'))
        };
        format!("- ({state}) {}.{proves} {}", one.name.trim_end_matches('.'), one.detail).trim_end().to_string()
    };
    list("Tests", result.tests.iter().map(test).collect());
    let run = |run: &TestRun| {
        let name = if run.name.is_empty() { "At the end of the step" } else { &run.name };
        format!("- {name}: {} passed, {} failed", run.passed, run.failed)
    };
    list("Runs of the tests", result.runs.iter().map(run).collect());
    list(
        "Command of the tests",
        Some(&result.command).filter(|one| !one.is_empty()).map(|one| format!("`{one}`")).into_iter().collect(),
    );
    let pull = |id: &PullId| engine.pull(id).ok().map(|pull| format!("- {}#{} {}", pull.slug, pull.number, pull.url));
    list("Pull requests", result.pulls.iter().filter_map(pull).collect());
    text
}

/// Where the code of the work is, and the commit where the change starts.
pub(super) async fn folders(engine: &Shared, thread: &Thread) -> String {
    let (git, folders) = (engine.git.clone(), engine.folders(thread));
    let line = move |(repo, path): (Repo, PathBuf)| {
        let start = git.repo(&path).branch_start().ok().flatten();
        let change = start.map(|start| format!(". The work starts from the commit `{start}`")).unwrap_or_default();
        format!("- {} in `{}`{change}", repo.name, path.display())
    };
    blocking(move || folders.into_iter().map(line).collect::<Vec<_>>().join("\n")).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;

    #[test]
    fn a_result_of_the_run_before_is_old() {
        let result = Some(StepResult::default());
        let old = |state| WorkStep { before: result.clone(), result: None, ..fixtures::work_step("code", state) };
        assert!(age(&old(StepState::Running)).contains("runs again now"));
        assert!(age(&old(StepState::Stopped)).starts_with("old, this step ran again and stopped"));
        assert!(age(&old(StepState::Waiting)).starts_with("old"));
        let new = |state| WorkStep { before: None, result: result.clone(), ..fixtures::work_step("code", state) };
        assert_eq!([age(&new(StepState::Done)), age(&new(StepState::Asks))], ["", ""]);
        assert!(age(&new(StepState::Stale)).starts_with("old"));
    }
}
