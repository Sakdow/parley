//! A Python package that writes rows for a TypeScript repository. The pull request removes a key that the other
//! repository still reads, and adds two links.

mod common;

use common::{compare_with, links, subjects};
use graph::{Memory, Options};
use protocol::{Anchor, Change3, DiffSide, PointKind};

const QUERY: &str = r#"from pages.common import connect, embed


def search(question):
    with connect() as db:
        rows = db.execute(
            "SELECT text, metadata, embedding <=> %s AS distance FROM pages_table",
            (embed(question),),
        )
    return [row_of(row) for row in rows]


def row_of(row):
    return {"title": row[1]["title"], "snippet": row[0][:200], "full_text": row[1]["full_text"]}
"#;

const NEW_QUERY: &str = r#"from pages.common import connect, embed
from pages.markdown import strip_header
from .store import TABLE


def search(question):
    with connect() as db:
        rows = db.execute(
            f"SELECT text, metadata, embedding <=> %s AS distance FROM {TABLE}",
            (embed(question),),
        )
    return [row_of(row) for row in rows]


def row_of(row):
    return {"title": row[1]["title"], "excerpt": strip_header(row[0])}
"#;

const STORE: &str = r#"from pages import common

TABLE = "pages_table"


def init(db):
    db.execute(
        f"""
        CREATE TABLE IF NOT EXISTS {TABLE} (
            id bigserial PRIMARY KEY,
            text text NOT NULL
        )
        """
    )


def insert(db, page, body, chunks):
    metadata = {
        "page_id": page.id,
        "title": page.title,
        "full_text": body,
    }
    for chunk in chunks:
        db.execute(f"INSERT INTO {TABLE} (text, metadata) VALUES (%s, %s)", (chunk, metadata))
"#;

fn before() -> Memory {
    Memory::new([
        ("pyproject.toml", "[project]\nname = \"pages\"\ndependencies = [\n  \"driver\",\n]\n"),
        ("README.md", "# Pages\n"),
        ("ingest.py", "from pages import api, common, store\nfrom pages.markdown import to_markdown\n"),
        ("pages/__init__.py", ""),
        ("pages/common.py", "import os\n\n\ndef connect(): ...\n\n\ndef embed(text): ...\n"),
        ("pages/api.py", "from pages.common import connect\n\n\ndef fetch(page): ...\n"),
        (
            "pages/markdown.py",
            "from pages.api import fetch\n\n\ndef to_markdown(html): ...\n\n\ndef strip_header(text): ...\n",
        ),
        ("pages/query.py", QUERY),
        ("pages/store.py", STORE),
        ("tests/test_store.py", "from pages.store import insert\n\nROW = {\"full_text\": \"x\"}\n"),
    ])
}

fn after() -> Memory {
    let mut after = before();
    after.insert("pages/query.py", NEW_QUERY);
    after.insert(
        "pages/store.py",
        STORE
            .replace("        \"full_text\": body,\n", "")
            .replace("text text NOT NULL", "text text NOT NULL,\n            text_tsv tsvector"),
    );
    after.insert(
        "pyproject.toml",
        "[project]\nname = \"pages\"\ndependencies = [\n  \"driver\",\n  \"html-reader>=2\",\n]\n",
    );
    after.insert("README.md", "# Pages\n\nSearch in the pages.\n");
    after.insert("tests/test_query.py", "from pages import query, markdown, store\n");
    after
}

