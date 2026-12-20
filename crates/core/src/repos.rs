//! A repository whose folder moved. The threads, the maintainer and a message that did not leave follow it.

use crate::*;
use std::path::Path;

impl Draft<'_> {
    /// Git read a repository again. The id stays, and so does the parent, which only an opening finds.
    pub fn repo_read(&mut self, repo: Repo) -> Result<(), Refusal> {
        let old = self.repo(&repo.id)?;
        if old.path != repo.path {
            let other = self.state.repos.values().find(|r| r.path == repo.path && r.id != repo.id);
            if let Some(other) = other {
                let detail = format!("{} is already the repository {}", repo.path.display(), other.name);
                return Err(Refusal::new(RefusalCode::Invalid, detail));
            }
            self.follow_folder(&old.path, &repo.path)?;
        }
        let repo = Repo { parent: old.parent.clone(), root: repo.root.or(old.root.clone()), ..repo };
        if repo != old {
            self.put(Change::Repo(repo));
        }
        Ok(())
    }

    fn follow_folder(&mut self, from: &Path, to: &Path) -> Result<(), Refusal> {
        let moved: Vec<ThreadId> = self
            .state
            .threads
            .values()
            .filter(|t| t.cwd.as_deref().is_some_and(|cwd| cwd.starts_with(from)))
            .map(|t| t.id.clone())
            .collect();
        for id in moved {
            let mut thread = self.thread(&id)?;
            if let Some(cwd) = thread.cwd.take() {
                thread.cwd = Some(cwd.strip_prefix(from).map_or_else(|_| to.to_path_buf(), |rest| to.join(rest)));
            }
            // Claude Code keeps a conversation for one folder: the process starts again in the new one.
            self.run(Effect::Reconfigure { thread: id.clone() });
            self.put(Change::Thread(thread));
            self.send_again(&id)?;
        }
        let mut settings = self.settings();
        if let Some(maintainer) = &mut settings.maintainer
            && let Ok(rest) = maintainer.source.strip_prefix(from)
        {
            maintainer.source = to.join(rest);
            self.put(Change::Settings(settings.into()));
        }
        Ok(())
    }

    /// The last message of the thread did not leave. It leaves now, in its place in the thread.
    fn send_again(&mut self, id: &ThreadId) -> Result<(), Refusal> {
        let last = self.state.turns.values().filter(|t| &t.thread == id).max_by_key(|t| t.index).map(|t| t.id.clone());
        let Some(turn) = last.and_then(|last| self.turn(&last).ok()) else { return Ok(()) };
        if !matches!(turn.failure, Some(TurnFailure::NotSent(_))) || self.running_turn(id).is_some() {
            return Ok(());
        }
        self.put(Change::Turn(Turn { state: TurnState::Queued, failure: None, ended_at: None, sent: false, ..turn }));
        self.start_next(id)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

    use super::*;
    use protocol::fixtures::*;
    use std::path::PathBuf;

    struct Moved {
        state: State,
        ids: IdGen,
    }

    impl Moved {
        /// A thread whose message did not leave because the folder of its repository is gone.
        fn new() -> Self {
            let mut state = State::default();
            state.apply(&Change::Repo(repo("repo", "/code/old")));
            let thread = Thread { cwd: Some("/code/old/app".into()), ..thread("a") };
            let refusal = Refusal::new(RefusalCode::NotFound, "the folder /code/old/app does not exist");
            let failed = Turn {
                state: TurnState::Failed { reason: String::new() },
                failure: Some(TurnFailure::NotSent(refusal)),
                ended_at: Some(Timestamp(5)),
                ..turn("t", &thread, 0)
            };
            state.apply(&Change::Thread(thread));
            state.apply(&Change::Turn(failed));
            let maintainer = Maintainer {
                on: true,
                workspace: "ws".into(),
                source: "/code/old".into(),
                repo: Some("repo".into()),
                thread: None,
                per_hour: 4,
            };
            let settings = Settings { maintainer: Some(maintainer), ..Settings::default() };
            state.apply(&Change::Settings(settings.into()));
            Self { state, ids: IdGen::sequence() }
        }

        fn read(&mut self, repo: Repo) -> Decided {
            let outcome = decide(
                &self.state,
                Input::Fact(Fact::RepoRead { repo }),
                &mut Context { now: Timestamp(10), ids: &mut self.ids },
            )?;
            for change in &outcome.changes {
                self.state.apply(change);
            }
            Ok(outcome)
        }
    }

    #[test]
    fn the_threads_and_the_maintainer_follow_a_folder_that_moved() {
        let mut moved = Moved::new();
        let outcome = moved.read(repo("repo", "/code/new")).unwrap();
        assert_eq!(moved.state.repos[&"repo".into()].path, PathBuf::from("/code/new"));
        assert_eq!(moved.state.threads[&"a".into()].cwd, Some(PathBuf::from("/code/new/app")));
        assert_eq!(moved.state.settings.maintainer.unwrap().source, PathBuf::from("/code/new"));
        let turn = &moved.state.turns[&"t".into()];
        assert_eq!((turn.state.clone(), turn.failure.clone()), (TurnState::Running, None), "the message leaves");
        assert!(outcome.effects.iter().any(|e| matches!(e, Effect::Prompt { turn, .. } if turn.as_str() == "t")));
        assert!(outcome.effects.iter().any(|e| matches!(e, Effect::Reconfigure { .. })), "Claude starts again");
    }

    #[test]
    fn a_folder_that_is_already_another_repository_is_refused() {
        let mut moved = Moved::new();
        moved.state.apply(&Change::Repo(repo("other", "/code/new")));
        assert_eq!(moved.read(repo("repo", "/code/new")).unwrap_err().code, RefusalCode::Invalid);
        assert_eq!(moved.state.threads[&"a".into()].cwd, Some(PathBuf::from("/code/old/app")));
    }

    #[test]
    fn a_read_in_the_same_folder_keeps_the_first_commit_and_sends_nothing() {
        let mut moved = Moved::new();
        let with_root = Repo { root: Some("abc".into()), ..repo("repo", "/code/old") };
        moved.read(with_root).unwrap();
        let outcome = moved.read(repo("repo", "/code/old")).unwrap();
        assert!(outcome.changes.is_empty() && outcome.effects.is_empty());
        assert_eq!(moved.state.repos[&"repo".into()].root.as_deref(), Some("abc"));
        assert!(matches!(moved.state.turns[&"t".into()].state, TurnState::Failed { .. }));
    }
}
