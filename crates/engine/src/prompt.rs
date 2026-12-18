//! The message that Claude receives for a turn.

use crate::{Engine, Shared, failed, forge, not_found};
use claude::Image;
use prompts::{Original, Values, template};
use protocol::*;
use std::fmt::Write as _;

/// The events between two messages that the search for them reads.
const NOTES: u32 = 12;

#[derive(Default)]
pub struct Message {
    pub text: String,
    pub images: Vec<Image>,
}

pub async fn compose(engine: &Shared, thread: &Thread, turn: &Turn) -> Result<Message, Refusal> {
    let scope = engine.scope(thread);
    let mut message = Message { text: notes(engine, thread, turn).await?, images: Vec::new() };
    let text = match &turn.origin {
        Origin::You => you(engine, turn, &mut message.images).await?,
        Origin::Objective { objective } => objective_text(engine, objective)?,
        Origin::Fix { message } => fix_text(engine, message)?,
        Origin::Fresh { .. } => engine.write(&prompts::FRESH, scope.as_deref(), &fresh(&turn.text))?,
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
    let restored: u32 = recent.iter().map(|o| if let Origin::Restored { files, .. } = o { *files } else { 0 }).sum();
    let restored = if restored > 0 { restored.to_string() } else { String::new() };
    if [&joined, &detached, &restored].into_iter().all(String::is_empty) {
        return Ok(String::new());
    }
    let values = Values::default().with("joined", joined).with("detached", detached).with("restored", restored);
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

fn fresh(summary: &str) -> Values {
    Values::default().with("summary", format!("<summary>\n{}\n</summary>", summary.trim()))
}

async fn you(engine: &Engine, turn: &Turn, images: &mut Vec<Image>) -> Result<String, Refusal> {
    let mut skills = Vec::new();
    let mut attached = String::new();
    for attachment in &turn.attachments {
        match attachment {
            Attachment::Skill { name } => skills.push(format!("`{name}`")),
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
    engine.write(&prompts::MESSAGE, scope.as_deref(), &values)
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
pub fn review(
    engine: &Engine,
    pull: &Pull,
    objectives: &[Objective],
    repos: &[RepoId],
    once: Option<&str>,
) -> Result<String, Refusal> {
    let values = {
        let state = engine.state();
        let repos: Vec<Repo> = repos.iter().filter_map(|id| state.repos.get(id)).cloned().collect();
        review::objectives::values(pull, objectives, &repos, &state.settings.review)
    };
    match once {
        Some(text) => template::render(text, &values)
            .map_err(|problem| Refusal::new(RefusalCode::Invalid, format!("The text has an error at {problem}"))),
        None => engine.write(&prompts::REVIEW, Some(&pull.slug), &values),
    }
}

fn objective_text(engine: &Engine, id: &ObjectiveId) -> Result<String, Refusal> {
    let objective = engine.state().objectives.get(id).cloned();
    let objective = objective.ok_or_else(|| not_found("this objective does not exist"))?;
    let pull = engine.pull(&objective.pull)?;
    let (repos, once) = (objective.repos.clone(), objective.prompt.clone());
    review(engine, &pull, &[objective], &repos, once.as_deref())
}

fn fix_text(engine: &Engine, id: &MessageId) -> Result<String, Refusal> {
    let message = engine.state().messages.get(id).cloned();
    let message = message.ok_or_else(|| not_found("this message does not exist"))?;
    let pull = engine.pull(&message.pull)?;
    engine.write(&prompts::FIX, Some(&pull.slug), &review::prompt::fix(&message, &pull))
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
    Values::default().with("report", report).flag("crash", *crash).flag("memory", trace::anomaly::is_anomaly(code))
}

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
            state: FaultState::New,
            cure: None,
            studied_at: None,
            thread: None,
        }
    }

    #[test]
    fn a_study_has_the_place_and_what_ran() {
        let text = template::render(prompts::STUDY.text, &study(&fault())).unwrap();
        for part in ["`store.commit`", "line 70", "Seen: 4 times", "  brain.decide\n  store.commit", "propose_fix"] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert!(!text.contains("Backtrace"), "an empty list does not show");
        assert!(text.contains("what calls it") && !text.contains("never releases"));
    }

    #[test]
    fn a_study_of_the_memory_looks_for_what_the_process_keeps() {
        let mut memory = fault();
        memory.last.code = "memory.rise.window".into();
        let text = template::render(prompts::STUDY.text, &study(&memory)).unwrap();
        assert!(text.starts_with("Study the memory of this app"), "{text}");
        assert!(text.contains("never releases") && !text.contains("what calls it"), "{text}");
    }

    #[test]
    fn a_fence_is_longer_than_the_ones_in_the_text() {
        assert_eq!(fence("let a = 1;"), "```");
        assert_eq!(fence("```rust\n````"), "`````");
    }
}
