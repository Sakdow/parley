//! Small valid objects for the tests of this workspace.

use crate::*;
use std::collections::BTreeMap;

pub fn thread(id: &str) -> Thread {
    Thread {
        id: id.into(),
        workspace: "ws".into(),
        kind: ThreadKind::Work,
        title: "A thread".into(),
        subjects: vec![Subject::Repo { repo: "repo".into() }],
        mode: Mode::Auto,
        model: None,
        effort: None,
        status: ThreadStatus::Idle,
        activity: Activity::Quiet,
        session: None,
        cwd: None,
        muted: Vec::new(),
        fill: None,
        launched: 0,
        asks: Vec::new(),
        agents: Vec::new(),
        helpers: Vec::new(),
        folders: BTreeMap::new(),
        busy_since: None,
        named: false,
        created_at: Timestamp(0),
        updated_at: Timestamp(0),
        archived: false,
        pinned: false,
        branched_from: None,
        work: None,
        draft: None,
        resume_at: None,
        goes_on_at: None,
        tries: 0,
        unseen: Vec::new(),
        left: Vec::new(),
        delivered: None,
        remote: Remote::Off,
    }
}

pub fn todo(id: &str) -> Todo {
    Todo {
        id: id.into(),
        title: "A todo".into(),
        text: String::new(),
        day: None,
        day_set_at: Timestamp(0),
        created_at: Timestamp(0),
        done_at: None,
        thread: None,
        order: 0,
        told: None,
    }
}

pub fn turn(id: &str, thread: &Thread, index: u32) -> Turn {
    Turn {
        id: id.into(),
        thread: thread.id.clone(),
        index,
        origin: Origin::You,
        text: "Do it".into(),
        attachments: Vec::new(),
        state: TurnState::Done,
        sent: true,
        during: false,
        started_at: Timestamp(0),
        ended_at: Some(Timestamp(1000)),
        usage: None,
        report: Vec::new(),
        changed: Vec::new(),
        checkpoint: None,
        failure: None,
        reply: None,
        summarized: false,
        step: None,
    }
}

pub fn decision(id: &str, thread: &Thread) -> Decision {
    Decision {
        id: id.into(),
        workspace: thread.workspace.clone(),
        thread: Some(thread.id.clone()),
        turn: None,
        kind: DecisionKind::Question { text: "Which one?".into(), choices: Vec::new(), many: false },
        created_at: Timestamp(0),
        answer: None,
        answered_at: None,
        expired: false,
        before: Vec::new(),
        next: None,
    }
}

/// A step that ran one time, in the turn `turn-<key>`.
pub fn work_step(key: &str, state: StepState) -> WorkStep {
    WorkStep {
        key: key.into(),
        model: StepModel { name: key.to_uppercase(), ..StepModel::default() },
        back: None,
        max: 0,
        workers: 0,
        state,
        runs: 1,
        notes: Vec::new(),
        turns: vec![format!("turn-{key}").into()],
        result: None,
        before: None,
        sent_by: None,
        started_at: None,
        ended_at: None,
    }
}

pub fn repo(id: &str, path: impl Into<std::path::PathBuf>) -> Repo {
    Repo {
        id: id.into(),
        name: id.into(),
        path: path.into(),
        slug: Some(format!("team/{id}")),
        parent: None,
        root: None,
    }
}

/// A worktree where nobody works, with nothing to lose.
pub fn copy(repo: &str, branch: &str) -> RepoCopy {
    let path = std::path::PathBuf::from(format!("/worktrees/{repo}-{}", branch.replace('/', "-")));
    RepoCopy {
        id: RepoId::from(repo).in_folder(&path),
        path,
        main: false,
        branch: Some(branch.into()),
        base: Some("main".into()),
        thread: None,
        review: None,
        merged: None,
        ahead: 0,
        behind: 0,
        dirty: 0,
        loose: false,
        files: 0,
        added: 0,
        removed: 0,
        left: false,
    }
}

