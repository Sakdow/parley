use super::{DAY, HOUR, MINUTE, ago};
use crate::{Demo, NOW};
use protocol::*;
use serde_json::json;

/// Writes the turns of a thread in order.
pub(super) struct Script<'a> {
    demo: &'a mut Demo,
    thread: ThreadId,
    turn: Option<Turn>,
    step: u32,
    turns: u32,
}

impl<'a> Script<'a> {
    pub(super) fn new(demo: &'a mut Demo, thread: Thread) -> Self {
        let id = thread.id.clone();
        demo.put(Change::Thread(thread));
        Self { demo, thread: id, turn: None, step: 0, turns: 0 }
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
            started_at: ago(from),
            ended_at: until.map(ago),
            usage: until.map(|_| Usage { input: 1_840, output: 2_210, cache_read: 88_000, cache_write: 4_100 }),
            report: Vec::new(),
            changed: Vec::new(),
            checkpoint: None,
            failure: None,
            reply: None,
        };
        self.turns += 1;
        self.step = 0;
        self.turn = Some(turn.clone());
        self.demo.put(Change::Turn(turn));
        self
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
        }))
    }

    fn report(&mut self, changed: &[(&str, u32, u32)], report: Vec<ReportItem>) -> &mut Self {
        if let Some(mut turn) = self.turn.clone() {
            turn.report = report;
            turn.changed = changed
                .iter()
                .map(|(path, added, removed)| FileStat {
                    repo: "repo_nodes".into(),
                    path: (*path).into(),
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
            self.demo.put(Change::Turn(turn));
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
        created_at: ago(updated + HOUR),
        updated_at: ago(updated),
        archived: false,
        branched_from: None,
        draft: None,
        resume_at: None,
        delivered: None,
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
    let upgrade =
        Thread { cwd: None, ..thread("th_upgrade", "Mise à jour de la stack", vec![repo("repo_stack")], 5 * HOUR) };
    demo.put(Change::Thread(Thread { activity: Activity::Shipped, ..upgrade }));
    let notes = thread("th_notes", "Trier les notes de lecture", vec![repo("repo_notes")], DAY);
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
    }));
}

fn support(demo: &mut Demo) {
    let subjects = vec![repo("repo_nodes")];
    let thread = Thread {
        activity: Activity::ReadyToShip { files: 3 },
        ..thread("th_bug", "Bot support, pages coupées", subjects, 2 * MINUTE)
    };
    Script::new(demo, thread)
        .ask(
            Origin::You,
            "Le bot support répond avec des pages coupées depuis ce matin. Trouve pourquoi.",
            20 * MINUTE,
            Some(17 * MINUTE),
        )
        .think("The answers are cut since this morning. I look at the last deployment first.")
        .tool("Bash", ToolVerb::Run, "kubectl get pods -n support", "pages-7c9 1/1 Running 5h")
        .tool("Read", ToolVerb::Read, "search/operations.ts", "118 lines")
        .tool("Read", ToolVerb::Read, "search/db.ts", "96 lines")
        .tool("show_proof", ToolVerb::App, "Le node lit une clé absente", "ok")
        .say(
            "La version de `pages` déployée à 08:50 n’écrit plus `full_text`. Le node cherche toujours cette clé, donc il rend une seule partie à la place de la page.",
        )
        .ask(Origin::You, "Corrige le node.", 4 * MINUTE, Some(3 * MINUTE + 12_000))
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
            "Je lis les parties dans l’ordre de `part`. J’enlève l’en-tête de chacune, puis le texte que deux voisines ont en commun.",
        )
        .report(
            &[("search/db.ts", 32, 0), ("search/page.ts", 31, 0), ("search/operations.ts", 3, 2)],
            vec![
                ReportItem {
                    kind: ReportKind::Done,
                    title: "Le node reconstruit la page".into(),
                    detail: "Une seule requête SQL pour toutes les pages trouvées".into(),
                    ask: None,
                    files: ["search/db.ts", "search/page.ts", "search/operations.ts"].map(String::from).into(),
                    found: false,
                    settled: false,
                },
                ReportItem {
                    kind: ReportKind::NotDone,
                    title: "Tests d’intégration pas lancés".into(),
                    detail: "Ils démarrent un Postgres dans Docker".into(),
                    ask: Some("Lance les tests d’intégration.".into()),
                    files: Vec::new(),
                    found: false,
                    settled: false,
                },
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
            reason: "Le node a lu une clé que `pages` ne promet pas.".into(),
            covers: 17,
        }),
        created_at: ago(3 * MINUTE),
        answer: None,
        answered_at: None,
        expired: false,
    }));
}

