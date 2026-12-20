use super::{DAY, HOUR, MINUTE, ago};
use crate::Demo;
use protocol::*;

struct Row {
    id: &'static str,
    number: u32,
    repo: &'static str,
    title: &'static str,
    size: (u32, u32, u32),
    age: i64,
    mine: bool,
    remarks: u32,
    conflict: bool,
    stage: ReviewStage,
}

const ROWS: [Row; 7] = [
    Row {
        id: "pr_7",
        number: 7,
        repo: "pages",
        title: "Keep the structure of a page and add a word search",
        size: (41, 10, 5),
        age: 2 * DAY,
        mine: false,
        remarks: 0,
        conflict: false,
        stage: ReviewStage::Ready,
    },
    Row {
        id: "pr_31",
        number: 31,
        repo: "stack",
        title: "fix: refresh the expiring tokens from a scheduled job",
        size: (183, 1, 6),
        age: 3 * HOUR,
        mine: false,
        remarks: 0,
        conflict: false,
        stage: ReviewStage::New,
    },
    Row {
        id: "pr_12",
        number: 12,
        repo: "nodes",
        title: "feat(tables): read a table of another schema",
        size: (599, 67, 17),
        age: DAY,
        mine: false,
        remarks: 0,
        conflict: false,
        stage: ReviewStage::New,
    },
    Row {
        id: "pr_9",
        number: 9,
        repo: "stack",
        title: "fix: always ask for the session token on the delivery route",
        size: (68, 138, 9),
        age: 36 * DAY,
        mine: false,
        remarks: 0,
        conflict: true,
        stage: ReviewStage::New,
    },
    Row {
        id: "pr_4",
        number: 4,
        repo: "nodes",
        title: "feat(songs): choose the voice of the player",
        size: (192, 10, 10),
        age: 4 * DAY,
        mine: true,
        remarks: 2,
        conflict: false,
        stage: ReviewStage::New,
    },
    Row {
        id: "pr_28",
        number: 28,
        repo: "stack",
        title: "refactor: validate the expressions in one place",
        size: (2_657, 118, 23),
        age: 21 * DAY,
        mine: true,
        remarks: 0,
        conflict: true,
        stage: ReviewStage::New,
    },
    Row {
        id: "pr_5",
        number: 5,
        repo: "pages",
        title: "Skip the pages that did not change",
        size: (137, 2, 5),
        age: 2 * DAY,
        mine: false,
        remarks: 0,
        conflict: false,
        stage: ReviewStage::Sent,
    },
];

/// The pull request that the forge gives for a pasted link.
pub fn found(url: &str) -> Option<Pull> {
    let (repo, number) = url.trim_end_matches('/').rsplit_once("/pulls/")?;
    let repo = repo.rsplit('/').next()?;
    let number = number.parse().ok()?;
    Some(Pull {
        id: format!("pr_{repo}_{number}").into(),
        slug: format!("atelier/{repo}"),
        number,
        title: "docs: say how to start the search".into(),
        body: String::new(),
        url: url.into(),
        author: "robin".into(),
        mine: false,
        requested: false,
        head: PullRef { branch: format!("feature-{number}"), sha: "c".repeat(40) },
        base: PullRef { branch: "main".into(), sha: "a".repeat(40) },
        state: PullState::Open,
        draft: false,
        conflict: false,
        labels: Vec::new(),
        added: 24,
        removed: 3,
        files: 2,
        commits: 1,
        remarks: 0,
        created_at: ago(HOUR),
        updated_at: ago(HOUR),
        closed_at: None,
        merged_by: None,
        assignees: vec!["robin".into()],
        milestone: None,
        reviewers: Vec::new(),
        checks: None,
        repo: Some(format!("repo_{repo}").into()),
        review: Review::default(),
    })
}

const BODY: &str = "The parts of a page keep its headings. The search merges vectors and words.

## Changes

- `split.py` cuts a page at its headings, and each part repeats the path of the page.
- The search ranks the parts with the vectors and with the words, then merges the two lists.

## Tests

