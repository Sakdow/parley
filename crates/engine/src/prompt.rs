//! The message that Claude receives for a turn.

use crate::{Engine, Shared, failed, forge, not_found};
use claude::Image;
use prompts::{Original, Values};
use protocol::*;
use std::{collections::HashSet, fmt::Write as _};

/// The events between two messages that the search for them reads.
const NOTES: u32 = 12;
/// The exchanges that a new conversation receives in place of a lost one.
const RECAP_TURNS: u32 = 8;
/// The characters of one text in these exchanges. The end of a long answer says what it did.
const RECAP_TEXT: usize = 2_000;
/// The turns where the call of a subagent that a post names can be.
const AGENT_TURNS: u32 = 40;

#[derive(Default)]
pub struct Message {
    pub text: String,
    pub images: Vec<Image>,
}

/// With `recap`, Claude Code lost the conversation, and the message starts with the last exchanges of the thread.
pub async fn compose(engine: &Shared, thread: &Thread, turn: &Turn, recap: bool) -> Result<Message, Refusal> {
    let scope = engine.scope(thread);
    let mut text = if recap { exchanges(engine, thread, turn)? } else { String::new() };
    text.push_str(&notes(engine, thread, turn).await?);
    let mut message = Message { text, images: Vec::new() };
    let text = match &turn.origin {
        Origin::You => you(engine, turn, &mut message.images).await?,
        // A new process did not get the message of the Claude app, so the app gives it.
        Origin::Remote => turn.text.clone(),
        Origin::Review { pull } => review_text(engine, pull).await?,
        Origin::Fix { message } => fix_text(engine, message)?,
        Origin::Fresh { .. } => engine.write(&prompts::FRESH, scope.as_deref(), &fresh(&turn.text))?,
        Origin::Post { post } => post_text(engine, thread, post)?,
        Origin::Fault { fault } => engine.write(&prompts::STUDY, None, &study(&engine.fault(fault)?))?,
        Origin::Cure { fault } => match cure(&engine.fault(fault)?) {
            Some(values) => engine.write(&prompts::CURE, None, &values)?,
            None => thread.title.clone(),
        },
        Origin::Joined { .. } | Origin::Detached { .. } | Origin::Restored { .. } | Origin::Background => {
            return Err(Refusal::new(RefusalCode::Invalid, "this turn has no message for Claude"));
        }
    };
    message.text.push_str(&text);
    Ok(message)
}

impl Engine {
    /// Fills one of the texts that the user can change.
    pub fn write(&self, original: &Original, repo: Option<&str>, values: &Values) -> Result<String, Refusal> {
        self.prompts.render(original, repo, values).map_err(|error| refused(&error))
    }

    /// The repository whose own texts apply to a thread: the first one.
    pub fn scope(&self, thread: &Thread) -> Option<String> {
        self.repo(thread.repos().next()?).ok().as_ref().map(scope_of)
    }
}

/// The name of a repository in the folder of its texts.
pub fn scope_of(repo: &Repo) -> String {
    repo.slug.clone().unwrap_or_else(|| repo.name.clone())
}

pub fn refused(error: &prompts::Error) -> Refusal {
    let code = match error {
        prompts::Error::Disk { .. } => RefusalCode::Failed,
        prompts::Error::Template { .. } | prompts::Error::Repository(_) => RefusalCode::Invalid,
    };
    Refusal::new(code, error.to_string())
}

/// The blocks that are out of their files now. `recent` has the newest first, so the first word on a block wins.
fn taken_blocks(recent: &[Origin]) -> String {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for origin in recent {
        let Origin::Restored { block: Some(block), .. } = origin else { continue };
        if seen.insert((&block.repo, &block.path, block.line)) && !block.back {
            let around = if block.context.is_empty() { String::new() } else { format!(" ({})", block.context) };
            out.push(format!("`{}:{}`{around}", block.path, block.line));
        }
    }
    out.reverse();
    out.join(", ")
}

