//! The rules that Claude reads: the app writes the ones that the user accepts and finds the lines that are not true any
//! more.

use crate::{Engine, Shared, blocking, failed, files};
use context::{
    health::{self, History},
    rule,
};
use core_logic::Fact;
use protocol::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

const FILE: &str = "loads.json";
const MONTH: Duration = Duration::from_secs(30 * 24 * 3600);

/// When Claude Code loaded each rule, and the old lines that the user already answered.
pub struct Loads {
    file: PathBuf,
    kept: Mutex<(Kept, bool)>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    since: Timestamp,
    repos: BTreeMap<RepoId, Repository>,
    asked: BTreeSet<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Repository {
    loads: BTreeMap<String, Timestamp>,
    sessions: Vec<Timestamp>,
}

impl Loads {
    pub fn open(folder: &Path) -> Self {
        let file = folder.join(FILE);
        let kept = std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let kept = kept.unwrap_or_else(|| Kept { since: Timestamp::now(), ..Kept::default() });
        Self { file, kept: Mutex::new((kept, false)) }
    }

    fn kept(&self) -> MutexGuard<'_, (Kept, bool)> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn loaded(&self, repos: &[Repo], file: &Path) {
        let mut guard = self.kept();
        for repo in repos {
            let root = repo.path.canonicalize().unwrap_or_else(|_| repo.path.clone());
            let Ok(path) = file.strip_prefix(&repo.path).or_else(|_| file.strip_prefix(&root)) else { continue };
            let known = guard.0.repos.entry(repo.id.base()).or_default();
            known.loads.insert(path.display().to_string(), Timestamp::now());
            guard.1 = true;
        }
    }

    pub fn session(&self, repos: &[Repo]) {
        let mut guard = self.kept();
        for repo in repos {
            let sessions = &mut guard.0.repos.entry(repo.id.base()).or_default().sessions;
            sessions.retain(|at| *at > Timestamp::now() - MONTH);
            sessions.push(Timestamp::now());
        }
        guard.1 = true;
    }

    fn history(&self, repo: &RepoId) -> History {
        let guard = self.kept();
        let known = guard.0.repos.get(repo);
        let now = Timestamp::now();
        History {
            loads: known.map(|known| known.loads.clone()).unwrap_or_default(),
            since: guard.0.since,
            sessions: known.map_or(0, |known| known.sessions.iter().filter(|at| **at > now - MONTH).count() as u32),
            now,
        }
    }

    /// `false` if the user already had this question.
    fn asks(&self, line: &StaleLine) -> bool {
        let key = rule::hash(format!("{}\n{}\n{}\n{:?}", line.repo, line.path, line.text, line.finding).as_bytes());
        let mut guard = self.kept();
        let new = guard.0.asked.insert(key);
        guard.1 |= new;
        new
    }

    pub fn save(&self) {
        let mut guard = self.kept();
        if !guard.1 {
            return;
        }
        let written = serde_json::to_vec(&guard.0).map_err(std::io::Error::from);
        match written.and_then(|bytes| files::replace(&self.file, &bytes)) {
            Ok(()) => guard.1 = false,
            Err(error) => tracing::warn!(%error, "the loads of the rules were not written"),
        }
    }
}

/// Writes a rule that the user accepted. An existing rule with the same name stays, so the new one gets another name.
pub async fn write(engine: &Shared, rule: ProposedRule, text: String) -> Result<(), Refusal> {
    let repo = engine.place(&rule.repo)?;
    let home = engine.options.home.clone();
    let written = blocking(move || {
        let name = rule.path.trim_end_matches(".md").to_string();
        let mut rule = ProposedRule { text, ..rule };
        for number in 2.. {
            let preview = rule::preview(&rule, &repo, &home)?;
            match std::fs::read_to_string(&preview.file) {
                Ok(old) if old == preview.text => return Ok(preview.file),
                Ok(_) if name.ends_with("CLAUDE") => return Err(rule::RuleError::Exists(preview.file)),
                Ok(_) => rule.path = format!("{name}-{number}.md"),
                Err(_) => return rule::write(&rule, &repo, &home, None),
            }
        }
        unreachable!("the loop ends with a free name")
    });
    let file = written.await.map_err(failed)?;
    tracing::info!(file = %file.display(), "a rule was written");
    Ok(())
}

