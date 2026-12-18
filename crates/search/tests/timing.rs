#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod common;

use common::Folder;
use protocol::Grep;
use search::{Cancel, FileIndex, fuzzy, grep, replace};
use std::time::{Duration, Instant};

const FOLDERS: [&str; 10] =
    ["src", "components", "services", "orders", "utils", "tests", "api", "models", "shared", "views"];
const NAMES: [&str; 12] = [
    "index",
    "user_service",
    "OrderList",
    "main",
    "config",
    "parser",
    "http-client",
    "state",
    "Button",
    "types",
    "stock_import",
    "helpers",
];
const FILES: usize = 50_000;
/// The targets are for the release mode.
const STRICT: bool = !cfg!(debug_assertions);

fn path(number: usize) -> String {
    let folder = |level: usize| FOLDERS[number / 20 / 10_usize.pow(level as u32) % 10];
    let package = number / 2_000;
    let name = NAMES[number % 12];
    format!("packages/pack{package}/{}/{}/{}/{name}_{}.ts", folder(0), folder(1), folder(2), number % 20)
}

/// The best of some runs, because the other programs of the computer only make a run slower.
fn best(runs: usize, mut work: impl FnMut()) -> Duration {
    let run = |_| {
        let start = Instant::now();
        work();
        start.elapsed()
    };
    (0..runs).map(run).min().unwrap_or_default()
}

fn check(what: &str, time: Duration, limit: Duration) {
    println!("{what}: {time:?}");
    assert!(!STRICT || time < limit, "{what}: {time:?}, more than {limit:?}");
}

#[test]
fn durations_with_50_000_files() {
    let folder = Folder::new(&[(".gitignore", "node_modules\n")]);
    let text = "const value = compute(input)\n".repeat(40);
    for number in 0..FILES {
        let text = if number % 5_000 == 4_999 {
            "a rare needle"
        } else if number % 5 == 0 {
            &text
        } else {
            ""
        };
        folder.write(&path(number), text);
    }
    let root = [("r".into(), folder.path().to_owned())];

    let mut index = FileIndex::read("r".into(), folder.path()).unwrap();
    assert_eq!(index.len(), FILES + 1);
    let read = best(3, || drop(FileIndex::read("r".into(), folder.path()).unwrap()));
    check("read the index", read, Duration::from_millis(500));

    for text in ["s", "e", "src", "us", "ordlist", "userservice", "orders/main", "shared button 7", "zzzz", "qx", ""] {
        let time = best(30, || drop(index.find(text, &["nothing".into()], 50)));
        check(&format!("find {text:?}"), time, Duration::from_millis(5));
    }

    let one = [path(7)];
    check("update one known path", best(15, || index.update(&one)), Duration::from_millis(2));
    let many: Vec<_> = (0..1_000).map(|number| path(number * 7)).collect();
    check("update 1 000 paths", best(5, || index.update(&many)), Duration::from_millis(50));

    let query = |pattern: &str, limit| Grep {
        repos: vec![],
        pattern: pattern.into(),
        regex: false,
        case: false,
        word: false,
        globs: vec![],
        limit,
    };
    let cancel = Cancel::default();
    let search = |pattern: &str, limit| grep(&root, &query(pattern, limit), &cancel).unwrap().len();
    assert_eq!(search("needle", 1_000), 10);
    check("grep a rare text", best(3, || assert_eq!(search("needle", 1_000), 10)), Duration::from_secs(1));
    check("grep a frequent text", best(3, || assert_eq!(search("value", 1_000), 1_000)), Duration::from_millis(500));
    let preview = best(3, || drop(replace(&root, &query("needle", 1_000), "x", true, &cancel).unwrap()));
    check("preview a replacement", preview, Duration::from_secs(1));

    let stop = Cancel::default();
    let start = std::thread::scope(|scope| {
        scope.spawn(|| grep(&root, &query("nothing has this", 1_000), &stop).unwrap());
        std::thread::sleep(Duration::from_millis(20));
        stop.cancel();
        Instant::now()
    });
    check("stop a search", start.elapsed(), Duration::from_millis(50));
}

#[test]
fn duration_of_a_palette_with_1_000_commands() {
    let commands: Vec<String> =
        (0..1_000).map(|number| format!("{}: {} {number}", FOLDERS[number % 10], NAMES[number % 12])).collect();
    check("fuzzy on 1 000 names", best(15, || drop(fuzzy("ord list", &commands))), Duration::from_millis(5));
}