/// What happened in the thread since the last message. Claude did not see it.
async fn notes(engine: &Shared, thread: &Thread, turn: &Turn) -> Result<String, Refusal> {
    let page = {
        let thread = thread.clone();
        engine.readers.with(move |reader| reader.thread_page(thread, Some(turn.index), NOTES))?
    };
    let recent: Vec<Origin> =
        page.turns.into_iter().rev().map(|turn| turn.origin).take_while(|origin| !origin.calls_claude()).collect();
    let name = |pull: &PullId| engine.pull(pull).map(|p| format!("{}#{}", p.slug, p.number)).ok();
    let list =
        |of: &dyn Fn(&Origin) -> Option<String>| recent.iter().rev().filter_map(of).collect::<Vec<_>>().join(", ");
    let joined = list(&|origin| match origin {
        Origin::Joined { pull } => name(pull),
        _ => None,
    });
    let detached = list(&|origin| match origin {
        Origin::Detached { pull } => name(pull),
        _ => None,
    });
    let restored: u32 =
        recent.iter().map(|o| if let Origin::Restored { files, block: None, .. } = o { *files } else { 0 }).sum();
    let restored = if restored > 0 { restored.to_string() } else { String::new() };
    let blocks = taken_blocks(&recent);
    if [&joined, &detached, &restored, &blocks].into_iter().all(String::is_empty) {
        return Ok(String::new());
    }
    let values = Values::default()
        .with("joined", joined)
        .with("detached", detached)
        .with("restored", restored)
        .with("blocks", blocks);
    let mut notes = engine.write(&prompts::NOTE, engine.scope(thread).as_deref(), &values)? + "\n\n";
    for origin in &recent {
        let Origin::Joined { pull } = origin else { continue };
        let Ok(pull) = engine.pull(pull) else { continue };
        // On a pull request of the user, the work is to answer what the other people wrote.
        if pull.mine && pull.remarks > 0 {
            match forge::remarks(engine, &pull).await {
                Ok(text) => notes.push_str(&format!("{text}\n\n")),
                Err(refusal) => tracing::info!(%refusal, "the remarks of a pull request are not in the message"),
            }
        }
    }
    Ok(notes)
}

fn exchanges(engine: &Shared, thread: &Thread, turn: &Turn) -> Result<String, Refusal> {
    let page = {
        let thread = thread.clone();
        engine.readers.with(move |reader| reader.thread_page(thread, Some(turn.index), RECAP_TURNS))?
    };
    let mut turns = String::new();
    for earlier in page.turns.iter().filter(|earlier| earlier.origin.calls_claude()) {
        if earlier.origin == Origin::You {
            let _ = writeln!(turns, "<user>\n{}\n</user>", last_chars(&earlier.text, RECAP_TEXT));
        }
        let said = page.steps.iter().rev().find_map(|step| match &step.body {
            StepBody::Say { text, parent: None } if step.turn == earlier.id => Some(text),
            _ => None,
        });
        if let Some(said) = said {
            let _ = writeln!(turns, "<you>\n{}\n</you>", last_chars(said, RECAP_TEXT));
        }
    }
    if turns.is_empty() {
        return Ok(String::new());
    }
    let values = Values::default().with("turns", turns.trim_end());
    Ok(engine.write(&prompts::RECAP, engine.scope(thread).as_deref(), &values)? + "\n\n")
}

/// A post of the user in the swarm that no working agent reads.
fn post_text(engine: &Shared, thread: &Thread, id: &PostId) -> Result<String, Refusal> {
    let (post, question) = {
        let state = engine.state();
        let post = state.posts.get(id).cloned().ok_or_else(|| not_found("this post does not exist"))?;
        let question = post.answers.as_ref().and_then(|question| state.posts.get(question));
        (post.clone(), question.map(|question| question.text.clone()).unwrap_or_default())
    };
    let to = match &post.to {
        Some(Member::Agent(call)) => agent_name(engine, thread, call)?,
        _ => String::new(),
    };
    let values = Values::default()
        .with("text", &post.text)
        .with("to", to)
        .with("all", if post.to.is_none() { "yes" } else { "" })
        .with("question", question);
    engine.write(&prompts::POST, engine.scope(thread).as_deref(), &values)
}

/// The name of a subagent: the first line of the description of its call.
fn agent_name(engine: &Shared, thread: &Thread, call: &str) -> Result<String, Refusal> {
    let page = {
        let thread = thread.clone();
        engine.readers.with(move |reader| reader.thread_page(thread, None, AGENT_TURNS))?
    };
    let name = page.steps.iter().find_map(|step| match &step.body {
        StepBody::Tool(tool) if tool.call == call => tool.target.lines().next().map(|line| line.trim().to_string()),
        _ => None,
    });
    Ok(name.filter(|name| !name.is_empty()).unwrap_or_else(|| "agent".into()))
}

fn last_chars(text: &str, limit: usize) -> &str {
    let count = text.chars().count();
    if count <= limit { text } else { text.char_indices().nth(count - limit).map_or(text, |(at, _)| &text[at..]) }
}

fn fresh(summary: &str) -> Values {
    Values::default().with("summary", format!("<summary>\n{}\n</summary>", summary.trim()))
}

