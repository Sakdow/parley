#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod common;

use common::{Folder, no_git};
use protocol::{FoundFile, Grep, Place};
use search::{Cancel, FileIndex, RepoRoot, grep, replace};

fn query(pattern: &str) -> Grep {
    Grep { repos: vec![], pattern: pattern.into(), regex: false, case: true, word: false, globs: vec![], limit: 1_000 }
}

fn roots(folders: &[(&str, &Folder)]) -> Vec<RepoRoot> {
    folders.iter().map(|(id, folder)| ((*id).into(), folder.path().to_owned())).collect()
}

fn find(roots: &[RepoRoot], query: &Grep) -> Vec<Place> {
    grep(roots, query, &Cancel::default()).unwrap()
}

fn paths(places: &[Place]) -> Vec<&str> {
    places.iter().map(|place| place.path.as_str()).collect()
}

fn all(index: &FileIndex) -> Vec<String> {
    let mut paths: Vec<_> = index.find("", &[], usize::MAX).into_iter().map(|FoundFile { path, .. }| path).collect();
    paths.sort();
    paths
}

#[test]
fn places_of_several_repositories() {
    let one = Folder::new(&[("b.txt", "x needle needle\nnothing\n"), ("a/z.txt", "é😀needle\r\n")]);
    let two = Folder::new(&[("c.txt", "no\n\nneedle")]);
    let places = find(&roots(&[("two", &two), ("one", &one)]), &query("needle"));
    let places: Vec<_> =
        places.iter().map(|p| (p.repo.as_str(), p.path.as_str(), p.line, p.column, p.text.as_str())).collect();
    assert_eq!(
        places,
        [
            ("two", "c.txt", 3, 1, "needle"),
            ("one", "a/z.txt", 1, 4, "é😀needle"),
            ("one", "b.txt", 1, 3, "x needle needle"),
            ("one", "b.txt", 1, 10, "x needle needle"),
        ]
    );
}

#[test]
fn the_search_obeys_git_and_the_globs() {
    let folder = Folder::new(&[
        (".gitignore", "target/\n*.log\n"),
        ("target/a.rs", "needle"),
        ("a.log", "needle"),
        (".git/config", "needle"),
        (".github/ci.yml", "needle"),
        ("src/a.rs", "needle"),
        ("src/a.ts", "needle"),
        ("tests/a.rs", "needle"),
    ]);
    let roots = roots(&[("r", &folder)]);
    assert_eq!(paths(&find(&roots, &query("needle"))), [".github/ci.yml", "src/a.rs", "src/a.ts", "tests/a.rs"]);
    let globs = |globs: &[&str]| Grep { globs: globs.iter().map(|glob| glob.to_string()).collect(), ..query("needle") };
    assert_eq!(paths(&find(&roots, &globs(&["*.rs", "!tests"]))), ["src/a.rs"]);
    assert!(find(&roots, &globs(&["*.log"])).is_empty(), "a glob does not show an ignored file");
}

#[test]
fn binary_files_and_long_lines() {
    let folder = Folder::new(&[]);
    folder.write("early.bin", b"\0\0needle\n");
    folder.write("late.bin", [b"needle\n".as_slice(), &b"text\n".repeat(50_000), b"\0"].concat());
    folder.write("long.js", format!("{}needle", "x".repeat(2_000_000)));
    folder.write("latin1.txt", b"\xe9 needle\n");
    let places = find(&roots(&[("r", &folder)]), &query("needle"));
    assert_eq!(paths(&places), ["latin1.txt", "long.js"]);
    assert_eq!((places[0].column, places[0].text.as_str()), (3, "\u{fffd} needle"));
    assert_eq!((places[1].column, places[1].text.len()), (2_000_001, 500));
}

#[test]
fn the_limit_gives_the_first_places() {
    let folder = Folder::new(&[]);
    for number in 0..300 {
        folder.write(&format!("{:02}/{number:03}.txt", number % 20), "needle\n".repeat(5));
    }
    let roots = roots(&[("r", &folder)]);
    let all = find(&roots, &Grep { limit: 10_000, ..query("needle") });
    assert_eq!(all.len(), 1_500);
    for limit in [0, 1, 7, 250] {
        assert_eq!(find(&roots, &Grep { limit, ..query("needle") }), all[..limit as usize]);
    }
}

