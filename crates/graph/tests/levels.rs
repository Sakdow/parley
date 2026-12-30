//! The files and the functions of a pull request, with the links between them.

mod common;

use common::{compare, diff};
use graph::{MapInput, Memory, Options, map};
use protocol::{ArchMap, AsideWhy, Change3, MapDepth, MapLevel, PartKind};

/// `split.ts Changed`, and `(text.ts)` for a part without a change.
fn parts(level: &MapLevel) -> Vec<String> {
    let said = |id: &str, change| if change == Change3::Same { format!("({id})") } else { format!("{id} {change:?}") };
    level.parts.iter().map(|part| said(&part.id, part.change)).collect()
}

/// `a > b Added 4`
fn links(level: &MapLevel) -> Vec<String> {
    let line = |link: &protocol::Link| link.line.as_ref().map_or(0, |line| line.line);
    level.links.iter().map(|link| format!("{} > {} {:?} {}", link.from, link.to, link.change, line(link))).collect()
}

fn typescript() -> (Memory, Memory) {
    let before = Memory::new([
        (
            "web/route.ts",
            "import { split } from '../text/split'\nimport { read } from '../store'\nexport const action = async () => {\n  read(1)\n  return split('a', 1)\n}\n",
        ),
        ("web/route.test.ts", "import { action } from './route'\ntest('a', () => {\n  action()\n})\n"),
        (
            "web/other.ts",
            "import { split } from '../text/split'\nexport function show() {\n  return split('b', 2)\n}\n",
        ),
        (
            "text/split.ts",
            "import { trim } from './trim'\n\nexport function split(text, size) {\n  return trim(text)\n}\n",
        ),
        (
            "text/trim.ts",
            "// The spaces of a text.\nimport x from 'y'\n/** Removes the spaces. */\nexport function trim(text) {\n  return text\n}\n",
        ),
        ("store/index.ts", "export * from './read'\n"),
        ("store/read.ts", "export function read(id) {\n  return id\n}\n"),
        ("README.md", "Old\n"),
    ]);
    let mut after = before.clone();
    after.insert("web/route.ts", "import { split } from '../text/split'\nimport { read } from '../store'\nexport const action = async () => {\n  read(1)\n  return split('a')\n}\n");
    after.insert("web/route.test.ts", "import { action } from './route'\ntest('new', () => {\n  action()\n})\n");
    after.insert("text/split.ts", "import { trim } from './trim'\n\nexport function split(text) {\n  return paragraphs(trim(text))\n}\n\n// Cuts at the empty lines.\nfunction paragraphs(text) {\n  return text\n}\n");
    after.insert("README.md", "New\n");
    after.insert("package.json", "{}\n");
    (before, after)
}

#[test]
fn the_functions_of_a_typescript_change() {
    let (before, after) = typescript();
    let map = compare(&before, &after);
    assert_eq!(
        parts(&map.functions),
        [
            "(store/read.ts#read)",
            "text/split.ts#paragraphs Added",
            "text/split.ts#split Changed",
            "(text/trim.ts#trim)",
            "(web/other.ts#show)",
            "web/route.ts#action Changed",
        ]
    );
    assert_eq!(
        links(&map.functions),
        [
            "text/split.ts#split > text/split.ts#paragraphs Added 4",
            "text/split.ts#split > text/trim.ts#trim Changed 4",
            "web/other.ts#show > text/split.ts#split Same 3",
            "web/route.ts#action > store/read.ts#read Same 4",
            "web/route.ts#action > text/split.ts#split Changed 5",
        ]
    );
    let part = map.functions.part("text/split.ts#paragraphs").expect("the function is on the map");
    assert_eq!(
        (part.name.as_str(), part.about.as_str(), part.after),
        ("paragraphs", "Cuts at the empty lines.", Some((8, 10)))
    );
    let at = part.at.as_ref().expect("a function has its line");
    assert_eq!((at.line, at.text.as_str()), (8, "function paragraphs(text) {"));
}

#[test]
fn the_files_of_a_typescript_change() {
    let (before, after) = typescript();
    let map = compare(&before, &after);
    assert_eq!(
        parts(&map.files),
        [
            "(store/index.ts)",
            "(store/read.ts)",
            "text/split.ts Changed",
            "(text/trim.ts)",
            "(web/other.ts)",
            "web/route.test.ts Changed",
            "web/route.ts Changed",
        ]
    );
    let links = links(&map.files);
    assert!(links.contains(&"web/route.ts > text/split.ts Changed 5".into()), "the call changes: {links:?}");
    assert!(links.contains(&"web/route.test.ts > web/route.ts Same 1".into()), "{links:?}");
    let route = map.files.part("web/route.ts").expect("the file is on the map");
    assert_eq!((route.name.as_str(), route.kind), ("web", PartKind::Code), "`route` alone says nothing");
    assert_eq!(route.spot.as_ref().map(|spot| spot.line), Some(5));
    let test = map.files.part("web/route.test.ts").expect("the test is on the map");
    assert_eq!((test.name.as_str(), test.kind), ("web", PartKind::Test));
    assert_eq!(map.files.part("text/trim.ts").map(|part| part.about.as_str()), Some("The spaces of a text."));
    let aside: Vec<_> = map.aside.iter().map(|one| (one.path.as_str(), one.why)).collect();
    assert_eq!(aside, [("README.md", AsideWhy::Doc), ("package.json", AsideWhy::Settings)]);
}

