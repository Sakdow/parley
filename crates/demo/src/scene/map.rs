//! The map of the pull request `pr_7`: its modules, its files and its functions.

use protocol::*;

const STORE: &str = "pages/store.py";
const QUERY: &str = "pages/query.py";
const SPLIT: &str = "pages/split.py";
const INGEST: &str = "pages/ingest.py";
const CLI: &str = "pages/cli.py";
const CLIENT: &str = "pages/client.py";
const TEST: &str = "tests/test_split.py";

fn at(path: &str, line: u32, text: &str) -> Anchor {
    Anchor { path: path.into(), side: DiffSide::New, line, text: text.into() }
}

fn full_text() -> Anchor {
    Anchor { side: DiffSide::Old, ..at(STORE, 94, "            \"full_text\": page.text,") }
}

fn nearest() -> Anchor {
    at(QUERY, 51, "    near = conn.execute(NEAREST.format(table=table), (vector, limit * 4)).fetchall()")
}

fn words() -> Anchor {
    at(QUERY, 52, "    words = conn.execute(WORDS.format(table=table), (text, limit * 4)).fetchall()")
}

pub fn map() -> ArchMap {
    ArchMap {
        modules: modules(),
        links: vec![
            link(CLI, INGEST, Change3::Same, None),
            link(CLI, QUERY, Change3::Same, None),
            link(INGEST, CLIENT, Change3::Same, None),
            link(INGEST, SPLIT, Change3::Same, None),
            link(INGEST, STORE, Change3::Same, None),
            link(QUERY, STORE, Change3::Added, Some(words())),
            link(QUERY, SPLIT, Change3::Added, Some(nearest())),
        ],
        removed: vec![RemovedName {
            name: "full_text".into(),
            anchor: full_text(),
            readers: vec![Reader {
                repo: "nodes".into(),
                path: "search/operations.ts".into(),
                line: 48,
                text: "const text = row.metadata.full_text ?? row.text;".into(),
            }],
            common: false,
            ignored: false,
        }],
        points: points(),
        unread: Vec::new(),
        files: files(),
        functions: functions(),
        aside: vec![Aside { path: "README.md".into(), why: AsideWhy::Doc }],
        took_ms: 184,
    }
}

fn modules() -> Vec<Module> {
    let module = |id: &str, label: &str, before: u32, lines: (u32, u32), change: Change3| Module {
        id: id.into(),
        label: label.into(),
        files: 1,
        lines_before: before,
        lines_after: before + lines.0 - lines.1,
        added: lines.0,
        removed: lines.1,
        change,
    };
    vec![
        module(CLI, "cli", 120, (0, 0), Change3::Same),
        module(INGEST, "ingest", 210, (0, 0), Change3::Same),
        module(SPLIT, "split", 48, (11, 2), Change3::Changed),
        module(STORE, "store", 160, (5, 2), Change3::Changed),
        module(QUERY, "query", 96, (18, 3), Change3::Changed),
        module(CLIENT, "client", 180, (0, 0), Change3::Same),
        module("@tests", "tests", 5, (12, 2), Change3::Changed),
    ]
}

fn points() -> Vec<Point> {
    vec![
        Point {
            kind: PointKind::StillRead { name: "full_text".into(), readers: 1 },
            subject: "table pages".into(),
            anchor: Some(full_text()),
            risk: 76,
            message: Some("rm_text".into()),
        },
        Point {
            kind: PointKind::NewLink { from: QUERY.into(), to: SPLIT.into(), against: true },
            subject: "The search loads the page splitting".into(),
            anchor: Some(nearest()),
            risk: 65,
            message: None,
        },
        Point {
            kind: PointKind::NewLink { from: QUERY.into(), to: STORE.into(), against: false },
            subject: "The search depends on the storage".into(),
            anchor: Some(words()),
            risk: 35,
            message: None,
        },
    ]
}

fn link(from: &str, to: &str, change: Change3, line: Option<Anchor>) -> Link {
    Link { from: from.into(), to: to.into(), change, line }
}

fn file(path: &str, lines: (u32, u32), spot: Option<Anchor>, about: &str) -> MapPart {
    MapPart {
        id: path.into(),
        name: path.rsplit('/').next().unwrap_or(path).into(),
        path: path.into(),
        kind: PartKind::Code,
        change: if spot.is_some() { Change3::Changed } else { Change3::Same },
        added: lines.0,
        removed: lines.1,
        files: 1,
        at: None,
        before: None,
        after: None,
        spot,
        about: about.into(),
    }
}