Run `poetry run pytest -m \"not integration\"`. The integration tests need Docker.";

fn reviewers(mine: bool) -> Vec<Reviewer> {
    let one = |login: &str, state, hours: Option<i64>, old| Reviewer {
        login: login.into(),
        state,
        at: hours.map(|hours| ago(hours * HOUR)),
        old,
    };
    let mut all = vec![
        one("sacha", ReviewerState::ChangesRequested, Some(5), true),
        one("camille", ReviewerState::Approved, Some(2), false),
    ];
    if !mine {
        all.insert(1, one("you", ReviewerState::Asked, None, false));
    }
    all
}

fn checks(failing: bool) -> Checks {
    let check = |name: &str, state, detail: &str| Check {
        name: name.into(),
        state,
        detail: detail.into(),
        url: format!("https://ci.atelier.test/{name}"),
    };
    let tests = match failing {
        true => check("tests", CheckState::Failure, "2 tests fail in test_split.py"),
        false => check("tests", CheckState::Success, "148 tests pass"),
    };
    let all =
        vec![check("lint", CheckState::Success, "Ruff and mypy pass"), tests, check("image", CheckState::Pending, "")];
    Checks { state: Some(if failing { CheckState::Failure } else { CheckState::Pending }), all }
}

/// The checks of the pull request that a delivery opened: `None` while they run, then the reason of a failure.
pub fn ran(end: Option<Result<(), &str>>) -> Checks {
    let check = |name: &str, state, detail: &str| Check {
        name: name.into(),
        state,
        detail: detail.into(),
        url: format!("https://ci.atelier.test/{}", name.replace(" / ", "-")),
    };
    let tests = "integration / postgres";
    let (state, run, image) = match end {
        None => (CheckState::Pending, check(tests, CheckState::Pending, ""), check("image", CheckState::Pending, "")),
        Some(Ok(())) => (
            CheckState::Success,
            check(tests, CheckState::Success, "148 tests pass"),
            check("image", CheckState::Success, "Pushed to the registry"),
        ),
        Some(Err(reason)) => (
            CheckState::Failure,
            check(tests, CheckState::Failure, reason.strip_prefix(tests).unwrap_or(reason).trim()),
            check("image", CheckState::Skipped, "Waits for the tests"),
        ),
    };
    Checks { state: Some(state), all: vec![check("lint", CheckState::Success, "Ruff and mypy pass"), run, image] }
}

pub fn fill(demo: &mut Demo) {
    for row in ROWS {
        let mut review = Review { stage: row.stage, ..Review::default() };
        match row.stage {
            ReviewStage::Ready => {
                review.thread = Some("th_review".into());
                review.general = "The word search is useful. One blocker: the node still reads the removed key.".into();
                review.read = vec!["pages/split.py".into()];
            }
            ReviewStage::Sent => review.sent_at = Some(ago(DAY)),
            _ => {}
        }
        demo.put(Change::Pull(Box::new(Pull {
            id: row.id.into(),
            slug: format!("atelier/{}", row.repo),
            number: row.number,
            title: row.title.into(),
            body: BODY.into(),
            url: format!("https://git.atelier.test/atelier/{}/pulls/{}", row.repo, row.number),
            author: if row.mine { "you".into() } else { "robin".into() },
            mine: row.mine,
            requested: !row.mine,
            head: PullRef { branch: format!("feature-{}", row.number), sha: "b".repeat(40) },
            base: PullRef { branch: "main".into(), sha: "a".repeat(40) },
            state: PullState::Open,
            draft: false,
            conflict: row.conflict,
            labels: if row.number == 31 { vec!["Hotfix".into()] } else { Vec::new() },
            added: row.size.0,
            removed: row.size.1,
            files: row.size.2,
            commits: 3,
            remarks: row.remarks,
            created_at: ago(row.age),
            updated_at: ago(row.age),
            closed_at: None,
            merged_by: None,
            assignees: vec![if row.mine { "you" } else { "robin" }.into()],
            milestone: Some("Search v2".into()),
            reviewers: reviewers(row.mine),
            checks: Some(checks(row.number == 31)),
            repo: Some(format!("repo_{}", row.repo).into()),
            review,
        })));
    }
    objectives(demo);
    messages(demo);
    for template in templates() {
        demo.put(Change::Template(template.key.clone(), template));
    }
}

