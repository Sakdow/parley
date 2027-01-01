use super::{DAY, HOUR, MINUTE, ago};
use crate::{Demo, NOW};
use protocol::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Writes the turns of a thread in order.
pub(super) struct Script<'a> {
    demo: &'a mut Demo,
    thread: ThreadId,
    turn: Option<Turn>,
    step: u32,
    turns: u32,
    posts: u32,
}

impl<'a> Script<'a> {
    pub(super) fn new(demo: &'a mut Demo, thread: Thread) -> Self {
        let id = thread.id.clone();
        demo.put(Change::Thread(thread));
        Self { demo, thread: id, turn: None, step: 0, turns: 0, posts: 0 }
    }

    pub(super) fn ask(&mut self, origin: Origin, text: &str, from: i64, until: Option<i64>) -> &mut Self {
        let turn = Turn {
            id: format!("{}_t{}", self.thread, self.turns).into(),
            thread: self.thread.clone(),
            index: self.turns,
            origin,
            text: text.into(),
            attachments: Vec::new(),
            state: if until.is_some() { TurnState::Done } else { TurnState::Running },
            sent: true,
            during: false,
            started_at: ago(from),
            ended_at: until.map(ago),
            usage: until.map(|_| Usage { input: 1_840, output: 2_210, cache_read: 88_000, cache_write: 4_100 }),
            report: Vec::new(),
            changed: Vec::new(),
            checkpoint: None,
            failure: None,
            reply: None,
            summarized: false,
            step: None,
        };
        self.turns += 1;
        self.step = 0;
        self.turn = Some(turn.clone());
        self.demo.put(Change::Turn(turn));
        self
    }

    pub(super) fn fails(&mut self, reason: &str) -> &mut Self {
        if let Some(turn) = self.turn.clone() {
            self.demo.put(Change::Turn(Turn { state: TurnState::Failed { reason: reason.into() }, ..turn }));
        }
        self
    }

    pub(super) fn with(&mut self, change: impl FnOnce(&mut Turn)) -> &mut Self {
        if let Some(turn) = &mut self.turn {
            change(turn);
            self.demo.put(Change::Turn(turn.clone()));
        }
        self
    }

    /// The turn belongs to this step of a work.
    pub(super) fn of_step(&mut self, key: &str) -> Option<Turn> {
        let turn = Turn { step: Some(key.into()), ..self.turn.clone()? };
        self.demo.put(Change::Turn(turn.clone()));
        Some(turn)
    }

    pub(super) fn step(&mut self, body: StepBody) -> &mut Self {
        if let Some(turn) = &self.turn {
            let at = Timestamp(turn.started_at.0 + i64::from(self.step) * 4_000);
            let step = Step {
                id: format!("{}_s{}", turn.id, self.step).into(),
                thread: self.thread.clone(),
                turn: turn.id.clone(),
                index: self.step,
                at,
                body,
            };
            self.step += 1;
            self.demo.put(Change::Step(step));
        }
        self
    }

    pub(super) fn say(&mut self, text: &str) -> &mut Self {
        self.step(StepBody::Say { text: text.into(), parent: None })
    }

    pub(super) fn think(&mut self, text: &str) -> &mut Self {
        self.step(StepBody::Think { text: text.into(), parent: None })
    }

    pub(super) fn tool(&mut self, name: &str, verb: ToolVerb, target: &str, output: &str) -> &mut Self {
        self.call(name, verb, target, Some(output), None)
    }

    pub(super) fn call(
        &mut self,
        name: &str,
        verb: ToolVerb,
        target: &str,
        output: Option<&str>,
        cause: Option<&str>,
    ) -> &mut Self {
        let call = format!("call_{}_{}", self.turns, self.step);
        self.step(StepBody::Tool(ToolStep {
            call,
            name: name.into(),
            verb,
            target: target.into(),
            input: json!({ "target": target }),
            output: output.map(Blob::inline),
            state: if output.is_some() { ToolState::Done } else { ToolState::Running },
            ended_at: output.map(|_| NOW),
            parent: None,
            cause: cause.map(String::from),
            background: false,
            stopped: false,
            resumes: None,
        }))
    }

