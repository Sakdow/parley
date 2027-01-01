//! What the engine does with the disk and with other programs: here, with a false disk and false programs.

use crate::{Demo, Later};
use core_logic::{Fact, Input};
use protocol::{wire::FromEngine, *};
use std::time::Duration;

type Answer = (Vec<FromEngine>, Result<(), Refusal>);

/// The time that a server of Claude takes to start.
const STARTS: Duration = Duration::from_millis(800);
/// The time that the user takes in the browser.
const SIGN_IN: Duration = Duration::from_millis(1_500);

fn is_sign_in(later: &Later) -> bool {
    match later {
        Later::Fact(fact) => matches!(**fact, Fact::SignedIn { .. }),
        Later::Live(live) => matches!(**live, Live::Claude(_)),
    }
}

fn language(repo: &RepoId, language: &str, state: LanguageState) -> FromEngine {
    let server = LanguageServer { repo: repo.clone(), language: language.into(), state };
    FromEngine::Live(Live::Language(server))
}

impl Demo {
    /// `None` if the command changes the state, so `core` decides.
    pub(crate) fn outside(&mut self, command: &Command) -> Option<Answer> {
        Some(match command {
            Command::WriteFile { repo, path, text, base } => match self.disk.write(path, text, base) {
                Ok(()) => {
                    let mut frames = self.written(repo, vec![path.clone()]);
                    if let Ok(FileText { repo, path, hash, changed, .. }) = self.disk.file(repo.clone(), path.clone()) {
                        frames
                            .insert(0, FromEngine::Live(Live::FileSaved { repo, path, hash, changed, merged: false }));
                    }
                    (frames, Ok(()))
                }
                Err(refusal) => (Vec::new(), Err(refusal)),
            },
            Command::ApplyEdits { repo, edits } => {
                let paths = self.disk.apply(edits);
                (self.written(repo, paths), Ok(()))
            }
            Command::SavePrompt { key, repo, text } => self.set_prompt(key, repo.as_ref(), Some(text)),
            Command::ResetPrompt { key, repo } => self.set_prompt(key, repo.as_ref(), None),
            Command::CreateFolder { repo, path } => match self.disk.create_folder(path) {
                Ok(()) => (self.written(repo, vec![path.clone()]), Ok(())),
                Err(refusal) => (Vec::new(), Err(refusal)),
            },
            Command::RemoveEntry { repo, path } => {
                self.disk.remove(path);
                (self.written(repo, vec![path.clone()]), Ok(()))
            }
            Command::RestoreEntry { repo, path } => match self.disk.restore(path) {
                Ok(()) => (self.written(repo, vec![path.clone()]), Ok(())),
                Err(refusal) => (Vec::new(), Err(refusal)),
            },
            Command::MoveEntry { repo, from, to } => match self.disk.rename(from, to) {
                Ok(()) => (self.written(repo, vec![from.clone(), to.clone()]), Ok(())),
                Err(refusal) => (Vec::new(), Err(refusal)),
            },
            Command::EditFile { .. } => (Vec::new(), Ok(())),
            Command::AddCopy { .. } | Command::RemoveCopy { .. } | Command::UpdateCopy { .. } => {
                return self.change_copies(command);
            }
            Command::CheckClaude => {
                let Some(health) = self.twist.check.take() else { return Some((Vec::new(), Ok(()))) };
                self.claude = health.clone();
                (vec![FromEngine::Live(Live::Claude(health))], Ok(()))
            }
            Command::SignIn => {
                let signed = ClaudeHealth { login: Login::Fine, ..self.claude.clone() };
                self.after(SIGN_IN, Later::Live(Box::new(Live::Claude(signed))));
                self.after(SIGN_IN, Later::Fact(Box::new(Fact::SignedIn { since: Timestamp(0) })));
                (self.set_login(Login::Waiting), Ok(()))
            }
            Command::CancelSignIn => {
                self.later.retain(|(_, later)| !is_sign_in(later));
                (self.set_login(Login::Out), Ok(()))
            }
            Command::CheckSetup => (vec![FromEngine::Live(Live::Setup(self.setup.clone()))], Ok(())),
            Command::CheckUpdate => self.look_for_update(self.state.settings.update.automatic),
            Command::InstallUpdate => self.look_for_update(true),
            Command::FixChecks { thread, turn, pull } => match self.checks_text(pull) {
                Ok(text) => {
                    let (thread, turn, attachments) = (thread.clone(), turn.clone(), Vec::new());
                    let outgoing = Outgoing { thread, turn, text, attachments, when: SendWhen::default() };
                    return Some(self.decide(Input::Command(Command::Send(outgoing))));
                }
                Err(refusal) => (Vec::new(), Err(refusal)),
            },
            Command::AddressPull { pull, workspace, turn } => {
                let (mut news, treated) = self
                    .decide(Input::Command(Command::TreatPull { pull: pull.clone(), workspace: workspace.clone() }));
                let thread = self.state.pulls.get(pull).and_then(|pull| pull.review.joined.clone());
                let (Ok(()), Some(thread)) = (&treated, thread) else { return Some((news, treated)) };
                let text = self.treat_text(pull);
                let (turn, attachments, when) = (turn.clone(), Vec::new(), SendWhen::default());
                let (more, sent) =
                    self.decide(Input::Command(Command::Send(Outgoing { thread, turn, text, attachments, when })));
                news.extend(more);
                (news, sent)
            }
            Command::SetIdentity { name, email } => match commit_identity(name, email) {
                Some((name, email)) => {
                    self.set_need(&Need::Identity, SetupState::Ready { found: format!("{name} <{email}>") })
                }
                None => (Vec::new(), Err(Refusal::new(RefusalCode::Invalid, "write a name and an email"))),
            },
            Command::Reload { thread } => match &self.twist.no_reload {
                Some(refusal) => (Vec::new(), Err(refusal.clone())),
                None => {
                    self.reloads.insert(thread.clone(), None);
                    (Vec::new(), Ok(()))
                }
            },
            Command::InstallLanguage { repo, language } => self.install(repo, language),
            Command::RunTest { repo, test } => {
                let live = |state: TestState| Live::Test {
                    repo: repo.clone(),
                    path: test.path.clone(),
                    line: test.line,
                    state,
                };
                let end = if test.name.contains("without a part number") {
                    let output =
                        "AssertionError: expected undefined to be 'One part'\n    at search/db.test.ts:51:30\n";
                    TestState::Failed { ms: 12, output: output.into() }
                } else {
                    TestState::Passed { ms: 38 }
                };
                self.after(Duration::from_millis(400), Later::Live(Box::new(live(end))));
                (vec![FromEngine::Live(live(TestState::Running))], Ok(()))
            }
            Command::Debug { repo, action } => {
                let live = Live::Debug { repo: repo.clone(), state: self.debugger.act(action) };
                if matches!(action, DebugAction::Start { .. }) {
                    let state = DebugState { running: true, ..DebugState::default() };
                    self.after(Duration::from_millis(300), Later::Live(Box::new(live)));
                    return Some((vec![FromEngine::Live(Live::Debug { repo: repo.clone(), state })], Ok(())));
                }
                (vec![FromEngine::Live(live)], Ok(()))
            }
            _ => return None,
        })
    }

