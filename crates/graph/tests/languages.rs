//! The map of small repositories in each language.

mod common;

use common::{against, compare, compare_with, file_diff, links, subjects};
use graph::{MapInput, Memory, Options, graph, map};
use protocol::{Change3, DiffSide, FileStatus, PointKind};

#[test]
fn a_typescript_workspace_with_aliases() {
    let before = Memory::new([
        ("package.json", r#"{ "name": "root", "workspaces": ["packages/*", "app"] }"#),
        ("packages/core/package.json", r#"{ "name": "@team/core", "main": "dist/index.js" }"#),
        ("packages/core/src/index.ts", "export * from './text'\n"),
        ("packages/core/src/text.ts", "export const split = (a: string) => a.split(' ')\n"),
        ("app/package.json", r#"{ "name": "app", "dependencies": { "@team/core": "*" } }"#),
        ("app/tsconfig.json", "{ // paths\n \"compilerOptions\": { \"paths\": { \"~ui/*\": [\"./src/ui/*\"] } } }"),
        ("app/src/main.ts", "import Card from '~ui/card.vue'\nimport { split } from '@team/core'\n"),
        (
            "app/src/ui/card.vue",
            "<template/>\n<script setup lang=\"ts\">\nimport type { Row } from '../types'\n</script>\n",
        ),
        ("app/src/types.ts", "export interface Row { title: string }\n"),
        ("app/src/main.spec.ts", "import './main'\n"),
    ]);
    let mut after = before.clone();
    after.insert(
        "app/src/types.ts",
        "import { split } from '@team/core/text'\nexport interface Row { title: string }\n",
    );
    after.insert("app/src/main.ts", "import Card from '~ui/card.vue'\n");
    after.insert(
        "app/package.json",
        "{ \"name\": \"app\", \"dependencies\": {\n  \"@team/core\": \"*\",\n  \"chart-kit\": \"1\"\n } }",
    );

    let map = compare(&before, &after);
    assert_eq!(
        links(&map, Change3::Same),
        [
            "app/src/main.ts > app/src/ui/card.vue",
            "app/src/ui/card.vue > app/src/types.ts",
            "packages/core/src/index.ts > packages/core/src/text.ts",
        ]
    );
    assert_eq!(links(&map, Change3::Added), ["app/src/types.ts > packages/core/src/text.ts"]);
    assert_eq!(links(&map, Change3::Removed), ["app/src/main.ts > packages/core/src/index.ts"]);
    let removed =
        map.links.iter().find(|link| link.change == Change3::Removed).and_then(|link| link.line.clone()).unwrap();
    assert_eq!((removed.side, removed.line), (DiffSide::Old, 2));
    assert_eq!(subjects(&map, |kind| matches!(kind, PointKind::NewDependency { .. })), ["chart-kit"]);
}

#[test]
fn the_packages_of_go_are_folders() {
    let before = Memory::new([
        ("go.mod", "module example.test/app\n"),
        ("main.go", "package main\n\nimport \"example.test/app/web\"\n"),
        ("web/server.go", "package web\n\nimport (\n\t\"net/http\"\n\n\t\"example.test/app/store\"\n)\n"),
        ("web/page.go", "package web\n"),
        ("store/pg.go", "package store\n"),
        ("store/pg_test.go", "package store\n\nimport \"example.test/app/web\"\n"),
    ]);
    let mut after = before.clone();
    after.insert("store/pg.go", "package store\n\nimport _ \"example.test/app/web\"\n");

    let map = compare(&before, &after);
    assert_eq!(links(&map, Change3::Same), [". > web", "web > store"]);
    assert_eq!(links(&map, Change3::Added), ["store > web"]);
    assert_eq!(against(&map), ["store > web"]);
    let web = map.modules.iter().find(|module| module.id == "web").unwrap();
    assert_eq!((web.files, web.label.as_str(), web.change), (2, "web", Change3::Same));
    assert_eq!(map.points[0].subject, "store → web");
}

#[test]
fn a_link_against_the_order_of_the_folders() {
    let before = Memory::new([
        ("ui/page.py", "from service import mail\n"),
        ("service/mail.py", "from db import rows\n"),
        ("db/rows.py", ""),
        ("db/files.py", ""),
        ("ui/form.py", ""),
    ]);
    let mut after = before.clone();
    after.insert("db/files.py", "from ui import form\n");
    after.insert("ui/form.py", "from db import rows\n");
    let map = compare(&before, &after);
    assert_eq!(links(&map, Change3::Added), ["db/files.py > ui/form.py", "ui/form.py > db/rows.py"]);
    assert_eq!(against(&map), ["db/files.py > ui/form.py"]);
}

#[test]
fn a_rename_changes_no_link() {
    let before = Memory::new([
        ("pages/__init__.py", ""),
        ("pages/store.py", "from pages import common\n\ndef insert(): ...\n"),
        ("pages/common.py", ""),
        ("run.py", "from pages import store\n"),
    ]);
    let mut after = before.clone();
    after.remove("pages/store.py");
    after.insert("pages/database.py", "from pages import common\n\ndef insert(): ...\n");
    after.insert("run.py", "from pages import database\n");
    let files = [
        file_diff("pages/database.py".into(), Some("pages/store.py".into()), FileStatus::Renamed, "", ""),
        file_diff("run.py".into(), None, FileStatus::Modified, "from pages import store", "from pages import database"),
    ];
    let map = map(MapInput { before: &before, after: &after, files: &files, others: &[] }, &Options::default());
    assert_eq!(links(&map, Change3::Same), ["pages/database.py > pages/common.py", "run.py > pages/database.py"]);
    assert_eq!(map.links.len(), 2);
    assert!(map.removed.is_empty());
    assert!(map.modules.iter().all(|module| module.id != "pages/store.py"));
}

#[test]
fn a_renamed_go_package_changes_no_link() {
    let store = "package store\n\nimport \"example.test/app/rows\"\n";
    let main = |name: &str| format!("package main\n\nimport \"example.test/app/{name}\"\n");
    let before = Memory::new([
        ("go.mod", "module example.test/app\n"),
        ("main.go", &main("store")),
        ("store/pg.go", store),
        ("rows/row.go", "package rows\n"),
    ]);
    let mut after = before.clone();
    after.remove("store/pg.go");
    after.insert("database/pg.go", store);
    after.insert("main.go", main("database"));
    let files = [
        file_diff("database/pg.go".into(), Some("store/pg.go".into()), FileStatus::Renamed, "", ""),
        file_diff("main.go".into(), None, FileStatus::Modified, &main("store"), &main("database")),
    ];
    let map = map(MapInput { before: &before, after: &after, files: &files, others: &[] }, &Options::default());
    assert_eq!(links(&map, Change3::Same), [". > database", "database > rows"]);
    assert_eq!((map.links.len(), map.modules.len()), (2, 3));

    after.insert("store/other.go", "package store\n");
    let mut files = files.to_vec();
    files.push(file_diff("store/other.go".into(), None, FileStatus::Added, "", "package store\n"));
    let map = map_of(&before, &after, &files);
    assert_eq!(links(&map, Change3::Removed), [". > store", "store > rows"]);
    assert_eq!(links(&map, Change3::Added), [". > database", "database > rows"]);
    let store = map.modules.iter().find(|module| module.id == "store").unwrap();
    assert_eq!((store.change, store.lines_before, store.lines_after), (Change3::Changed, 3, 1));
}

#[test]
fn a_deleted_file_takes_its_links_and_its_names() {
    let before = Memory::new([
        ("a.ts", "import { load_rows } from './b'\n"),
        ("b.ts", "export function load_rows() {}\nexport function open_rows() {}\n"),
    ]);
    let mut after = before.clone();
    after.remove("b.ts");
    after.insert("a.ts", "export const open_rows = () => 1\n");
    let map = compare(&before, &after);
    assert_eq!(links(&map, Change3::Removed), ["a.ts > b.ts"]);
    let b = map.modules.iter().find(|module| module.id == "b.ts").unwrap();
    assert_eq!((b.change, b.lines_before, b.lines_after), (Change3::Removed, 2, 0));
    let names: Vec<&str> = map.removed.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["load_rows"]);
}

#[test]
fn an_unchanged_file_whose_import_finds_a_new_file() {
    let before = Memory::new([("a.py", "try:\n    import fast_rows\nexcept ImportError:\n    pass\n"), ("b.py", "")]);
    let mut after = before.clone();
    after.insert("fast_rows.py", "");
    let map = compare(&before, &after);
    assert_eq!(links(&map, Change3::Added), ["a.py > fast_rows.py"]);
    assert_eq!(map.points[0].anchor.as_ref().unwrap().text, "    import fast_rows");
}

#[test]
fn a_route_and_a_column_that_another_repository_reads() {
    let before = Memory::new([
        ("server.ts", "app.get('/pages/:id/lines', show)\napp.get('/pages/:id', show)\n"),
        ("db/001.sql", "CREATE TABLE sheets (sheet_key int, sheet_body text);\n"),
    ]);
    let mut after = before.clone();
    after.insert("server.ts", "app.get('/pages/:page', show)\n");
    after.insert("db/002.sql", "ALTER TABLE sheets DROP COLUMN sheet_body;\n");
    let client = Memory::new([(
        "src/client.py",
        "requests.get(f\"{BASE}/pages/{page.id}/lines?full=1\")\nrequests.get(f\"{BASE}/pages/{page.id}\")\nprint(row['sheet_body'])\n",
    )]);
    let map = compare_with(&before, &after, &[("client", &client)], &Options::default());
    let seen: Vec<_> = map
        .removed
        .iter()
        .map(|one| {
            (
                one.name.as_str(),
                one.anchor.path.as_str(),
                one.readers.iter().map(|reader| reader.line).collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(seen, [("/pages/:id/lines", "server.ts", vec![1]), ("sheet_body", "db/002.sql", vec![3])]);
    assert_eq!(subjects(&map, |kind| *kind == PointKind::Schema), ["ALTER TABLE sheets DROP COLUMN sheet_body"]);
}

#[test]
fn a_dependency_of_another_project_of_the_repository_is_not_new() {
    let before = Memory::new([
        ("api/requirements.txt", "web-kit==1\n"),
        ("jobs/pyproject.toml", "[project]\nname = \"jobs\"\ndependencies = []\n"),
        ("lib/pyproject.toml", "[project]\nname = \"shared-lib\"\n"),
    ]);
    let mut after = before.clone();
    after.insert(
        "jobs/pyproject.toml",
        "[project]\nname = \"jobs\"\ndependencies = [\"web_kit\", \"shared-lib\", \"timer\"]\n",
    );
    let map = compare(&before, &after);
    assert_eq!(subjects(&map, |kind| matches!(kind, PointKind::NewDependency { .. })), ["timer"]);
}

#[test]
fn a_name_that_many_files_contain_goes_last() {
    let row = "OUT = {\"batch_code\": 1, \"lot_code\": 2}\n";
    let mut before = Memory::new((0..30).map(|index| (format!("jobs/m{index}.py"), "print(row['batch_code'])\n")));
    before.insert("jobs/row.py", row);
    let mut after = before.clone();
    after.insert("jobs/row.py", "OUT = {}\n");
    let reader = Memory::new([("a.py", "row['batch_code']\nrow['batch_code']\nrow['lot_code']\n")]);
    let map = compare_with(&before, &after, &[("reader", &reader)], &Options::default());
    let names: Vec<_> = map.removed.iter().map(|one| (one.name.as_str(), one.common, one.readers.len())).collect();
    assert_eq!(names, [("lot_code", false, 1), ("batch_code", true, 2)]);
    assert_eq!(subjects(&map, |_| true), ["lot_code", "batch_code"]);
}

#[test]
fn a_migration_without_sql_is_a_schema_change() {
    let before = Memory::new([("app/models.py", "")]);
    let mut after = before.clone();
    after.insert(
        "app/migrations/0002_body.py",
        "class Migration:\n    operations = [migrations.RemoveField('page', 'x')]\n",
    );
    after.insert(
        "app/migrations/0003_title.py",
        "class Migration:\n    operations = [migrations.AddField('page', 'y')]\n",
    );
    let map = compare(&before, &after);
    let points: Vec<_> = map.points.iter().filter(|point| point.kind == PointKind::Schema).collect();
    assert_eq!(points.len(), 2);
    assert_eq!(points[0].subject, "app/migrations/0002_body.py");
    assert!(points[0].risk > points[1].risk);
}

#[test]
fn the_languages_that_the_map_cannot_read() {
    let before = Memory::new([("src/lib.rs", "a"), ("run.sh", "a"), ("old.php", "a"), ("app.yaml", "a"), ("a.py", "")]);
    let mut after = before.clone();
    for path in ["src/lib.rs", "run.sh", "app.yaml", "a.py", "style.css"] {
        after.insert(path, "import os\n");
    }
    let map = compare(&before, &after);
    assert_eq!(map.unread, ["Rust", "Shell"]);
    let modules: Vec<&str> = map.modules.iter().map(|module| module.id.as_str()).collect();
    assert_eq!(modules, ["a.py"]);
}

#[test]
fn a_large_map_opens_only_the_folders_with_changes() {
    let mut before = Memory::default();
    for folder in 0..6 {
        for file in 0..10 {
            before.insert(format!("f{folder}/m{file}.py"), format!("from f{} import m{file}\n", (folder + 1).min(5)));
        }
    }
    let mut after = before.clone();
    after.insert("f2/m0.py", "from f3 import m0\nfrom f5 import m1\n");
    let map = compare(&before, &after);
    let ids: Vec<&str> = map.modules.iter().map(|module| module.id.as_str()).collect();
    let open: Vec<String> = (0..10).map(|file| format!("f2/m{file}.py")).collect();
    let expected: Vec<&str> =
        ["f0", "f1"].into_iter().chain(open.iter().map(String::as_str)).chain(["f3", "f4", "f5"]).collect();
    assert_eq!(ids, expected);
    let f3 = map.modules.iter().find(|module| module.id == "f3").unwrap();
    assert_eq!((f3.files, f3.lines_after, f3.label.as_str()), (10, 10, "f3"));
    assert_eq!(links(&map, Change3::Added), ["f2/m0.py > f5"]);
    assert_eq!(map.links.iter().filter(|link| link.from == "f1").count(), 10);
    assert_eq!(map.links.iter().filter(|link| link.from == "f0").count(), 1);
}

#[test]
fn the_graph_of_one_version() {
    let source = Memory::new([
        ("pages/__init__.py", ""),
        ("pages/a.py", "from . import b\nfrom .c import x\n"),
        ("pages/b.py", "a\nb\n"),
        ("pages/c.py", ""),
    ]);
    let files: Vec<String> = ["pages/a.py", "pages/b.py"].map(str::to_string).into();
    let (modules, links) = graph(&source, &files, &Options::default());
    assert_eq!(modules.iter().map(|module| module.lines_after).collect::<Vec<_>>(), [2, 2]);
    assert!(modules.iter().all(|module| module.change == Change3::Same));
    assert_eq!(links.len(), 1);
    assert_eq!((links[0].to.as_str(), links[0].change, &links[0].line), ("pages/b.py", Change3::Same, &None));
}

#[test]
fn odd_inputs_do_not_stop_the_map() {
    let before = Memory::new([("a.ts", "import {"), ("b.py", "def ("), ("c.go", "package"), ("d.vue", "<script>")]);
    let mut after = before.clone();
    after.insert("a.ts", "import { x from './b");
    after.insert("b.py", "from import x\nimport\n");
    after.insert("c.go", "import (");
    after.insert("d.vue", "<script><script></script>");
    after.insert("package.json", "[");
    after.insert("pyproject.toml", "[[[");
    let map = compare(&before, &after);
    assert_eq!(map.links.len(), 0);

    let mut missing = common::diff(&before, &after);
    missing.push(file_diff("absent.py".into(), Some("gone.py".into()), FileStatus::Renamed, "", ""));
    let map = map_of(&before, &after, &missing);
    assert!(map.modules.iter().all(|module| module.id != "absent.py"));
    assert_eq!(compare(&Memory::default(), &Memory::default()).modules.len(), 0);
}

fn map_of(before: &Memory, after: &Memory, files: &[protocol::FileDiff]) -> protocol::ArchMap {
    map(MapInput { before, after, files, others: &[] }, &Options::default())
}