    pub(super) fn read(&mut self, path: &str, output: Blob) -> &mut Self {
        let call = format!("call_{}_{}", self.turns, self.step);
        self.step(StepBody::Tool(ToolStep {
            call,
            name: "Read".into(),
            verb: ToolVerb::Read,
            target: path.into(),
            input: json!({ "file_path": path }),
            output: Some(output),
            state: ToolState::Done,
            ended_at: Some(NOW),
            parent: None,
            cause: None,
            background: false,
            stopped: false,
            resumes: None,
        }))
    }

    /// A subagent that Claude starts. Without what it `found`, it still works.
    pub(super) fn agent(&mut self, call: &str, name: &str, kind: &str, task: &str, found: Option<&str>) -> &mut Self {
        let spent = 40_000 + 20_000 * i64::from(self.step);
        let ended = self.turn.as_ref().map(|turn| Timestamp(turn.started_at.0 + spent));
        self.step(StepBody::Tool(ToolStep {
            call: call.into(),
            name: "Task".into(),
            verb: ToolVerb::Agent,
            target: name.into(),
            input: json!({ "description": name, "subagent_type": kind, "prompt": task }),
            output: found.map(Blob::inline),
            state: if found.is_some() { ToolState::Done } else { ToolState::Running },
            ended_at: ended.filter(|_| found.is_some()),
            parent: None,
            cause: None,
            background: true,
            stopped: false,
            resumes: None,
        }))
    }

    /// A tool that a subagent calls. Without an output, it still runs.
    pub(super) fn by(&mut self, agent: &str, verb: ToolVerb, target: &str, output: Option<&str>) -> &mut Self {
        let call = format!("call_{}_{}", self.turns, self.step);
        let at = self.turn.as_ref().map(|turn| turn.started_at.0 + i64::from(self.step) * 4_000);
        let ended = at.map(|at| Timestamp(at + 3_000 + 7_000 * i64::from(self.step % 3)));
        self.step(StepBody::Tool(ToolStep {
            call,
            name: "Tool".into(),
            verb,
            target: target.into(),
            input: json!({ "target": target }),
            output: output.map(Blob::inline),
            state: if output.is_some() { ToolState::Done } else { ToolState::Running },
            ended_at: ended.filter(|_| output.is_some()),
            parent: Some(agent.into()),
            cause: None,
            background: false,
            stopped: false,
            resumes: None,
        }))
    }

    /// A post of the team. An answer names its question by its rank in the script. The id carries the thread, so the
    /// posts that the demo writes later, `post_1` and on, do not take it.
    pub(super) fn post(
        &mut self,
        from: Member,
        to: Option<Member>,
        kind: PostKind,
        text: &str,
        answers: Option<u32>,
    ) -> &mut Self {
        let Some(turn) = &self.turn else { return self };
        let id = |rank: u32| PostId::from(format!("post_{}_{rank}", self.thread));
        let post = Post {
            id: id(self.posts),
            thread: self.thread.clone(),
            from,
            author: String::new(),
            to,
            kind,
            text: text.into(),
            answers: answers.map(id),
            at: Timestamp(turn.started_at.0 + i64::from(self.step) * 4_000),
            read_by: Vec::new(),
        };
        self.step += 1;
        self.posts += 1;
        self.demo.put(Change::Post(post));
        self
    }

    /// A call of a task tool of Claude Code, such as `TaskCreate`, by the main conversation or by a subagent.
    pub(super) fn task(&mut self, by: Option<&str>, name: &str, input: Value, output: &str) -> &mut Self {
        let call = format!("call_{}_{}", self.turns, self.step);
        let target = input.get("subject").and_then(Value::as_str).unwrap_or_default().to_string();
        self.step(StepBody::Tool(ToolStep {
            call,
            name: name.into(),
            verb: ToolVerb::Plan,
            target,
            input,
            output: Some(Blob::inline(output)),
            state: ToolState::Done,
            ended_at: Some(NOW),
            parent: by.map(String::from),
            cause: None,
            background: false,
            stopped: false,
            resumes: None,
        }))
    }