/// Replaces a line that is not true any more. An empty text removes it.
pub async fn fix(engine: &Shared, line: StaleLine, text: String) -> Result<(), Refusal> {
    let repo = engine.place(&line.repo)?;
    let home = engine.options.home.clone();
    blocking(move || {
        let file = match line.path.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => repo.path.join(&line.path),
        };
        let content = std::fs::read_to_string(&file).map_err(failed)?;
        let fixed = replaced(&content, &line, &text).ok_or_else(|| {
            let detail = format!("{} changed since the question. Read it again", line.path);
            Refusal::new(RefusalCode::Changed, detail)
        })?;
        files::replace(&file, fixed.as_bytes()).map_err(failed)
    })
    .await
}

fn replaced(content: &str, line: &StaleLine, text: &str) -> Option<String> {
    let mut lines: Vec<&str> = content.split('\n').collect();
    let index = (line.line as usize).checked_sub(1)?;
    if lines.get(index)?.trim() != line.text.trim() {
        return None;
    }
    if text.trim().is_empty() {
        lines.remove(index);
    } else {
        lines[index] = text.trim_end();
    }
    Some(lines.join("\n"))
}

/// Looks for old lines in the rules of all the open repositories. It reads many files, so it runs one time a day.
#[tracing::instrument(name = "rules.check", skip_all)]
pub async fn check(engine: &Shared) {
    let questions = engine.state().settings.rules.questions as usize;
    if questions == 0 {
        return;
    }
    for (workspace, repo) in open_repos(engine) {
        let history = engine.loads.history(&repo.id);
        let home = engine.options.home.clone();
        let lines = blocking(move || health::check(&home, &repo, &history)).await;
        for line in lines.into_iter().filter(|line| engine.loads.asks(line)).take(questions) {
            engine.brain.tell(Fact::StaleFound { workspace: workspace.clone(), line });
        }
    }
    engine.loads.save();
}

fn open_repos(engine: &Engine) -> Vec<(WorkspaceId, Repo)> {
    let state = engine.state();
    let mut seen = BTreeSet::new();
    let repos = state.workspaces.values().flat_map(|w| w.repos.iter().map(|repo| (w.id.clone(), repo)));
    repos
        .filter(|(_, repo)| seen.insert((*repo).clone()))
        .filter_map(|(workspace, repo)| Some((workspace, state.repos.get(repo)?.clone())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(number: u32, text: &str) -> StaleLine {
        let finding = Finding::MissingFile { name: "src/old.ts".into() };
        StaleLine {
            repo: "r".into(),
            path: "CLAUDE.md".into(),
            line: number,
            text: text.into(),
            finding,
            proposal: None,
        }
    }

    #[test]
    fn only_the_old_line_changes() {
        let content = "# Rules\n\n- See src/old.ts\n- Keep it\n";
        let old = line(3, "- See src/old.ts");
        assert_eq!(replaced(content, &old, "- See src/new.ts\n").unwrap(), "# Rules\n\n- See src/new.ts\n- Keep it\n");
        assert_eq!(replaced(content, &old, "").unwrap(), "# Rules\n\n- Keep it\n");
        assert_eq!(replaced(content, &line(4, "- See src/old.ts"), "x"), None, "the file moved");
        assert_eq!(replaced(content, &line(90, ""), "x"), None);
    }

    #[test]
    fn a_question_comes_one_time_also_after_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let loads = Loads::open(folder.path());
        assert!(loads.asks(&line(3, "a")));
        assert!(!loads.asks(&line(9, "a")), "the line moved");
        loads.save();
        assert!(!Loads::open(folder.path()).asks(&line(3, "a")));
    }

    #[test]
    fn the_loads_count_by_repository() {
        let folder = tempfile::tempdir().unwrap();
        let repo = protocol::fixtures::repo("nodes", folder.path());
        let loads = Loads::open(folder.path());
        loads.session(std::slice::from_ref(&repo));
        loads.loaded(std::slice::from_ref(&repo), &folder.path().join(".claude/rules/a.md"));
        loads.loaded(std::slice::from_ref(&repo), Path::new("/elsewhere/CLAUDE.md"));
        let history = loads.history(&repo.id);
        assert_eq!(history.sessions, 1);
        assert_eq!(history.loads.keys().collect::<Vec<_>>(), [".claude/rules/a.md"]);
    }
}
