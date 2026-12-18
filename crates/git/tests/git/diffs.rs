use crate::sandbox::{Sandbox, strings};
use protocol::{FileDiff, FileStatus, LineKind};
use std::os::unix::fs::{PermissionsExt, symlink};

fn short(diff: &[FileDiff]) -> Vec<(&str, FileStatus, u32, u32)> {
    diff.iter().map(|file| (file.path.as_str(), file.status, file.added, file.removed)).collect()
}

#[test]
fn the_working_diff_has_staged_changed_new_and_deleted_files() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write("keep.txt", "k\n");
    work.write(".gitignore", "*.log\n");
    work.commit("more");
    work.write("a.txt", "one\n2\nthree\n");
    work.run(&["add", "a.txt"]);
    work.write("a.txt", "one\n2\nthree\nfour\n");
    work.remove("keep.txt");
    work.write("dir/new file.txt", "n1\nn2\n");
    work.write("skip.log", "no\n");
    let before = work.private_state();

    let diff = work.repo.working_diff(None, None).unwrap();
    assert_eq!(
        short(&diff),
        [
            ("a.txt", FileStatus::Modified, 2, 1),
            ("dir/new file.txt", FileStatus::Added, 2, 0),
            ("keep.txt", FileStatus::Deleted, 0, 1),
        ]
    );
    let kinds: Vec<_> = diff[0].hunks[0].lines.iter().map(|line| line.kind()).collect();
    assert_eq!(kinds, [LineKind::Same, LineKind::Removed, LineKind::Added, LineKind::Same, LineKind::Added]);
    assert_eq!(work.private_state(), before);

    let some = work.repo.working_diff(None, Some(&strings(&["dir/new file.txt"]))).unwrap();
    assert_eq!(short(&some), [("dir/new file.txt", FileStatus::Added, 2, 0)]);
    assert!(work.repo.working_diff(None, Some(&strings(&["src/lib.rs"]))).unwrap().is_empty());
}

#[test]
fn a_move_that_is_not_staged_is_a_rename() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write("moved.txt", "one\ntwo\nthree\nfour\n");
    work.remove("a.txt");
    let diff = work.repo.working_diff(None, None).unwrap();
    assert_eq!(short(&diff), [("moved.txt", FileStatus::Renamed, 1, 0)]);
    assert_eq!(diff[0].old_path.as_deref(), Some("a.txt"));
}

#[test]
fn names_modes_links_and_binary_files() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write("run.sh", "x\n");
    work.write("été ☕.txt", "é\n");
    work.write("link-to-be", "file\n");
    work.write("logo.bin", b"\0\x01\x02");
    work.commit("more");
    std::fs::set_permissions(work.root.join("run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    work.write("été ☕.txt", "è\n");
    work.write("tab\tand \"quote\".txt", "q\n");
    work.write("line\nbreak", "b\n");
    work.write("logo.bin", b"\0\x03");
    work.write("new.bin", b"\0");
    work.write("empty", "");
    work.remove("link-to-be");
    symlink("a.txt", work.root.join("link-to-be")).unwrap();
    work.write("crlf.txt", "one\r\ntwo");

    let diff = work.repo.working_diff(None, None).unwrap();
    let find = |path: &str| diff.iter().find(|file| file.path == path).unwrap_or_else(|| panic!("{path} in {diff:#?}"));
    assert_eq!(diff.len(), 9);
    assert_eq!((find("run.sh").status, find("run.sh").hunks.len()), (FileStatus::Modified, 0));
    assert_eq!(find("été ☕.txt").added, 1);
    assert_eq!(find("tab\tand \"quote\".txt").added, 1);
    assert_eq!(find("line\nbreak").added, 1);
    assert!(find("logo.bin").binary && find("new.bin").binary);
    assert_eq!((find("empty").status, find("empty").added), (FileStatus::Added, 0));
    assert_eq!((find("link-to-be").status, find("link-to-be").hunks.len()), (FileStatus::Modified, 2));
    assert_eq!(find("crlf.txt").hunks[0].lines[0].text, "one\r");
}

#[test]
fn a_conflict_shows_the_file_on_the_disk() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.run(&["switch", "--quiet", "--create", "other"]);
    work.write("a.txt", "other\n");
    work.commit("other");
    work.run(&["switch", "--quiet", "main"]);
    work.write("a.txt", "mine\n");
    work.commit("mine");
    assert!(!work.try_run(&["merge", "other"]).0);
    let diff = work.repo.working_diff(None, None).unwrap();
    assert_eq!(short(&diff), [("a.txt", FileStatus::Modified, 4, 0)]);
    assert_eq!(work.repo.status().unwrap().dirty, 1);
    assert!(matches!(work.repo.commit(&strings(&["a.txt"]), "no"), Err(git::Error::Busy { operation: "merge" })));
}