    /// A text of a subagent.
    pub(super) fn says(&mut self, agent: &str, text: &str) -> &mut Self {
        self.step(StepBody::Say { text: text.into(), parent: Some(agent.into()) })
    }

    /// A call of `add_point` that wrote a point of a review.
    pub(super) fn point(&mut self, draft: &super::reviews::Draft) -> &mut Self {
        let (id, anchor, kind, title, text, _) = draft;
        let call = format!("call_{}_{}", self.turns, self.step);
        let input = json!({ "path": anchor.path, "line": anchor.line, "side": anchor.side, "kind": kind, "title": title, "text": text });
        self.step(StepBody::Tool(ToolStep {
            call,
            name: "mcp__app__add_point".into(),
            verb: ToolVerb::App,
            target: "app.add_point".into(),
            input,
            output: Some(Blob::inline(format!("Draft saved. Its id is `{id}`."))),
            state: ToolState::Done,
            ended_at: Some(NOW),
            parent: None,
            cause: None,
            background: false,
            stopped: false,
            resumes: None,
        }))
    }

    pub(super) fn report(&mut self, changed: &[(&str, u32, u32)], report: Vec<ReportItem>) -> &mut Self {
        if let Some(mut turn) = self.turn.clone() {
            turn.report = report;
            turn.changed = changed
                .iter()
                .map(|(path, added, removed)| FileStat {
                    repo: "repo_nodes".into(),
                    path: (*path).into(),
                    old_path: None,
                    added: *added,
                    removed: *removed,
                })
                .collect();
            let checkpoint = Checkpoint {
                id: format!("cp_{}", turn.id).into(),
                thread: self.thread.clone(),
                turn: turn.id.clone(),
                repos: vec![("repo_nodes".into(), "4f2a91c".into())],
                at: turn.started_at,
            };
            turn.checkpoint = Some(checkpoint.id.clone());
            self.demo.put(Change::Checkpoint(checkpoint));
            self.demo.put(Change::Turn(turn.clone()));
            self.turn = Some(turn);
        }
        self
    }
}

