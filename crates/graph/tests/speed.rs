//! A repository of 3 000 files with 300 changed files.

mod common;

use common::{diff, links};
use graph::{MapInput, Memory, Options, Other, map};
use protocol::Change3;
use std::fmt::Write;
use std::time::{Duration, Instant};

const FILES: usize = 3_000;
const CHANGED: usize = 300;
const PER_FOLDER: usize = 20;
const LIMIT: Duration = Duration::from_secs(2);

fn path(index: usize) -> String {
    let folder = index / PER_FOLDER;
    if index.is_multiple_of(2) {
        format!("web/part{folder}/view{index}.ts")
    } else {
        format!("core/pack{folder}/job{index}.py")
    }
}

/// About 6 KB, as a usual source file. A file imports files with a higher number only.
fn text(index: usize, is_new: bool) -> String {
    let mut text = String::new();
    let targets: Vec<usize> = (1..=8).map(|step| index + 2 * (step * step + step)).filter(|to| *to < FILES).collect();
    let python = !index.is_multiple_of(2);
    for to in &targets {
        let folder = to / PER_FOLDER;
        let _ = if python {
            writeln!(text, "from core.pack{folder}.job{to} import run_{to}")
        } else {
            writeln!(text, "import {{ show{to} }} from '../part{folder}/view{to}'")
        };
    }
    let key = if is_new { "renamed_key" } else { "shared_key" };
    for block in 0..25 {
        let _ = if python {
            writeln!(
                text,
                "\n\ndef run_{index}_{block}(rows, limit=10):\n    result = []\n    for row in rows[:limit]:\n        if row[\"id\"] > {block}:\n            result.append({{\"id\": row[\"id\"], \"{key}_{index}\": row[\"title\"]}})\n    return result"
            )
        } else {
            writeln!(
                text,
                "\nexport function show{index}b{block}(rows: Row[], limit = 10) {{\n  return rows.slice(0, limit)\n    .filter((row) => row.id > {block})\n    .map((row) => ({{ id: row.id, {key}_{index}: `${{row.title}}` }}))\n}}"
            )
        };
    }
    text
}

#[test]
fn a_large_pull_request_in_a_large_repository() {
    let before = Memory::new((0..FILES).map(|index| (path(index), text(index, false))));
    let mut after = before.clone();
    let changed: Vec<usize> = (0..FILES).step_by(FILES / CHANGED).map(|index| index + index / 10 % 2).collect();
    for index in &changed {
        let mut text = text(*index, true);
        if index.is_multiple_of(2) {
            text.insert_str(0, &format!("import '../part0/view{}'\n", index % PER_FOLDER + 2));
        }
        after.insert(path(*index), text);
    }
    let reader =
        Memory::new((0..FILES).map(|index| (format!("src/node{index}.ts"), format!("row.shared_key_{index}\n"))));
    let files = diff(&before, &after);
    assert_eq!(files.len(), CHANGED);

    let options = Options::default();
    let others = [Other { name: "reader", source: &reader }];
    let run = || {
        let started = Instant::now();
        let map = map(MapInput { before: &before, after: &after, files: &files, others: &others }, &options);
        (map, started.elapsed())
    };
    let (first, cold) = run();
    let (second, warm) = run();
    let build = if cfg!(debug_assertions) { "debug" } else { "release" };
    println!(
        "{build}: {cold:?} without a cache, {warm:?} with it. {} modules, {} links, {} files read.",
        first.modules.len(),
        first.links.len(),
        options.cache.len()
    );

    assert_eq!(first.removed.len(), CHANGED);
    assert!(first.removed.iter().all(|one| one.readers.len() == 1 && !one.common));
    assert!(links(&first, Change3::Added).len() > 100);
    assert!(links(&first, Change3::Removed).is_empty());
    assert_eq!(first.links, second.links);
    if !cfg!(debug_assertions) {
        assert!(cold < LIMIT, "{cold:?} is more than {LIMIT:?}");
    }
}