#[test]
fn the_range_diff_starts_at_the_merge_base() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let start = work.head();
    work.run(&["switch", "--quiet", "--create", "feature"]);
    work.write("src/lib.rs", "fn main() {\n    run();\n    stop();\n}\n");
    work.run(&["mv", "a.txt", "b.txt"]);
    let head = work.commit("feature");
    work.run(&["switch", "--quiet", "main"]);
    work.write("other.txt", "not in the pull request\n");
    work.commit("main moves");

    let diff = work.repo.range_diff("main", "feature").unwrap();
    assert_eq!(short(&diff), [("b.txt", FileStatus::Renamed, 0, 0), ("src/lib.rs", FileStatus::Modified, 1, 0)]);
    assert_eq!(diff[1].hunks[0].context, "");
    assert_eq!(work.repo.range_diff("main", &head).unwrap(), diff);
    assert_eq!(work.repo.merge_base("main", "feature").unwrap(), Some(start));

    work.run(&["switch", "--quiet", "--orphan", "alone"]);
    work.write("z", "z");
    work.commit("alone");
    assert_eq!(work.repo.merge_base("main", "alone").unwrap(), None);
    assert!(work.repo.range_diff("main", "alone").unwrap_err().to_string().contains("no merge base"));
    assert!(matches!(work.repo.range_diff("--output=/tmp/x", "main"), Err(git::Error::InvalidRev { .. })));
}

#[test]
fn a_file_over_the_limit_keeps_its_counts() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let lines = git::limits::DIFF_FILE_LINES + 1;
    work.write("big.txt", "x\n".repeat(lines as usize));
    work.write("a.txt", "one\n");
    let diff = work.repo.working_diff(None, None).unwrap();
    assert_eq!(short(&diff), [("a.txt", FileStatus::Modified, 0, 2), ("big.txt", FileStatus::Added, lines, 0)]);
    assert!(diff[1].cut && diff[1].hunks.is_empty() && !diff[0].cut);
    assert_eq!(work.repo.changed_lines("big.txt").unwrap(), [(1, lines)]);
}

#[test]
fn a_change_of_the_same_size_in_the_same_moment_is_seen() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    for turn in 0..20 {
        work.write("a.txt", format!("{turn:04}\n"));
        work.run(&["add", "a.txt"]);
        work.write("a.txt", format!("{:04}\n", turn + 5000));
        let diff = work.repo.working_diff(None, None).unwrap();
        assert_eq!(diff[0].hunks[0].lines.last().unwrap().text, format!("{:04}", turn + 5000));
    }
}

#[test]
fn a_diff_against_another_commit_sees_files_that_are_not_tracked() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let base = work.head();
    work.write("b.txt", "b\n");
    work.commit("b");
    work.write("c.txt", "c\n");
    let diff = work.repo.working_diff(Some(&base), None).unwrap();
    assert_eq!(short(&diff), [("b.txt", FileStatus::Added, 1, 0), ("c.txt", FileStatus::Added, 1, 0)]);
}

#[test]
fn the_changed_lines_are_those_of_the_file_on_the_disk() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let text: Vec<String> = (1..=20).map(|n| n.to_string()).collect();
    work.write("n.txt", text.join("\n") + "\n");
    work.commit("n");
    assert!(work.repo.changed_lines("n.txt").unwrap().is_empty());
    let mut edited = text.clone();
    edited[1] = "two".into();
    edited.remove(9);
    edited.extend(strings(&["21", "22"]));
    work.write("n.txt", edited.join("\n") + "\n");
    assert_eq!(work.repo.changed_lines("n.txt").unwrap(), [(2, 2), (20, 21)]);
    assert!(matches!(work.repo.changed_lines("../x"), Err(git::Error::InvalidPath { .. })));
}
