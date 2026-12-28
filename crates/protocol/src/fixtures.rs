//! Small valid objects for the tests of this workspace.

use crate::*;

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
        agents: Vec::new(),
        busy_since: None,
        named: false,
        created_at: Timestamp(0),
        updated_at: Timestamp(0),
        archived: false,
        branched_from: None,
        draft: None,
        resume_at: None,
        delivered: None,
        remote: Remote::Off,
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
        started_at: Timestamp(0),
        ended_at: Some(Timestamp(1000)),
        usage: None,
        report: Vec::new(),
        changed: Vec::new(),
        checkpoint: None,
        failure: None,
        reply: None,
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
        checks: None,
        repo: None,
        review: Review::default(),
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