fn files() -> MapLevel {
    let test = file(TEST, (12, 2), Some(at(TEST, 4, "def test_each_part_has_the_header():")), "");
    MapLevel {
        parts: vec![
            file(CLI, (0, 0), None, "The commands of the terminal."),
            file(INGEST, (0, 0), None, "Reads the pages of a space and writes their parts."),
            file(SPLIT, (11, 2), Some(at(SPLIT, 15, "def split(text, header=\"\"):")), "Cuts the text of a page."),
            file(
                STORE,
                (5, 2),
                Some(at(STORE, 94, "            \"part_count\": len(parts),")),
                "The tables of the pages.",
            ),
            file(QUERY, (18, 3), Some(nearest()), "Finds the parts that answer a question."),
            MapPart { name: "split".into(), kind: PartKind::Test, ..test },
        ],
        links: vec![
            link(CLI, INGEST, Change3::Same, Some(at(CLI, 6, "from pages.ingest import ingest_page"))),
            link(CLI, QUERY, Change3::Same, Some(at(CLI, 7, "from pages.query import search, show"))),
            link(INGEST, SPLIT, Change3::Same, Some(at(INGEST, 9, "from pages.split import split"))),
            link(INGEST, STORE, Change3::Same, Some(at(INGEST, 10, "from pages.store import insert_parts"))),
            link(QUERY, STORE, Change3::Added, Some(words())),
            link(QUERY, SPLIT, Change3::Added, Some(nearest())),
            link(TEST, SPLIT, Change3::Same, Some(at(TEST, 1, "from pages.split import split"))),
        ],
        more: 0,
    }
}

/// `lines` has the lines of the function before and after.
fn function(id: &str, lines: [Option<(u32, u32)>; 2], text: &str, about: &str) -> MapPart {
    let (path, name) = id.split_once('#').unwrap_or((id, id));
    let [before, after] = lines;
    let first = after.or(before).map_or(1, |(first, _)| first);
    MapPart {
        id: id.into(),
        name: name.into(),
        at: Some(at(path, first, text)),
        before,
        after,
        about: about.into(),
        ..file(path, (0, 0), None, "")
    }
}

fn functions() -> MapLevel {
    let same = |lines: (u32, u32)| [Some(lines), Some(lines)];
    let changed = |part: MapPart, lines: (u32, u32), spot: Anchor| MapPart {
        change: if part.before.is_some() { Change3::Changed } else { Change3::Added },
        added: lines.0,
        removed: lines.1,
        spot: Some(spot),
        ..part
    };
    let ask = "pages/cli.py#ask";
    let run = "pages/cli.py#ingest";
    let page = "pages/ingest.py#ingest_page";
    let split = "pages/split.py#split";
    let insert = "pages/store.py#insert_parts";
    let sql = "pages/store.py#insert_sql";
    let search = "pages/query.py#search";
    let merge = "pages/query.py#merge";
    let show = "pages/query.py#show";
    let title = "pages/split.py#title_of";
    MapLevel {
        parts: vec![
            function(ask, same((41, 55)), "def ask(question, limit=8):", "Answers a question in the terminal."),
            function(run, same((58, 77)), "def ingest(space):", "Reads all the pages of a space."),
            function(
                page,
                same((72, 101)),
                "def ingest_page(conn, table, page):",
                "Reads one page and writes its parts.",
            ),
            changed(
                function(
                    split,
                    [Some((15, 16)), Some((15, 25))],
                    "def split(text, header=\"\"):",
                    "Cuts a page at its headings.",
                ),
                (11, 2),
                at(SPLIT, 15, "def split(text, header=\"\"):"),
            ),
            function(title, [Some((19, 24)), Some((28, 33))], "def title_of(text):", "The first heading of a page."),
            changed(
                function(
                    insert,
                    [Some((87, 100)), Some((87, 103))],
                    "def insert_parts(conn, table, page, parts, vectors):",
                    "Writes the parts of a page with their vectors.",
                ),
                (5, 2),
                at(STORE, 94, "            \"part_count\": len(parts),"),
            ),
            function(sql, same((60, 71)), "def insert_sql(table):", ""),
            changed(
                function(
                    search,
                    [Some((50, 53)), Some((50, 59))],
                    "def search(conn, table, vector, text, limit):",
                    "Finds the parts that answer a question.",
                ),
                (9, 3),
                nearest(),
            ),
            changed(
                function(merge, [None, Some((62, 68))], "def merge(lists):", "Joins lists of parts."),
                (9, 0),
                at(QUERY, 62, "def merge(lists):"),
            ),
            function(show, [Some((56, 64)), Some((71, 79))], "def show(hits):", "Prints the parts with their address."),
        ],
        links: vec![
            link(
                ask,
                search,
                Change3::Same,
                Some(at(CLI, 47, "    hits = search(conn, table, vector, question, limit)")),
            ),
            link(ask, show, Change3::Same, Some(at(CLI, 48, "    show(hits)"))),
            link(run, page, Change3::Same, Some(at(CLI, 69, "        ingest_page(conn, table, page)"))),
            link(page, split, Change3::Same, Some(at(INGEST, 80, "    parts = split(page.text)"))),
            link(page, title, Change3::Same, Some(at(INGEST, 78, "    title = title_of(page.text)"))),
            link(
                page,
                insert,
                Change3::Same,
                Some(at(INGEST, 96, "    insert_parts(conn, table, page, parts, vectors)")),
            ),
            link(
                insert,
                sql,
                Change3::Changed,
                Some(at(STORE, 101, "        cur.executemany(insert_sql(table), rows)")),
            ),
            link(search, merge, Change3::Added, Some(at(QUERY, 53, "    best = merge([near, words])[:limit]"))),
        ],
        more: 0,
    }
}