#[test]
fn a_search_without_a_result_or_a_folder() {
    let folder = Folder::new(&[("a", "text")]);
    assert!(find(&roots(&[("r", &folder)]), &query("needle")).is_empty());
    assert!(find(&roots(&[("r", &folder)]), &query("")).is_empty());
    assert!(find(&[("r".into(), "/missing/folder".into())], &query("needle")).is_empty());
    let cancel = Cancel::default();
    cancel.cancel();
    assert!(grep(&roots(&[("r", &folder)]), &query("text"), &cancel).unwrap().is_empty());
}

#[test]
fn a_replacement_does_what_the_preview_shows() {
    let one = Folder::new(&[("a.txt", "old_id = old_key\r\nkeep\r\n"), ("b.txt", "nothing"), (".gitignore", "no\n")]);
    one.write("no", "old_id");
    let two = Folder::new(&[("c.txt", "é old_x")]);
    let roots = roots(&[("one", &one), ("two", &two)]);
    let query = Grep { regex: true, word: true, ..query(r"old_(\w+)") };
    let run = |dry| replace(&roots, &query, "new_${1}s", dry, &Cancel::default()).unwrap();

    let preview = run(true);
    assert_eq!(one.text("a.txt"), "old_id = old_key\r\nkeep\r\n");
    assert_eq!(preview.repos.len(), 2);
    let edit = &preview.repos[0].1[1];
    assert_eq!((edit.path.as_str(), edit.from, edit.to, edit.text.as_str()), ("a.txt", (1, 10), (1, 17), "new_keys"));
    assert_eq!(preview.repos[1].1[0].from, (1, 3));

    assert_eq!(run(false), preview);
    assert_eq!(one.text("a.txt"), "new_ids = new_keys\r\nkeep\r\n");
    assert_eq!((two.text("c.txt"), one.text("no")), ("é new_xs".into(), "old_id".into()));
    assert!(run(false).repos.is_empty());
}

#[cfg(unix)]
#[test]
fn a_replacement_keeps_the_permissions_and_says_what_failed() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let folder = Folder::new(&[("run.sh", "old"), ("closed/a.txt", "old"), ("z.txt", "old")]);
    let mode = |path: &str, mode: u32| {
        std::fs::set_permissions(folder.path().join(path), std::fs::Permissions::from_mode(mode)).unwrap();
    };
    symlink("z.txt", folder.path().join("link.txt")).unwrap();
    mode("run.sh", 0o755);
    mode("closed", 0o555);
    if std::fs::write(folder.path().join("closed/probe"), "").is_ok() {
        return eprintln!("skipped: this user can write everywhere");
    }
    let result = replace(&roots(&[("r", &folder)]), &query("old"), "new", false, &Cancel::default()).unwrap();
    mode("closed", 0o755);

    assert_eq!(
        (folder.text("run.sh"), folder.text("closed/a.txt"), folder.text("z.txt")),
        ("new".into(), "old".into(), "new".into())
    );
    assert_eq!(result.repos[0].1.len(), 2);
    assert_eq!(result.failed.len(), 1);
    assert_eq!(result.failed[0].1, "closed/a.txt");
    let metadata = |path: &str| std::fs::symlink_metadata(folder.path().join(path)).unwrap();
    assert_eq!(metadata("run.sh").permissions().mode() & 0o777, 0o755);
    assert!(metadata("link.txt").is_symlink(), "a link stays a link");
}

#[test]
fn the_replacement_stops_at_the_limit_of_the_preview() {
    let folder = Folder::new(&[("a", "x x"), ("b", "x x")]);
    let query = Grep { limit: 3, ..query("x") };
    replace(&roots(&[("r", &folder)]), &query, "y", false, &Cancel::default()).unwrap();
    assert_eq!((folder.text("a"), folder.text("b")), ("y y".into(), "y x".into()));
}