async fn you(engine: &Engine, turn: &Turn, images: &mut Vec<Image>) -> Result<String, Refusal> {
    let mut skills = turn.attachments.iter().filter_map(|attachment| match attachment {
        Attachment::Skill { name } => Some(name),
        _ => None,
    });
    let command = skills.next();
    let skills: Vec<String> = skills.map(|name| format!("`{name}`")).collect();
    let mut attached = String::new();
    for attachment in &turn.attachments {
        match attachment {
            Attachment::Skill { .. } => {}
            Attachment::File { repo, path } => {
                let _ = writeln!(attached, "- The file `{}`", place(engine, &turn.thread, repo, path)?);
            }
            Attachment::Lines { repo, path, from, to, text } => {
                let place = place(engine, &turn.thread, repo, path)?;
                let fence = fence(text);
                let _ = writeln!(attached, "- `{place}`, lines {from} to {to}:\n{fence}\n{text}\n{fence}");
            }
            Attachment::Image { path } => images.push(Image::read(path).await.map_err(failed)?),
            Attachment::Path { path } => {
                let _ = writeln!(attached, "- The file `{}`", path.display());
            }
        }
    }
    let values = Values::default()
        .with("text", &turn.text)
        .with("skills", skills.join(", "))
        .with("attached", attached.trim_end());
    let scope = engine.scope(&engine.thread(&turn.thread)?);
    let message = engine.write(&prompts::MESSAGE, scope.as_deref(), &values)?;
    // Claude Code runs a skill as a call of the user only when the message starts with its command. Some skills, such as
    // `doctor`, refuse a call from Claude.
    Ok(match command {
        Some(name) => format!("/{name} {message}").trim_end().to_owned(),
        None => message,
    })
}

/// The path where Claude finds the file. In a worktree, it is not the path of the repository.
fn place(engine: &Engine, thread: &ThreadId, repo: &RepoId, path: &str) -> Result<String, Refusal> {
    let folders = engine.folders(&engine.thread(thread)?);
    let folder = match folders.into_iter().find(|(known, _)| &known.id == repo) {
        Some((_, folder)) => folder,
        None => engine.repo(repo)?.path,
    };
    Ok(folder.join(path).display().to_string())
}

