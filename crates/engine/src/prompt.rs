//! The message that Claude receives for a turn.

mod earlier;

pub use earlier::{cleared, clears, is_command, is_local, takes_notes};

use crate::{
    Engine, Shared,
    brief::{self, Brief, Moment},
    failed, forge, not_found, works,
};
use claude::Image;
use prompts::{Original, Values};
use protocol::*;
use std::fmt::Write as _;

/// The turns where the call of a subagent that a post names can be.
const AGENT_TURNS: u32 = 40;

#[derive(Default)]
pub struct Message {
    pub text: String,
    pub images: Vec<Image>,
    /// The state of the subject that Claude knows after this message. `None` when nothing changes.
    pub read: Option<String>,
    /// The conversation does not need the earlier exchanges after this message.
    pub fills: bool,
    /// The user wrote it and waits for an answer.
    pub asks: bool,
}

/// When Claude Code lost the conversation, the message has the last exchanges of the thread.
pub async fn compose(engine: &Shared, thread: &Thread, turn: &Turn, moment: &Moment) -> Result<Message, Refusal> {
    let scope = engine.scope(thread);
    let mut images = Vec::new();
    // Claude Code runs some commands itself, so Claude would not read the exchanges.
    let recap = moment.recap && !earlier::is_local(turn);
    let mut brief = if takes_notes(turn) {
        brief::before(engine, thread, turn, moment).await?
    } else {
        // Claude forgets what it knows when the conversation ends.
        Brief { read: clears(turn).then(String::new), ..Brief::default() }
    };
    let text = match &turn.origin {
        Origin::You => {
            let text = you(engine, turn, &mut images).await?;
            works::message(engine, thread, turn, &text)?.unwrap_or(text)
        }
        // A new process did not get the message of the Claude app, so the app gives it.
        Origin::Remote => turn.text.clone(),
        Origin::Review { .. } => {
            let pass = brief::pass(engine, thread, turn, moment).await?;
            brief.read = pass.read;
            pass.text
        }
        Origin::Fix { message } => fix_text(engine, thread, message).await?,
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
    let earlier = earlier::text(engine, thread, turn, recap).await?;
    let about = match brief.text.trim() {
        "" => earlier,
        about => format!("{about}\n\n{earlier}"),
    };
    // Claude Code reads a command only at the start of the message.
    let text = if text.starts_with('/') { format!("{text}\n\n{about}").trim_end().to_owned() } else { about + &text };
    let fills = recap || clears(turn) || thread.session.is_none();
    let is_start = turn.step.is_some() && turn.text.is_empty() && turn.attachments.is_empty();
    let asks = matches!(turn.origin, Origin::You | Origin::Post { .. }) && !is_start;
    Ok(Message { text, images, read: brief.read, fills, asks })
}

/// What Claude reads when the user changes the answer of a question. `None` if the user took the new answer back.
pub fn answer_changed(engine: &Engine, decision: &Decision) -> Result<Option<String>, Refusal> {
    let (Some((question, _, _)), Some(next)) = (decision.question(), &decision.next) else { return Ok(None) };
    let before = decision.answer.as_ref().map(|answer| decision.words(answer)).unwrap_or_default();
    let values =
        Values::default().with("question", question).with("before", before).with("after", decision.words(&next.answer));
    let thread = decision.thread.as_ref().and_then(|thread| engine.thread(thread).ok());
    let scope = thread.and_then(|thread| engine.scope(&thread));
    engine.write(&prompts::ANSWER_CHANGED, scope.as_deref(), &values).map(Some)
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

/// A post of the user in the team that no working agent reads.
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

fn fresh(summary: &str) -> Values {
    Values::default().with("summary", format!("<summary>\n{}\n</summary>", summary.trim()))
}

async fn you(engine: &Engine, turn: &Turn, images: &mut Vec<Image>) -> Result<String, Refusal> {
    for attachment in &turn.attachments {
        if let Attachment::Image { path } = attachment {
            images.push(Image::read(path).await.map_err(failed)?);
        }
    }
    written(engine, turn, false)
}

/// The words of the user, with the place of what they attached. `images`: the images do not go with the text, so it has
/// their place too.
pub(crate) fn written(engine: &Engine, turn: &Turn, images: bool) -> Result<String, Refusal> {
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
            Attachment::Lines { repo, path, from, to, text, old, comment } => {
                let place = place(engine, &turn.thread, repo, path)?;
                let fence = fence(text);
                let comment = comment.as_ref().and_then(|id| engine.state().messages.get(id).cloned());
                let is_gone = comment.as_ref().is_some_and(|comment| comment.state == MessageState::Lost);
                if let Some(comment) = &comment {
                    let _ = writeln!(attached, "- This comment of the review:\n{}", review::point(comment));
                }
                let when = match (is_gone, old) {
                    (true, _) => " when the comment was written. The pull request does not have this line any more",
                    (_, true) => " before the change. The change removed them",
                    _ => "",
                };
                let _ = writeln!(attached, "- `{place}`, lines {from} to {to}{when}:\n{fence}\n{text}\n{fence}");
            }
            Attachment::Image { .. } if !images => {}
            Attachment::Path { path } | Attachment::Image { path } => {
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

async fn fix_text(engine: &Shared, thread: &Thread, id: &MessageId) -> Result<String, Refusal> {
    let message = engine.state().messages.get(id).cloned();
    let message = message.ok_or_else(|| not_found("this message does not exist"))?;
    let pull = engine.pull(&message.pull)?;
    let values = review::prompt::fix(&message, &pull).with("folder", brief::place(engine, thread, &pull).await?);
    engine.write(&prompts::FIX, Some(&pull.slug), &values)
}

/// The message that asks Claude to correct the checks of a pull request that failed.
pub async fn checks_text(engine: &Shared, thread: &ThreadId, id: &PullId) -> Result<String, Refusal> {
    let pull = engine.pull(id)?;
    let checks = pull.checks.as_ref().map(|checks| checks.all.as_slice()).unwrap_or_default();
    if !checks.iter().any(|check| check.state == CheckState::Failure) {
        return Err(Refusal::new(RefusalCode::Invalid, "no check of this pull request failed"));
    }
    let folder = settled_place(engine, thread, &pull).await?;
    let disk = forge::on_disk(engine, thread, &pull, None).await;
    let values = review::prompt::checks(&pull, Some(&disk)).with("folder", folder);
    engine.write(&prompts::CHECKS, Some(&pull.slug), &values)
}

/// Where the code of a pull request is. Empty for a conversation that did not start, because its folder is not chosen.
pub async fn settled_place(engine: &Shared, thread: &ThreadId, pull: &Pull) -> Result<String, Refusal> {
    let thread = engine.thread(thread)?;
    if thread.cwd.is_none() { Ok(String::new()) } else { brief::place(engine, &thread, pull).await }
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
}