    /// The state of the language server, each time that a window reads a file.
    pub(crate) fn language(&self, repo: &RepoId) -> Option<FromEngine> {
        self.twist.server.clone().map(|state| language(repo, "TypeScript", state))
    }

    fn install(&mut self, repo: &RepoId, name: &str) -> Answer {
        let before = self.twist.server.clone().unwrap_or(LanguageState::Stopped);
        if let Some(reason) = &self.twist.no_install {
            let refusal = Refusal::new(RefusalCode::Failed, reason.clone());
            let states = [LanguageState::Installing, before];
            return (states.map(|state| language(repo, name, state)).into(), Err(refusal));
        }
        let first = match before {
            LanguageState::Crashed { .. } => LanguageState::Starting,
            _ => LanguageState::Installing,
        };
        let loading = LanguageState::Loading { detail: "Indexing 45/104".into(), percent: Some(43) };
        let steps = [(900, LanguageState::Starting), (1_200, loading), (2_400, LanguageState::Ready { warning: None })];
        for (ms, state) in steps {
            let server = LanguageServer { repo: repo.clone(), language: name.into(), state };
            self.after(Duration::from_millis(ms), Later::Live(Box::new(Live::Language(server))));
        }
        self.twist.server = None;
        let need = self
            .setup
            .iter()
            .map(|item| &item.need)
            .find(|need| matches!(need, Need::Language { language, .. } if language == name))
            .cloned();
        let mut frames = vec![language(repo, name, first)];
        if let Some(need) = need {
            frames.extend(self.set_need(&need, SetupState::Ready { found: String::new() }).0);
        }
        (frames, Ok(()))
    }

    fn set_need(&mut self, need: &Need, state: SetupState) -> Answer {
        for item in self.setup.iter_mut().filter(|item| item.need == *need) {
            item.state = state.clone();
        }
        (vec![FromEngine::Live(Live::Setup(self.setup.clone()))], Ok(()))
    }

    fn set_login(&mut self, login: Login) -> Vec<FromEngine> {
        self.claude.login = login;
        vec![FromEngine::Live(Live::Claude(self.claude.clone()))]
    }

    /// The message that starts the process of Claude starts its servers too.
    pub(crate) fn sent(&mut self, thread: &ThreadId) {
        if let Some(start) = self.reloads.get_mut(thread) {
            start.get_or_insert(self.now);
        }
    }

    /// A server that was down starts, then it works.
    pub(crate) fn start_servers(&self, thread: &ThreadId, servers: &mut [Server]) {
        let Some(Some(start)) = self.reloads.get(thread) else { return };
        let status = if self.now.since(*start) < STARTS { ServerStatus::Pending } else { ServerStatus::Connected };
        for server in servers.iter_mut().filter(|server| matches!(server.status, ServerStatus::Failed { .. })) {
            server.status = status.clone();
        }
    }

    pub(crate) fn problems(&self, repo: RepoId, path: String) -> FromEngine {
        let problems = self.disk.problems(&repo, &path);
        FromEngine::Live(Live::Problems { repo, path, problems })
    }

    pub(crate) fn written(&self, repo: &RepoId, paths: Vec<String>) -> Vec<FromEngine> {
        let mut frames: Vec<_> = paths.iter().map(|path| self.problems(repo.clone(), path.clone())).collect();
        frames.push(FromEngine::Live(Live::FilesChanged { repo: repo.clone(), paths }));
        frames
    }
}