/// A fence longer than the ones in the text.
fn fence(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

/// The text of the user for this review only, or the configured one.
/// The message that starts a pass on a pull request. A part that the app cannot read stays out: a missing token or a
/// map that fails does not stop the review.
async fn review_text(engine: &Shared, id: &PullId) -> Result<String, Refusal> {
    let pull = engine.pull(id)?;
    let without =
        |part: &'static str| move |refusal: &Refusal| tracing::info!(%refusal, part, "a pass starts without a part");
    let files = forge::diff(engine, id).await.inspect_err(without("diff")).ok();
    let map = forge::map(engine, id).await.inspect_err(without("map")).ok();
    let discussion = forge::discussion(engine, &pull).await.inspect_err(without("discussion")).ok();
    let copy = forge::copy(engine, id).await.inspect_err(without("copy")).ok();
    let (mut points, repos, settings) = {
        let state = engine.state();
        let points: Vec<ReviewMessage> = state.messages.values().filter(|m| m.pull == *id).cloned().collect();
        let repos: Vec<Repo> = pull.review.repos.iter().filter_map(|repo| state.repos.get(repo)).cloned().collect();
        (points, repos, state.settings.review.clone())
    };
    points.sort_by(|a, b| (&a.anchor.path, a.anchor.line, a.at).cmp(&(&b.anchor.path, b.anchor.line, b.at)));
    let known = review::pass::Known {
        pull: &pull,
        files: files.as_deref().map(Vec::as_slice),
        map: map.as_ref(),
        discussion: discussion.as_ref(),
        points: &points,
        repos: &repos,
        copy: copy.as_deref(),
        settings: &settings,
    };
    engine.write(&prompts::REVIEW, Some(&pull.slug), &review::pass::values(&known))
}

fn fix_text(engine: &Engine, id: &MessageId) -> Result<String, Refusal> {
    let message = engine.state().messages.get(id).cloned();
    let message = message.ok_or_else(|| not_found("this message does not exist"))?;
    let pull = engine.pull(&message.pull)?;
    engine.write(&prompts::FIX, Some(&pull.slug), &review::prompt::fix(&message, &pull))
}

/// The message that asks Claude to correct the checks of a pull request that failed.
pub fn checks_text(engine: &Engine, id: &PullId) -> Result<String, Refusal> {
    let pull = engine.pull(id)?;
    let checks = pull.checks.as_ref().map(|checks| checks.all.as_slice()).unwrap_or_default();
    if !checks.iter().any(|check| check.state == CheckState::Failure) {
        return Err(Refusal::new(RefusalCode::Invalid, "no check of this pull request failed"));
    }
    engine.write(&prompts::CHECKS, Some(&pull.slug), &review::prompt::checks(&pull))
}

fn study(fault: &Fault) -> Values {
    let FaultReport { code, message, crash, process, file, line, build, spans, trail, backtrace, .. } = &fault.last;
    let process = format!("{process:?}").to_lowercase();
    let mut report = format!(
        "- Code: `{code}`\n- Message: {message}\n- Place: `{file}`, line {line}\n- Process: {process}\n\
         - Build: {build}. The source can be newer.\n- Seen: {} times",
        fault.count
    );
    let mut list = |title: &str, items: &[String]| {
        if !items.is_empty() {
            let items: String = items.iter().map(|item| format!("\n  {item}")).collect();
            let _ = write!(report, "\n- {title}:{items}");
        }
    };
    list("Operations that ran, from the outside to the inside", spans);
    list("Last actions of the user, from the oldest", trail);
    list("Backtrace", backtrace);
    let slow = SLOW.iter().any(|prefix| code.starts_with(prefix));
    let values = Values::default().with("report", report).flag("crash", *crash);
    values.flag("memory", trace::anomaly::is_anomaly(code)).flag("slow", slow)
}

/// The codes of a moment where the user waits. Their place is the code that measures the time.
const SLOW: [&str; 5] =
    ["window.slow_frame", "window.slow_start", "window.slow_opening", "engine.slow_answer", "trace.slower"];

/// `None` if the user opened the thread without a correction.
fn cure(fault: &Fault) -> Option<Values> {
    let cure = fault.cure.as_ref()?;
    let fence = fence(&cure.diff);
    let values = Values::default()
        .with("code", &fault.last.code)
        .with("cause", &cure.cause)
        .with("change", &cure.change)
        .with("test", &cure.test)
        .with("diff", format!("{fence}diff\n{}\n{fence}", cure.diff.trim_end()));
    Some(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fault() -> Fault {
        Fault {
            id: "store.commit@store/src/lib.rs".into(),
            last: FaultReport {
                code: "store.commit".into(),
                message: "The commit failed".into(),
                crash: false,
                process: Process::Engine,
                file: "crates/store/src/lib.rs".into(),
                line: 70,
                build: "0.1.0".into(),
                spans: vec!["brain.decide".into(), "store.commit".into()],
                trail: vec!["send".into()],
                backtrace: Vec::new(),
                thread: None,
                count: 1,
                at: Timestamp(1),
            },
            count: 4,
            first_at: Timestamp(1),
            first_build: "0.1.0".into(),
            state: FaultState::New,
            cure: None,
            studied_at: None,
            thread: None,
            verdict: None,
        }
    }

    #[test]
    fn a_study_has_the_place_and_what_ran() {
        let text = prompts::template::render(prompts::STUDY.text, &study(&fault())).unwrap();
        let parts = ["`store.commit`", "line 70", "Seen: 4 times", "  brain.decide\n  store.commit"];
        for part in parts.into_iter().chain(["classify_error", "propose_fix"]) {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert!(!text.contains("Backtrace"), "an empty list does not show");
        assert!(text.contains("what calls it") && !text.contains("never releases"));
    }

    #[test]
    fn a_study_of_the_memory_looks_for_what_the_process_keeps() {
        let mut memory = fault();
        memory.last.code = "memory.rise.window".into();
        let text = prompts::template::render(prompts::STUDY.text, &study(&memory)).unwrap();
        assert!(text.starts_with("Study the memory of this app"), "{text}");
        assert!(text.contains("never releases") && !text.contains("what calls it"), "{text}");
    }

    #[test]
    fn a_study_of_a_slow_moment_looks_for_the_work_on_its_path() {
        let mut slow = fault();
        slow.last.code = "window.slow_frame.thread".into();
        let text = prompts::template::render(prompts::STUDY.text, &study(&slow)).unwrap();
        assert!(text.contains("measures the time") && !text.contains("what calls it"), "{text}");
        assert!(!text.contains("never releases"), "{text}");
    }

    #[test]
    fn a_fence_is_longer_than_the_ones_in_the_text() {
        assert_eq!(fence("let a = 1;"), "```");
        assert_eq!(fence("```rust\n````"), "`````");
    }

    #[test]
    fn a_block_that_came_back_is_not_in_the_note() {
        let block = |path: &str, line, back| Origin::Restored {
            checkpoint: "cp_1".into(),
            files: 1,
            block: Some(RevertedBlock {
                repo: "repo_a".into(),
                path: path.into(),
                line,
                context: if line == 12 { "fn you()".into() } else { String::new() },
                back,
            }),
        };
        // The newest first, as the thread gives them.
        let recent =
            [block("a.rs", 40, true), block("b.rs", 3, false), block("a.rs", 12, false), block("a.rs", 40, false)];
        assert_eq!(taken_blocks(&recent), "`a.rs:12` (fn you()), `b.rs:3`");
        assert_eq!(taken_blocks(&[block("a.rs", 40, true), block("a.rs", 40, false)]), "");
    }
}