fn objectives(demo: &mut Demo) {
    let answers = [
        (
            "obj_readers",
            "Nothing breaks for table readers",
            "Find readers in your other repos",
            Truth::No,
            "The search node still reads a key that the PR removes.",
        ),
        (
            "obj_doc",
            "The architecture follows the doc",
            "Compare module links with the repo doc",
            Truth::Unproven,
            "A new link is not in the doc.",
        ),
    ];
    for (index, (id, title, detail, verdict, text)) in answers.into_iter().enumerate() {
        demo.put(Change::Objective(Objective {
            id: id.into(),
            pull: "pr_7".into(),
            title: title.into(),
            detail: detail.into(),
            repos: vec!["repo_nodes".into()],
            turn: Some(format!("th_review_t{index}").into()),
            prompt: None,
            answer: Some(ObjectiveAnswer { verdict, text: text.into() }),
            at: ago((16 - 3 * index as i64) * MINUTE),
        }));
    }
}

fn messages(demo: &mut Demo) {
    let anchor =
        |path: &str, side: DiffSide, line: u32, text: &str| Anchor { path: path.into(), side, line, text: text.into() };
    let proof = |repo: Option<&str>, path: &str, line: u32, text: &str| {
        Some(Proof { repo: repo.map(String::from), path: path.into(), line, text: text.into() })
    };
    let readers = Some(ObjectiveId::from("obj_readers"));
    let doc = Some(ObjectiveId::from("obj_doc"));
    let drafts = [
        (
            "rm_text",
            readers.clone(),
            anchor("pages/store.py", DiffSide::Old, 94, "            \"full_text\": page.text,"),
            MessageKind::Blocking,
            "The node still reads this key",
            "The PR removes this key, and the search node still reads it. It then takes a single part instead of the page. Ship the node fix before this PR.",
            proof(Some("nodes"), "search/operations.ts", 48, "const text = row.metadata.full_text ?? row.text;"),
            false,
        ),
        (
            "rm_commit",
            doc.clone(),
            anchor("pages/store.py", DiffSide::New, 100, "        cur.execute(\"SET LOCAL synchronous_commit = off\")"),
            MessageKind::Issue,
            "A power cut loses the last pages",
            "Postgres confirms the write before it is on the disk. A power cut loses the last pages with no error.",
            None,
            false,
        ),
        (
            "rm_index",
            doc,
            anchor(
                "pages/store.py",
                DiffSide::New,
                102,
                "        cur.execute(f\"CREATE INDEX IF NOT EXISTS {table}_tsv ON {table} USING gin (tsv)\")",
            ),
            MessageKind::Suggestion,
            "The index is created for each page",
            "This line runs for each page. It belongs where the table is created.",
            None,
            false,
        ),
        (
            "rm_cut",
            readers.clone(),
            anchor(
                "pages/query.py",
                DiffSide::New,
                61,
                "    return [Hit(text=rows[key][1][:280], **rows[key][2]) for key in best]",
            ),
            MessageKind::Question,
            "The excerpt stops at 280 characters",
            "The node shows this text in full. Is the cut here on purpose?",
            proof(Some("nodes"), "search/search.ts", 31, "return { json: { content: hit.text } };"),
            false,
        ),
        (
            "rm_test",
            readers,
            anchor("tests/test_split.py", DiffSide::New, 11, "def test_an_empty_page_has_no_part():"),
            MessageKind::Nitpick,
            "No test for a page without a title",
            "A page without a title is the most frequent case. No test covers it.",
            None,
            true,
        ),
    ];
    for (id, objective, anchor, kind, title, text, proof, aside) in drafts {
        demo.put(Change::Message(ReviewMessage {
            id: id.into(),
            pull: "pr_7".into(),
            objective,
            anchor,
            kind,
            title: title.into(),
            text: text.into(),
            original: Some(text.into()),
            proof,
            aside,
            state: MessageState::Draft,
            at: ago(12 * MINUTE),
        }));
    }
}