pub(super) fn thread(id: &str, title: &str, subjects: Vec<Subject>, updated: i64) -> Thread {
    Thread {
        id: id.into(),
        workspace: "ws_support".into(),
        kind: ThreadKind::Work,
        title: title.into(),
        subjects,
        mode: Mode::Auto,
        model: Some("claude-opus-5-5".into()),
        effort: None,
        status: ThreadStatus::Idle,
        activity: Activity::Quiet,
        session: Some(format!("session-{id}")),
        cwd: Some("/home/you/dev/nodes".into()),
        muted: Vec::new(),
        fill: Some(ContextFill { used: 44_000, size: 200_000 }),
        launched: 0,
        asks: Vec::new(),
        agents: Vec::new(),
        helpers: Vec::new(),
        folders: BTreeMap::new(),
        busy_since: None,
        named: false,
        created_at: ago(updated + HOUR),
        updated_at: ago(updated),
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

pub(super) fn repo(id: &str) -> Subject {
    Subject::Repo { repo: id.into() }
}

pub fn fill(demo: &mut Demo) {
    support(demo);
    readme(demo);
    spec(demo);
    review(demo);
    let upgrade = Thread { cwd: None, ..thread("th_upgrade", "Stack update", vec![repo("repo_stack")], 5 * HOUR) };
    demo.put(Change::Thread(Thread { activity: Activity::Shipped, ..upgrade }));
    let notes = thread("th_notes", "Sort the reading notes", vec![repo("repo_notes")], DAY);
    demo.put(Change::Thread(Thread { workspace: "ws_perso".into(), ..notes }));
    demo.put(Change::Decision(Decision {
        id: "dec_stale".into(),
        workspace: "ws_perso".into(),
        thread: Some("th_notes".into()),
        turn: None,
        kind: DecisionKind::Stale(StaleLine {
            repo: "repo_nodes".into(),
            path: "CLAUDE.md".into(),
            line: 4,
            text: "- A test stands beside its file: `db.ts` and `db.spec.ts`.".into(),
            finding: Finding::MissingFile { name: "db.spec.ts".into() },
            proposal: None,
        }),
        created_at: ago(DAY),
        answer: None,
        answered_at: None,
        expired: false,
        before: Vec::new(),
        next: None,
    }));
}

fn support(demo: &mut Demo) {
    let subjects = vec![repo("repo_nodes")];
    let thread = Thread {
        activity: Activity::ReadyToShip { files: 3 },
        ..thread("th_bug", "Support bot, truncated pages", subjects, 2 * MINUTE)
    };
    Script::new(demo, thread)
        .ask(
            Origin::You,
            "Since this morning the support bot answers with truncated pages. Find out why.",
            20 * MINUTE,
            Some(17 * MINUTE),
        )
        .think("The answers are cut since this morning. I look at the last deployment first.")
        .tool("Bash", ToolVerb::Run, "kubectl get pods -n support", "pages-7c9 1/1 Running 5h")
        .tool("Read", ToolVerb::Read, "search/operations.ts", "118 lines")
        .tool("Read", ToolVerb::Read, "search/db.ts", "96 lines")
        .tool("show_proof", ToolVerb::App, "The node reads a missing key", "ok")
        .say(
            "The `pages` version deployed at 08:50 no longer writes `full_text`. The node still looks for this key, so it returns a single part instead of the page.",
        )
        .ask(Origin::You, "Fix the node.", 4 * MINUTE, Some(3 * MINUTE + 12_000))
        .tool("Read", ToolVerb::Read, "search/db.ts", "96 lines")
        .tool("Read", ToolVerb::Read, "search/operations.ts", "118 lines")
        .tool("Read", ToolVerb::Read, "search/db.test.ts", "64 lines")
        .tool("Read", ToolVerb::Read, "search/ingest.ts", "140 lines")
        .call("Skill", ToolVerb::Skill, "simple-english", Some("ok"), Some("writing.md"))
        .tool("Edit", ToolVerb::Edit, "search/db.ts", "ok")
        .tool("Write", ToolVerb::Write, "search/page.ts", "ok")
        .tool("Edit", ToolVerb::Edit, "search/operations.ts", "ok")
        .tool("Bash", ToolVerb::Run, "npm test -- search/page.test.ts", "14 passed")
        .say(
            "I read the parts in `part` order. I strip the header of each one, then the text that two neighbors share. I did not run the integration tests: they need Docker.",
        )
        .report(
            &[("search/db.ts", 32, 0), ("search/page.ts", 31, 0), ("search/operations.ts", 3, 2)],
            vec![
                ReportItem::new(
                    ReportKind::Done,
                    "The node rebuilds the page",
                    "One SQL query for all the pages found",
                ),
                ReportItem::new(ReportKind::NotDone, "Integration tests not run", "They need Docker"),
            ],
        );
    demo.put(Change::Decision(Decision {
        id: "dec_rule".into(),
        workspace: "ws_support".into(),
        thread: Some("th_bug".into()),
        turn: Some("th_bug_t1".into()),
        kind: DecisionKind::Rule(ProposedRule {
            repo: "repo_nodes".into(),
            folder: "search".into(),
            path: ".claude/rules/search.md".into(),
            text:
                "The table keeps the parts of a page, never the whole page. Build the page again with `fetchPagesText`."
                    .into(),
            reason: "The node read a key that `pages` does not promise.".into(),
            covers: 17,
        }),
        created_at: ago(3 * MINUTE),
        answer: None,
        answered_at: None,
        expired: false,
        before: Vec::new(),
        next: None,
    }));
}

fn readme(demo: &mut Demo) {
    let thread = Thread {
        status: ThreadStatus::Working,
        busy_since: Some(ago(4 * MINUTE)),
        activity: Activity::Reading { files: 4 },
        cwd: Some("/home/you/dev/.worktrees/readme".into()),
        ..thread("th_readme", "README for the node", vec![repo("repo_nodes")], MINUTE)
    };
    Script::new(demo, thread)
        .ask(Origin::You, "Write the README of the search node. Two examples are enough.", MINUTE, None)
        .tool("Read", ToolVerb::Read, "search/Search.node.ts", "210 lines")
        .tool("Read", ToolVerb::Read, "search/description.ts", "180 lines")
        .tool("Read", ToolVerb::Read, "search/search.ts", "88 lines")
        .call("Read", ToolVerb::Read, "README.md", None, None);
    if let Some(page) = demo.pages.get_mut(&ThreadId::from("th_readme")) {
        page.live =
            "The current README describes three operations. The node has four, so I start from the code, not the "
                .into();
    }
}

/// A thread of `turns` turns, each with ten steps, for the measures of speed and of memory.
pub fn long(demo: &mut Demo, turns: u32) {
    let title = "Move the pages to the new storage";
    let mut script = Script::new(demo, thread("th_long", title, vec![repo("repo_pages")], 3 * DAY));
    for index in 0..turns {
        let from = 3 * DAY + i64::from(turns - index) * 10 * MINUTE;
        let table = format!("pages/tables/table_{index}.py");
        script
            .ask(Origin::You, &format!("Move table {index} to the new format."), from, Some(from - 6 * MINUTE))
            .think("I read the table, then its readers, before I change the format.")
            .tool("Read", ToolVerb::Read, &table, "160 lines")
            .tool("Grep", ToolVerb::Search, &format!("table_{index}"), "4 matches")
            .tool("Read", ToolVerb::Read, "pages/store.py", "212 lines")
            .tool("Edit", ToolVerb::Edit, &table, "ok")
            .tool("Edit", ToolVerb::Edit, "pages/store.py", "ok")
            .tool("Bash", ToolVerb::Run, "pytest tests/test_store.py", "38 passed")
            .tool("Read", ToolVerb::Read, "docs/storage.md", "64 lines")
            .tool("Edit", ToolVerb::Edit, "docs/storage.md", "ok")
            .say(&format!(
                "Table {index} uses the new format. The 38 storage tests pass, and the doc describes its columns."
            ));
    }
}

fn spec(demo: &mut Demo) {
    Script::new(demo, thread("th_spec", "App spec", vec![repo("repo_pages")], 2 * HOUR))
        .ask(
            Origin::You,
            "I want a tool that changes how we look at code.",
            3 * HOUR,
            Some(3 * HOUR - 6 * MINUTE),
        )
        .call("Skill", ToolVerb::Skill, "docs", Some("ok"), None)
        .call("Skill", ToolVerb::Skill, "simple-french", Some("ok"), Some("writing.md"))
        .say(
            "The proposal is ready. It takes PR #7 of `pages` as an example.\n\nEach changed file becomes a card, with its path and its lines:\n\n```ts\ntype Card = {\n  path: string;\n  added: number;\n  removed: number;\n};\n```",
        );
}

fn review(demo: &mut Demo) {
    let pull = PullId::from("pr_7");
    let thread = Thread {
        kind: ThreadKind::Review { pull: pull.clone() },
        cwd: Some("/home/you/dev/.worktrees/pull-7".into()),
        ..thread(
            "th_review",
            "Keep the structure of a page and add a word search",
            vec![Subject::Pull { pull }],
            12 * MINUTE,
        )
    };
    let [text, commit, index, cut, test]: [_; 5] =
        super::reviews::drafts().try_into().unwrap_or_else(|_| unreachable!("the review of pr_7 has 5 points"));
    Script::new(demo, thread)
        .ask(
            Origin::Review { pull: "pr_7".into() },
            "Keep the structure of a page and add a word search",
            16 * MINUTE,
            Some(11 * MINUTE),
        )
        .tool("Read", ToolVerb::Read, "CLAUDE.md", "80 lines")
        .tool("Read", ToolVerb::Read, "pages/store.py", "160 lines")
        .tool("Grep", ToolVerb::Search, "full_text", "3 matches")
        .tool("Bash", ToolVerb::Run, "npm test -- search", "1 failure")
        .point(&text)
        .point(&commit)
        .tool("Bash", ToolVerb::Run, "pytest -k store", "6 passed")
        .point(&index)
        .tool("Read", ToolVerb::Read, "pages/query.py", "88 lines")
        .point(&cut)
        .point(&test)
        .tool("finish_review", ToolVerb::App, "app.finish_review", "Saved.")
        .say(
            "Five points. One blocks: the search node still reads a key that the PR removes, and its test fails in the copy.",
        );
}