fn nodes() -> Memory {
    Memory::new([
        ("package.json", r#"{ "name": "nodes" }"#),
        (
            "src/search.node.ts",
            "interface Row {\n  title: string\n  full_text: string\n}\n\nexport function toItem(row: Row) {\n  const body = row.full_text ?? ''\n  if (!row.full_text) return null\n  return { body, snippet: row.snippet }\n}\n",
        ),
        ("src/search.node.test.ts", "expect(toItem({ full_text: 'x' })).toBeTruthy()\n"),
        ("dist/search.node.js", "row.full_text\n"),
        ("docs/rows.md", "The key full_text holds the page.\n"),
    ])
}

#[test]
fn the_two_links_and_the_removed_key_come_out() {
    let map = compare_with(&before(), &after(), &[("nodes", &nodes())], &Options::default());

    assert_eq!(links(&map, Change3::Same).len(), 8, "{:#?}", map.links);
    assert_eq!(links(&map, Change3::Added), ["pages/query.py > pages/markdown.py", "pages/query.py > pages/store.py"]);
    assert_eq!(links(&map, Change3::Removed), Vec::<String>::new());
    let line = map.links.iter().find(|link| link.to == "pages/markdown.py" && link.change == Change3::Added);
    assert_eq!(
        line.and_then(|link| link.line.clone()),
        Some(Anchor {
            path: "pages/query.py".into(),
            side: DiffSide::New,
            line: 2,
            text: "from pages.markdown import strip_header".into()
        })
    );

    let removed: Vec<(&str, bool)> = map.removed.iter().map(|one| (one.name.as_str(), one.common)).collect();
    assert_eq!(removed, [("full_text", false), ("snippet", true)]);
    let key = &map.removed[0];
    assert_eq!((key.anchor.path.as_str(), key.anchor.side, key.anchor.line), ("pages/query.py", DiffSide::Old, 14));
    let readers: Vec<_> = key.readers.iter().map(|one| (one.path.as_str(), one.line, one.text.trim())).collect();
    assert_eq!(
        readers,
        [
            ("src/search.node.ts", 3, "full_text: string"),
            ("src/search.node.ts", 7, "const body = row.full_text ?? ''"),
            ("src/search.node.ts", 8, "if (!row.full_text) return null"),
            ("src/search.node.test.ts", 1, "expect(toItem({ full_text: 'x' })).toBeTruthy()"),
        ]
    );
    assert!(key.readers.iter().all(|one| one.repo == "nodes"));
}

#[test]
fn the_points_start_with_the_highest_risk() {
    let map = compare_with(&before(), &after(), &[("nodes", &nodes())], &Options::default());
    let points: Vec<&str> = map.points.iter().map(|point| point.subject.as_str()).collect();
    assert_eq!(
        points,
        [
            "full_text",
            "html-reader",
            "CREATE TABLE IF NOT EXISTS TABLE",
            "query → markdown",
            "query → store",
            "snippet",
        ]
    );
    assert!(map.points.is_sorted_by(|a, b| a.risk >= b.risk));
    assert_eq!(map.points[0].kind, PointKind::StillRead { name: "full_text".into(), readers: 4 });
    assert!(common::against(&map).is_empty());
    let dependency = map.points[1].anchor.as_ref().unwrap();
    assert_eq!((dependency.path.as_str(), dependency.line), ("pyproject.toml", 5));
}

#[test]
fn the_tests_and_the_documents_have_their_own_weight() {
    let map = compare_with(&before(), &after(), &[], &Options::default());
    let module = |id: &str| map.modules.iter().find(|module| module.id == id).unwrap();

    let query = module("pages/query.py");
    assert_eq!((query.label.as_str(), query.change, query.files), ("query", Change3::Changed, 1));
    assert_eq!((query.lines_before, query.lines_after), (14, 16));
    assert_eq!(module("pages/api.py").change, Change3::Same);
    assert_eq!((module(graph::TESTS).files, module(graph::TESTS).change), (1, Change3::Added));
    assert_eq!((module(graph::DOCS).added, module(graph::DOCS).lines_after), (2, 3));
    assert_eq!(map.modules.len(), 9);
    assert!(map.unread.is_empty());
}

#[test]
fn a_name_that_the_user_ignores_makes_no_point() {
    let options = Options { ignored_names: vec!["full_text".into()], ..Options::default() };
    let map = compare_with(&before(), &after(), &[("nodes", &nodes())], &options);
    assert!(map.removed.iter().any(|one| one.name == "full_text" && one.ignored));
    assert_eq!(subjects(&map, |kind| matches!(kind, PointKind::StillRead { .. })), ["snippet"]);
}

#[test]
fn a_second_map_with_the_same_cache_gives_the_same_result() {
    let options = Options::default();
    let first = compare_with(&before(), &after(), &[("nodes", &nodes())], &options);
    let saved = serde_json::to_string(&*options.cache).unwrap();
    let options = Options { cache: std::sync::Arc::new(serde_json::from_str(&saved).unwrap()), ..Options::default() };
    let files = options.cache.len();
    assert!(files > 5);
    let second = compare_with(&before(), &after(), &[("nodes", &nodes())], &options);
    assert_eq!(options.cache.len(), files);
    assert_eq!(graph_of(first), graph_of(second));
}

fn graph_of(mut map: protocol::ArchMap) -> protocol::ArchMap {
    map.took_ms = 0;
    map
}