pub fn pull(id: &str) -> Pull {
    Pull {
        id: id.into(),
        slug: "team/repo".into(),
        number: 7,
        title: "Add a thing".into(),
        body: String::new(),
        url: "https://forge.test/team/repo/pulls/7".into(),
        author: "someone".into(),
        mine: false,
        requested: true,
        head: PullRef { branch: "feature".into(), sha: "b".repeat(40) },
        base: PullRef { branch: "main".into(), sha: "a".repeat(40) },
        state: PullState::Open,
        draft: false,
        conflict: false,
        conflict_unknown: false,
        fork: None,
        labels: Vec::new(),
        added: 10,
        removed: 2,
        files: 3,
        commits: 1,
        remarks: 0,
        created_at: Timestamp(0),
        updated_at: Timestamp(0),
        closed_at: None,
        merged_by: None,
        assignees: Vec::new(),
        milestone: None,
        reviewers: Vec::new(),
        teams: Vec::new(),
        dismissed: Vec::new(),
        checks: None,
        checks_at: None,
        checks_failed: None,
        repo: None,
        pinned: false,
        review: Review::default(),
    }
}

pub fn ticket(id: &str) -> Ticket {
    Ticket {
        id: id.into(),
        key: "SHOP-1".into(),
        url: "https://tracker.test/browse/SHOP-1".into(),
        title: "A ticket".into(),
        body: String::new(),
        kind: "Task".into(),
        status: TicketStatus { id: "1".into(), name: "To do".into(), stage: TicketStage::Todo },
        priority: None,
        owner: None,
        assignee: None,
        reporter: None,
        mine: false,
        labels: Vec::new(),
        versions: Vec::new(),
        points: None,
        sprint: None,
        due: None,
        resolution: None,
        parent: None,
        children: Vec::new(),
        links: Vec::new(),
        files: Vec::new(),
        comments: 0,
        created_at: Timestamp(0),
        updated_at: Timestamp(0),
        later: false,
        pinned: false,
        outbox: None,
    }
}

pub fn fault(code: &str) -> FaultReport {
    FaultReport {
        code: code.into(),
        message: "The database did not answer".into(),
        crash: false,
        process: Process::Engine,
        file: "crates/store/src/lib.rs".into(),
        line: 40,
        build: "0.1.0+abc".into(),
        spans: vec!["brain.input".into(), "store.commit".into()],
        trail: vec!["send".into()],
        backtrace: Vec::new(),
        thread: None,
        count: 1,
        at: Timestamp(0),
    }
}

pub fn page(thread: Thread) -> ThreadPage {
    ThreadPage {
        thread,
        turns: Vec::new(),
        steps: Vec::new(),
        decisions: Vec::new(),
        checkpoints: Vec::new(),
        deliveries: Vec::new(),
        posts: Vec::new(),
        messages: Vec::new(),
        live: String::new(),
        more: false,
    }
}

/// A work that did not start its only step.
pub fn work(id: &str, thread: &Thread, ticket: &Ticket) -> Work {
    let model = StepModel { id: "plan".into(), name: "Plan".into(), ..StepModel::default() };
    let step = WorkStep { model, runs: 0, turns: Vec::new(), ..work_step("plan", StepState::Waiting) };
    Work {
        id: id.into(),
        workspace: thread.workspace.clone(),
        ticket: ticket.id.clone(),
        thread: thread.id.clone(),
        note: String::new(),
        steps: vec![step],
        paused: false,
        model: None,
        effort: None,
        then: None,
        started_at: Timestamp(0),
        archived: false,
        ended_at: None,
        log: Vec::new(),
    }
}

/// A point of Claude on a line, that the user did not read.
pub fn message(id: &str, pull: &str) -> ReviewMessage {
    ReviewMessage {
        id: id.into(),
        pull: pull.into(),
        anchor: Anchor { path: "a.rs".into(), side: DiffSide::New, line: 1, text: String::new() },
        kind: MessageKind::Issue,
        title: id.into(),
        text: "text".into(),
        original: Some("text".into()),
        wrote: None,
        on: None,
        proof: None,
        state: MessageState::Draft,
        kept: false,
        at: Timestamp(0),
    }
}