#[test]
fn a_comment_has_a_path_through_the_code() {
    let (before, after) = typescript();
    let map = compare(&before, &after);
    let comment = map.functions.part("text/split.ts#split").and_then(|part| part.spot.clone()).expect("a changed line");
    let path = map.functions.path_to(&comment).expect("the line is in a function");
    let steps: Vec<_> = path.steps.iter().map(|step| step.part.as_str()).collect();
    assert_eq!(steps, ["web/route.ts#action", "text/split.ts#split", "text/split.ts#paragraphs", "text/trim.ts#trim"]);
    let level = map.level(MapDepth::Modules, &[]);
    assert_eq!(map.part_of(&level, MapDepth::Modules, &comment).map(|part| part.id.as_str()), Some("text/split.ts"));
}

#[test]
fn the_functions_of_a_python_change() {
    let before = Memory::new([
        (
            "pages/api.py",
            "from pages.store import Store\n\ndef fetch(store: Store):\n    return store.read()\n\ndef old():\n    return fetch(1)\n",
        ),
        (
            "pages/store.py",
            "class Store:\n    def read(self):\n        return self.rows()\n\n    def rows(self):\n        return []\n",
        ),
        ("tests/test_api.py", "from pages.api import fetch\n"),
    ]);
    let mut after = before.clone();
    after.insert(
        "pages/api.py",
        "from pages.store import Store\n\nLIMIT = fetch(3)\n\ndef fetch(store: Store):\n    return store.read(LIMIT)\n",
    );
    after.insert("tests/test_api.py", "from pages.api import fetch\nfetch(2)\n");
    let map = compare(&before, &after);
    assert_eq!(
        parts(&map.functions),
        [
            "pages/api.py Changed",
            "pages/api.py#fetch Changed",
            "pages/api.py#old Removed",
            "(pages/store.py#Store.read)",
        ]
    );
    assert_eq!(
        links(&map.functions),
        [
            "pages/api.py > pages/api.py#fetch Added 3",
            "pages/api.py#fetch > pages/store.py#Store.read Changed 6",
            "pages/api.py#old > pages/api.py#fetch Removed 7",
        ]
    );
    assert_eq!(
        links(&map.files),
        ["pages/api.py > pages/store.py Changed 6", "tests/test_api.py > pages/api.py Same 1"]
    );
}

#[test]
fn the_files_of_a_go_package_have_links_by_their_calls() {
    let before = Memory::new([
        ("go.mod", "module example.test/app\n"),
        ("web/server.go", "package web\n\nfunc Show() {\n\tlisten()\n}\n"),
        ("web/listen.go", "package web\n\nfunc listen() {\n}\n"),
        ("web/listen_test.go", "package web\n\nfunc TestA() {\n}\n"),
        ("store/pg.go", "package store\n\nfunc Open() {\n}\n"),
    ]);
    let mut after = before.clone();
    after.insert(
        "web/server.go",
        "package web\n\nimport \"example.test/app/store\"\n\nfunc Show() {\n\tlisten()\n\tstore.Open()\n}\n",
    );
    after.insert("web/listen.go", "package web\n\nfunc listen() {\n\treturn\n}\n");
    after.insert("web/listen_test.go", "package web\n\nfunc TestB() {\n}\n");
    let map = compare(&before, &after);
    assert_eq!(
        links(&map.files),
        [
            "web/server.go > store/pg.go Added 7",
            "web/server.go > web/listen.go Same 6",
            "web/listen_test.go > web/listen.go Same 0",
        ]
    );
    assert_eq!(
        links(&map.functions),
        ["web/server.go#Show > store/pg.go#Open Added 7", "web/server.go#Show > web/listen.go#listen Same 6"]
    );
}

#[test]
fn a_file_in_another_language_has_a_place_and_no_function() {
    let before = Memory::new([("app/page.rb", "def show\nend\n"), ("query.sql", "SELECT 1\n")]);
    let mut after = before.clone();
    after.insert("app/page.rb", "def show\n  1\nend\n");
    after.insert("query.sql", "SELECT 2\n");
    let map = compare(&before, &after);
    assert_eq!(parts(&map.files), ["app/page.rb Changed", "query.sql Changed"]);
    assert_eq!((map.functions, map.unread), (MapLevel::default(), vec!["Ruby".to_string()]));
}

#[test]
fn a_large_change_stays_readable() {
    let files = |add: &str| {
        let text = |n: usize| {
            let next = (n + 1) % 200;
            format!("import {{ run{next} }} from './f{next}'\nexport function run{n}() {{\n  run{next}({add})\n}}\n")
        };
        Memory::new((0..200).map(|n| (format!("src/f{n}.ts"), text(n))))
    };
    let (before, after) = (files(""), files("1"));
    let diffs = diff(&before, &after);
    let map: ArchMap =
        map(MapInput { before: &before, after: &after, files: &diffs, others: &[] }, &Options::default());
    assert_eq!((map.files.parts.len(), map.files.more), (36, 164));
    assert_eq!(map.aside.len(), 164);
    assert!(map.functions.parts.len() <= 52, "{}", map.functions.parts.len());
    assert_eq!(map.functions.parts.len() + map.functions.more as usize, 200);
}