pub fn templates() -> Vec<ObjectiveTemplate> {
    [
        ("own-readers", "Nothing breaks for table readers", "Find readers in your other repos", 4),
        ("truth", "The description is accurate", "Check each claim in the code", 3),
        ("doc", "The architecture follows the doc", "Compare module links with the repo doc", 2),
        ("tests", "The tests cover the addition", "Remove the addition and see which tests fail", 0),
        ("general", "General review", "Look for bugs, flaws and edge cases", 0),
    ]
    .map(|(key, title, detail, uses)| ObjectiveTemplate {
        key: key.into(),
        title: title.into(),
        detail: detail.into(),
        builtin: !key.starts_with("own-"),
        changed: false,
        uses,
    })
    .into()
}

pub fn map() -> ArchMap {
    let module = |id: &str, label: &str, lines: (u32, u32), change: Change3| Module {
        id: id.into(),
        label: label.into(),
        files: 1,
        lines_before: lines.0,
        lines_after: lines.1,
        added: lines.1.saturating_sub(lines.0),
        removed: lines.0.saturating_sub(lines.1),
        change,
    };
    let link = |from: &str, to: &str, change: Change3| Link { from: from.into(), to: to.into(), change, line: None };
    let at =
        |path: &str, side: DiffSide, line: u32, text: &str| Anchor { path: path.into(), side, line, text: text.into() };
    let removed = at("pages/store.py", DiffSide::Old, 94, "            \"full_text\": page.text,");
    ArchMap {
        modules: vec![
            module("pages/cli", "cli", (120, 120), Change3::Same),
            module("pages/ingest", "ingest", (210, 210), Change3::Same),
            module("pages/split", "split", (48, 57), Change3::Changed),
            module("pages/store", "store", (160, 163), Change3::Changed),
            module("pages/query", "query", (96, 102), Change3::Changed),
            module("pages/client", "client", (180, 180), Change3::Same),
        ],
        links: vec![
            link("pages/cli", "pages/ingest", Change3::Same),
            link("pages/cli", "pages/query", Change3::Same),
            link("pages/ingest", "pages/client", Change3::Same),
            link("pages/ingest", "pages/split", Change3::Same),
            link("pages/ingest", "pages/store", Change3::Same),
            link("pages/query", "pages/store", Change3::Added),
            link("pages/query", "pages/split", Change3::Added),
        ],
        removed: vec![RemovedName {
            name: "full_text".into(),
            anchor: removed.clone(),
            readers: vec![Reader {
                repo: "nodes".into(),
                path: "search/operations.ts".into(),
                line: 48,
                text: "const text = row.metadata.full_text ?? row.text;".into(),
            }],
            common: false,
            ignored: false,
        }],
        points: vec![
            Point {
                kind: PointKind::StillRead { name: "full_text".into(), readers: 1 },
                subject: "table pages".into(),
                anchor: Some(removed),
                risk: 76,
                message: Some("rm_text".into()),
            },
            Point {
                kind: PointKind::NewLink { from: "pages/query".into(), to: "pages/split".into(), against: true },
                subject: "The search loads the page splitting".into(),
                anchor: Some(at(
                    "pages/query.py",
                    DiffSide::New,
                    51,
                    "    near = conn.execute(NEAREST.format(table=table), (vector, limit * 4)).fetchall()",
                )),
                risk: 65,
                message: None,
            },
            Point {
                kind: PointKind::NewLink { from: "pages/query".into(), to: "pages/store".into(), against: false },
                subject: "The search depends on the storage".into(),
                anchor: Some(at(
                    "pages/query.py",
                    DiffSide::New,
                    52,
                    "    words = conn.execute(WORDS.format(table=table), (text, limit * 4)).fetchall()",
                )),
                risk: 35,
                message: None,
            },
        ],
        unread: Vec::new(),
        took_ms: 184,
    }
}
