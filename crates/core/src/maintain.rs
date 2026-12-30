//! The session that studies the errors of the app. It reads the source and proposes a correction. It
//! writes nothing: a correction goes to a work thread that the user opens.

use crate::*;
use std::{path::PathBuf, time::Duration};

const HOUR: Duration = Duration::from_secs(3600);
const PER_HOUR: u32 = 4;

impl Draft<'_> {
    pub fn link_maintainer(&mut self, workspace: WorkspaceId, source: PathBuf) -> Result<(), Refusal> {
        self.workspace(&workspace)?;
        let repo = self.state.repos.values().find(|r| r.path == source).map(|r| r.id.clone());
        let mut settings = self.settings();
        let per_hour = settings.maintainer.as_ref().map_or(PER_HOUR, |m| m.per_hour);
        settings.maintainer = Some(Maintainer {
            on: true,
            workspace: workspace.clone(),
            source: source.clone(),
            repo: repo.clone(),
            thread: None,
            per_hour,
        });
        self.put(Change::Settings(settings.into()));
        if repo.is_none() {
            self.run(Effect::OpenRepo { workspace, path: source });
        }
        self.study_next()
    }

    /// The source folder is now a repository that the app knows.
    pub fn source_opened(&mut self, repo: &Repo) -> Result<(), Refusal> {
        let mut settings = self.settings();
        let Some(maintainer) = &mut settings.maintainer else { return Ok(()) };
        if maintainer.repo.is_some() || maintainer.source != repo.path {
            return Ok(());
        }
        maintainer.repo = Some(repo.id.clone());
        self.put(Change::Settings(settings.into()));
        self.study_next()
    }

    pub fn unlink_maintainer(&mut self) -> Result<(), Refusal> {
        let mut settings = self.settings();
        let thread = settings.maintainer.take().and_then(|m| m.thread);
        self.put(Change::Settings(settings.into()));
        let studying: Vec<Fault> =
            self.state.faults.values().filter(|f| f.state == FaultState::Studying).cloned().collect();
        for fault in studying {
            self.put(Change::Fault(Fault { state: FaultState::New, studied_at: None, ..fault }));
        }
        match thread {
            Some(thread) if self.thread(&thread).is_ok() => self.archive(&thread),
            _ => Ok(()),
        }
    }

    /// A window changes `on` and `per_hour`. The other fields belong to the engine.
    pub fn maintainer_settings(&self, wanted: Option<&Maintainer>) -> Option<Maintainer> {
        let current = self.state.settings.maintainer.clone()?;
        Some(match wanted {
            Some(wanted) => Maintainer { on: wanted.on, per_hour: wanted.per_hour, ..current },
            None => current,
        })
    }

    pub fn fault_seen(&mut self, report: FaultReport) -> Result<(), Refusal> {
        let id = report.id();
        let count = report.count as u64;
        let fault = match self.fault(&id) {
            Err(_) => Fault {
                id,
                count,
                first_at: report.at,
                first_build: report.build.clone(),
                last: report,
                state: FaultState::New,
                cure: None,
                studied_at: None,
                thread: None,
                verdict: None,
            },
            Ok(old) => {
                let corrected = matches!(old.state, FaultState::Fixing | FaultState::Fixed);
                let came_back = corrected && old.last.build != report.build;
                let old = if came_back {
                    let verdict = old.verdict.filter(|verdict| verdict.by_user);
                    let first_build = report.build.clone();
                    Fault {
                        state: FaultState::New,
                        cure: None,
                        studied_at: None,
                        thread: None,
                        verdict,
                        first_build,
                        ..old
                    }
                } else {
                    old
                };
                Fault { count: old.count + count, last: report, ..old }
            }
        };
        self.put(Change::Fault(fault));
        self.study_next()
    }

    /// Starts the study of the next error if the session is free and under its limit for the hour.
    pub fn study_next(&mut self) -> Result<(), Refusal> {
        let Some(maintainer) = self.settings().maintainer else { return Ok(()) };
        if !maintainer.on || maintainer.repo.is_none() {
            return Ok(());
        }
        let faults = self.faults();
        let busy = faults.iter().any(|f| f.state == FaultState::Studying);
        let since = self.now - HOUR;
        let recent = faults.iter().filter(|f| f.studied_at.is_some_and(|at| at > since)).count();
        if busy || recent >= maintainer.per_hour as usize {
            return Ok(());
        }
        let next = faults
            .iter()
            .filter(|f| f.state == FaultState::New && !is_own(f, &maintainer))
            .max_by_key(|f| (f.last.crash, f.is_new(), f.count, f.last.at))
            .map(|f| f.id.clone());
        match next {
            Some(fault) => self.study(&fault),
            None => Ok(()),
        }
    }

    pub fn study(&mut self, id: &FaultId) -> Result<(), Refusal> {
        let fault = self.fault(id)?;
        let mut settings = self.settings();
        let Some(maintainer) = &mut settings.maintainer else {
            return Err(Refusal::new(RefusalCode::NotConfigured, "link the source of the app first"));
        };
        let Some(repo) = maintainer.repo.clone() else {
            return Err(wrong_state("the source folder is not open yet"));
        };
        if fault.state == FaultState::Studying {
            return Ok(());
        }
        let thread = match maintainer.thread.as_ref().map(|id| self.thread(id)) {
            Some(Ok(thread)) if !thread.archived => thread,
            _ => {
                let thread = self.new_thread(NewThread {
                    id: self.id(),
                    workspace: maintainer.workspace.clone(),
                    subjects: vec![Subject::Repo { repo }],
                    mode: Mode::Auto,
                    model: None,
                    effort: None,
                });
                let thread = Thread { kind: ThreadKind::Maintain, title: "maintainer".into(), ..thread };
                maintainer.thread = Some(thread.id.clone());
                self.put(Change::Settings(settings.into()));
                self.put(Change::Thread(thread.clone()));
                thread
            }
        };
        let text = format!("{} · {}:{}", fault.last.code, fault.last.file, fault.last.line);
        let verdict = fault.verdict.clone().filter(|verdict| verdict.by_user);
        let studying = FaultState::Studying;
        self.put(Change::Fault(Fault { state: studying, studied_at: Some(self.now), cure: None, verdict, ..fault }));
        let turn = self.id();
        self.start_turn(thread, turn, Origin::Fault { fault: id.clone() }, text, Vec::new(), SendWhen::AfterTurn)
    }

    /// A study lasts as long as its session works on it, in a turn or in the background.
    pub fn study_ended(&mut self, thread: &ThreadId) -> Result<(), Refusal> {
        if self.thread(thread)?.kind != ThreadKind::Maintain || !self.open_turns(thread).is_empty() {
            return Ok(());
        }
        self.settle_launched(thread)?;
        if self.thread(thread)?.launched > 0 {
            return Ok(());
        }
        if let Some(fault) = self.faults().into_iter().find(|f| f.state == FaultState::Studying) {
            let found = fault.cure.is_some();
            let id = fault.id.clone();
            self.put(Change::Fault(Fault { state: FaultState::Studied, ..fault }));
            if found && let Some(maintainer) = self.settings().maintainer {
                let thread = Some(thread.clone());
                self.ask(maintainer.workspace, thread, None, DecisionKind::FaultStudied { fault: id });
            }
        }
        self.study_next()
    }

    /// The error that the thread studies. Claude also goes on with a study in a turn that it starts alone.
    pub fn studied_in(&self, thread: &ThreadId) -> Option<FaultId> {
        if let Some(Origin::Fault { fault }) = self.running_turn(thread).map(|turn| turn.origin) {
            return Some(fault);
        }
        let maintains = self.thread(thread).is_ok_and(|thread| thread.kind == ThreadKind::Maintain);
        let studying = self.faults().into_iter().find(|fault| fault.state == FaultState::Studying);
        studying.filter(|_| maintains).map(|fault| fault.id)
    }

    pub fn fix_fault(&mut self, id: &FaultId, thread: ThreadId) -> Result<(), Refusal> {
        let fault = self.fault(id)?;
        let Some(cure) = fault.cure.clone() else { return Err(wrong_state("this error has no correction yet")) };
        let maintainer = self.settings().maintainer;
        let Some((maintainer, repo)) = maintainer.and_then(|m| m.repo.clone().map(|r| (m, r))) else {
            return Err(Refusal::new(RefusalCode::NotConfigured, "link the source of the app first"));
        };
        let work = self.new_thread(NewThread {
            id: thread,
            workspace: maintainer.workspace,
            subjects: vec![Subject::Repo { repo }],
            mode: Mode::Auto,
            model: None,
            effort: None,
        });
        self.close_fault_notices(id);
        self.put(Change::Fault(Fault { state: FaultState::Fixing, thread: Some(work.id.clone()), ..fault }));
        let turn = self.id();
        let work = Thread { title: thread::title_from(&cure.change), ..work };
        self.start_turn(work, turn, Origin::Cure { fault: id.clone() }, cure.change, Vec::new(), SendWhen::Now)
    }

    pub fn refuse_fix(&mut self, id: &FaultId) -> Result<(), Refusal> {
        let fault = self.fault(id)?;
        let Some(cure) = fault.cure.clone().filter(|_| fault.state == FaultState::Studied) else {
            return Err(wrong_state("no correction waits for an answer"));
        };
        let mut verdict = fault.verdict.clone();
        if let Some(verdict) = verdict.as_mut().filter(|verdict| verdict.cause.trim().is_empty()) {
            verdict.cause = cure.cause;
        }
        self.close_fault_notices(id);
        self.put(Change::Fault(Fault { cure: None, verdict, ..fault }));
        Ok(())
    }

    /// An ignored error that has a correction comes back with it.
    pub fn ignore_fault(&mut self, id: &FaultId, ignored: bool) -> Result<(), Refusal> {
        let fault = self.fault(id)?;
        let state = match (ignored, &fault.cure) {
            (true, _) => FaultState::Ignored,
            (false, Some(_)) => FaultState::Studied,
            (false, None) => FaultState::New,
        };
        self.close_fault_notices(id);
        self.put(Change::Fault(Fault { state, ..fault }));
        self.study_next()
    }

    /// The verdict of the user. An error of the app that has no study yet waits for one.
    pub fn classify_fault(&mut self, id: &FaultId, app: bool) -> Result<(), Refusal> {
        let fault = self.fault(id)?;
        let (cause, advice) = fault.verdict.clone().map(|v| (v.cause, v.advice)).unwrap_or_default();
        let verdict = FaultVerdict { app, label: String::new(), cause, advice, by_user: true, at: self.now };
        let studied_without_cure = fault.state == FaultState::Studied && fault.cure.is_none();
        let state = if app && studied_without_cure { FaultState::New } else { fault.state };
        self.put(Change::Fault(Fault { verdict: Some(verdict), state, ..fault }));
        self.study_next()
    }

    pub fn mark_fixed(&mut self, id: &FaultId, fixed: bool) -> Result<(), Refusal> {
        let fault = self.fault(id)?;
        let state = if fixed { FaultState::Fixed } else { FaultState::New };
        self.close_fault_notices(id);
        self.put(Change::Fault(Fault { state, ..fault }));
        self.study_next()
    }

    fn close_fault_notices(&mut self, id: &FaultId) {
        let notices: Vec<Decision> = self
            .state
            .decisions
            .values()
            .filter(|d| matches!(&d.kind, DecisionKind::FaultStudied { fault } if fault == id))
            .cloned()
            .collect();
        for decision in notices {
            let answered_at = Some(self.now);
            self.put(Change::Decision(Decision { answer: Some(Answer::Dismiss), answered_at, ..decision }));
        }
    }

    fn faults(&self) -> Vec<Fault> {
        let mut ids: Vec<FaultId> = self.state.faults.keys().cloned().collect();
        for change in &self.out.changes {
            if let Change::Fault(fault) = change
                && !ids.contains(&fault.id)
            {
                ids.push(fault.id.clone());
            }
        }
        ids.iter().filter_map(|id| self.fault(id).ok()).collect()
    }
}

/// An error that the study itself makes. The study of it can make it again, without end.
fn is_own(fault: &Fault, maintainer: &Maintainer) -> bool {
    fault.last.thread.is_some() && fault.last.thread == maintainer.thread
}