#[test]
fn the_index_has_the_files_that_git_sees() {
    if no_git() {
        return;
    }
    let folder = Folder::new(&[
        (".gitignore", "/dist\n*.tmp\n!important.tmp\nlogs/\n**/cache/*\n!**/cache/keep\n# comment\n\\#odd\nend \n"),
        ("web/.gitignore", "*.js\n!src/*.js\n/local\n"),
        ("web/src/.gitignore", "gen.js\n"),
        (".hidden/a", ""),
        ("dist/a", ""),
        ("web/dist/a", ""),
        ("a.tmp", ""),
        ("important.tmp", ""),
        ("logs/a", ""),
        ("web/logs/a", ""),
        ("logs.txt", ""),
        ("x/cache/keep", ""),
        ("x/cache/drop", ""),
        ("web/a.js", ""),
        ("web/src/a.js", ""),
        ("web/src/gen.js", ""),
        ("web/src/deep/a.js", ""),
        ("web/local", ""),
        ("web/x/local", ""),
        ("#odd", ""),
        ("end", ""),
        ("with space/é.rs", ""),
    ]);
    folder.git(&["init", "-q"]);
    folder.write(".git/info/exclude", "private\n");
    folder.write("private", "");
    folder.write("inner/file", "");
    folder.write("inner/.git", "gitdir: ../.git/modules/inner\n");

    let listed = folder.git(&["ls-files", "-z", "--cached", "--others", "--exclude-standard"]);
    let mut listed: Vec<_> = listed.split('\0').filter(|p| !p.is_empty() && !p.starts_with("inner")).collect();
    listed.sort();
    let mut index = FileIndex::read("r".into(), folder.path()).unwrap();
    assert_eq!(all(&index), listed);

    let every: Vec<String> =
        ["web", "x", "dist/a", "a.tmp", "web/src/gen.js", "private", "inner/file", "inner", ".git/HEAD"]
            .map(String::from)
            .to_vec();
    index.update(&every);
    assert_eq!(all(&index), listed, "an update obeys the same rules");
}

#[test]
fn the_index_follows_the_changes() {
    let folder = Folder::new(&[("a/b/one.rs", ""), ("a/b/two.rs", ""), ("a-b.rs", ""), ("c.rs", "")]);
    let mut index = FileIndex::read("r".into(), folder.path()).unwrap();
    let update = |index: &mut FileIndex, paths: &[&str]| {
        index.update(&paths.iter().map(|path| path.to_string()).collect::<Vec<_>>());
        all(index)
    };
    assert_eq!(index.len(), 4);

    folder.write("new/deep/x.rs", "");
    assert_eq!(update(&mut index, &["new"]), ["a-b.rs", "a/b/one.rs", "a/b/two.rs", "c.rs", "new/deep/x.rs"]);

    std::fs::rename(folder.path().join("a"), folder.path().join("moved")).unwrap();
    std::fs::remove_file(folder.path().join("c.rs")).unwrap();
    let expected = ["a-b.rs", "moved/b/one.rs", "moved/b/two.rs", "new/deep/x.rs"];
    assert_eq!(update(&mut index, &["a", "moved", "c.rs", "c.rs", "never"]), expected);

    folder.write(".gitignore", "moved/\n");
    assert_eq!(update(&mut index, &[".gitignore"]), [".gitignore", "a-b.rs", "new/deep/x.rs"]);
    folder.write("new/.gitignore", "deep\n");
    assert_eq!(update(&mut index, &["new/.gitignore"]), [".gitignore", "a-b.rs", "new/.gitignore"]);

    std::fs::remove_dir_all(folder.path().join("new")).unwrap();
    std::fs::write(folder.path().join("new"), "now a file").unwrap();
    assert_eq!(update(&mut index, &["new"]), [".gitignore", "a-b.rs", "new"]);
    assert_eq!(update(&mut index, &[""]), [".gitignore", "a-b.rs", "new"]);
}

#[test]
fn an_index_needs_a_folder() {
    let error = FileIndex::read("r".into(), "/missing/folder".as_ref()).unwrap_err();
    assert!(error.to_string().contains("/missing/folder does not exist"), "{error}");
}