fn readme(demo: &mut Demo) {
    let thread = Thread {
        status: ThreadStatus::Working,
        activity: Activity::Reading { files: 4 },
        cwd: Some("/home/you/dev/.worktrees/readme".into()),
        ..thread("th_readme", "README du node", vec![repo("repo_nodes")], MINUTE)
    };
    Script::new(demo, thread)
        .ask(Origin::You, "Écris le README du node de recherche. Deux exemples suffisent.", MINUTE, None)
        .tool("Read", ToolVerb::Read, "search/Search.node.ts", "210 lines")
        .tool("Read", ToolVerb::Read, "search/description.ts", "180 lines")
        .tool("Read", ToolVerb::Read, "search/search.ts", "88 lines")
        .call("Read", ToolVerb::Read, "README.md", None, None);
    if let Some(page) = demo.pages.get_mut(&ThreadId::from("th_readme")) {
        page.live = "Le README actuel décrit trois opérations. Le node en a quatre : je pars du code, pas du ".into();
    }
}

/// A thread of `turns` turns, each with ten steps, for the measures of speed and of memory.
pub fn long(demo: &mut Demo, turns: u32) {
    let title = "Migration des pages vers le nouveau stockage";
    let mut script = Script::new(demo, thread("th_long", title, vec![repo("repo_pages")], 3 * DAY));
    for index in 0..turns {
        let from = 3 * DAY + i64::from(turns - index) * 10 * MINUTE;
        let table = format!("pages/tables/table_{index}.py");
        script
            .ask(Origin::You, &format!("Passe la table {index} au nouveau format."), from, Some(from - 6 * MINUTE))
            .think("Je lis la table, puis ses lecteurs, avant de changer le format.")
            .tool("Read", ToolVerb::Read, &table, "160 lines")
            .tool("Grep", ToolVerb::Search, &format!("table_{index}"), "4 matches")
            .tool("Read", ToolVerb::Read, "pages/store.py", "212 lines")
            .tool("Edit", ToolVerb::Edit, &table, "ok")
            .tool("Edit", ToolVerb::Edit, "pages/store.py", "ok")
            .tool("Bash", ToolVerb::Run, "pytest tests/test_store.py", "38 passed")
            .tool("Read", ToolVerb::Read, "docs/storage.md", "64 lines")
            .tool("Edit", ToolVerb::Edit, "docs/storage.md", "ok")
            .say(&format!(
                "La table {index} suit le nouveau format. Les 38 tests du stockage passent, et la doc décrit ses colonnes."
            ));
    }
}

fn spec(demo: &mut Demo) {
    Script::new(demo, thread("th_spec", "Spec de l’app", vec![repo("repo_pages")], 2 * HOUR))
        .ask(
            Origin::You,
            "Je veux un outil qui change la perspective sur le code.",
            3 * HOUR,
            Some(3 * HOUR - 6 * MINUTE),
        )
        .call("Skill", ToolVerb::Skill, "docs", Some("ok"), None)
        .call("Skill", ToolVerb::Skill, "simple-french", Some("ok"), Some("writing.md"))
        .say(
            "La proposition est prête. Elle prend la PR #7 de `pages` comme exemple.\n\nChaque fichier changé devient une carte, avec son chemin et ses lignes :\n\n```ts\ntype Card = {\n  path: string;\n  added: number;\n  removed: number;\n};\n```",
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
    Script::new(demo, thread)
        .ask(
            Origin::Objective { objective: "obj_readers".into() },
            "Rien ne casse chez ceux qui lisent la table",
            16 * MINUTE,
            Some(14 * MINUTE),
        )
        .tool("Read", ToolVerb::Read, "pages/store.py", "160 lines")
        .tool("Grep", ToolVerb::Search, "full_text", "3 matches")
        .tool("Read", ToolVerb::Read, "search/operations.ts", "118 lines")
        .say(
            "Non, le node de recherche casse. Il lit encore une clé que la PR supprime. Il rend donc une seule partie au lieu de la page.",
        )
        .ask(
            Origin::Objective { objective: "obj_doc".into() },
            "L’architecture suit la doc",
            13 * MINUTE,
            Some(12 * MINUTE),
        )
        .tool("Read", ToolVerb::Read, "CLAUDE.md", "80 lines")
        .say(
            "Deux liens entre modules sont nouveaux. Un seul pose question : la recherche écrit maintenant dans le stockage.",
        );
}
