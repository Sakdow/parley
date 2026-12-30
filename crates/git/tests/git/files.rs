use crate::sandbox::Sandbox;
use git::Error;
use std::{fs, os::unix::fs::symlink};

#[test]
fn a_file_is_read_at_any_commit() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let first = work.head();
    work.write("a.txt", "new\n");
    work.write("my file é.bin", b"\0\xff");
    work.commit("second");
    assert_eq!(work.repo.show(&first, "a.txt").unwrap(), b"one\ntwo\nthree\n");
    assert_eq!(work.repo.show("HEAD", "a.txt").unwrap(), b"new\n");
    let binary = work.repo.show("HEAD", "my file é.bin").unwrap();
    assert!(binary == b"\0\xff" && git::is_binary(&binary));

    assert!(matches!(work.repo.show(&first, "my file é.bin"), Err(Error::NoFile { .. })));
    assert!(matches!(work.repo.show("HEAD", "src"), Err(Error::NoFile { .. })));
    assert!(matches!(work.repo.show("nope", "a.txt"), Err(Error::Failed { .. })));
    assert!(matches!(work.repo.show("HEAD", "/etc/hosts"), Err(Error::InvalidPath { .. })));
    assert!(matches!(work.repo.show("HEAD", ".git/config"), Err(Error::InvalidPath { .. })));
}

#[test]
fn a_file_too_large_to_show_is_an_error() {
    let sandbox = Sandbox::new();
    let work = sandbox.empty_repo("work");
    work.write_large("big", git::limits::SHOW_BYTES + 1);
    work.commit("big");
    assert!(matches!(work.repo.show("HEAD", "big"), Err(Error::TooLarge { .. })));
}

#[test]
fn many_files_of_a_commit_are_read_by_the_same_program() {
    let sandbox = Sandbox::new();
    let (parent, _) = sandbox.with_submodule();
    let first = parent.repo.objects("HEAD").unwrap();
    parent.write("a.txt", "new\n");
    parent.write("empty", "");
    parent.write("my file é.bin", b"\0\xff\n");
    parent.commit("third");
    let head = parent.repo.objects("HEAD").unwrap();
    for _ in 0..3 {
        assert_eq!(first.read("a.txt", 1000).unwrap().unwrap(), b"one\ntwo\nthree\n");
        assert_eq!(head.read("a.txt", 1000).unwrap().unwrap(), b"new\n");
        assert_eq!(head.read("empty", 1000).unwrap().unwrap(), b"");
        assert_eq!(head.read("my file é.bin", 1000).unwrap().unwrap(), b"\0\xff\n");
        assert_eq!(head.read("a.txt", 2).unwrap(), None, "too large");
        for absent in ["nope", "src", "libs/module", "a\nb", "with space"] {
            assert_eq!(head.read(absent, 1000).unwrap(), None, "{absent}");
        }
    }
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| assert_eq!(head.read("a.txt", 1000).unwrap().unwrap(), b"new\n"));
        }
    });
    assert_eq!(first.files().unwrap(), [".gitmodules", "a.txt", "src/lib.rs"]);
    assert!(parent.repo.objects("nope").is_err());
}

#[test]
fn the_list_of_files_follows_the_disk_or_a_commit() {
    let sandbox = Sandbox::new();
    let (parent, _) = sandbox.with_submodule();
    parent.write(".gitignore", "out/\n");
    parent.write("out/x", "x");
    parent.write("é b.txt", "b");
    parent.remove("a.txt");
    sandbox.repo("parent/nested");
    assert_eq!(parent.repo.list_files(None).unwrap(), [".gitignore", ".gitmodules", "src/lib.rs", "é b.txt"]);
    assert_eq!(parent.repo.list_files(Some("HEAD")).unwrap(), [".gitmodules", "a.txt", "src/lib.rs"]);
    assert_eq!(parent.repo.list_files(Some("HEAD~1")).unwrap(), ["a.txt", "src/lib.rs"]);
}

#[test]
fn a_level_of_the_tree_shows_folders_first_and_the_state_of_each_entry() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    work.write(".gitignore", "node_modules/\n*.log\n");
    work.write("file10.txt", "");
    work.write("file9.txt", "");
    work.write("docs/guide/a.md", "a");
    work.commit("more");
    work.write("node_modules/pkg/index.js", "x");
    work.write("docs/guide/b.md", "b");
    work.write("debug.log", "x");
    work.write(":(top) *.log", "x");
    work.write("a.txt", "changed");
    work.write("fresh/deep/x", "x");
    symlink("docs", work.root.join("link")).unwrap();
    work.write("node_modules/.pnpm/zod/index.js", "x");
    fs::create_dir(work.root.join("node_modules/@scope")).unwrap();
    symlink("../.pnpm/zod", work.root.join("node_modules/@scope/zod")).unwrap();

    let shown = |folder: &str| -> Vec<String> {
        let entries = work.repo.tree(folder).unwrap();
        let mark = |on: bool, mark: &'static str| if on { mark } else { "" };
        entries
            .iter()
            .map(|e| {
                format!("{}{}{}{}", e.path, mark(e.dir, "/"), mark(e.ignored, " ignored"), mark(e.changed, " changed"))
            })
            .collect()
    };
    assert_eq!(
        shown(""),
        [
            "docs/ changed",
            "fresh/ changed",
            "link/ changed",
            "node_modules/ ignored",
            "src/",
            ".gitignore",
            ":(top) *.log ignored",
            "a.txt changed",
            "debug.log ignored",
            "file9.txt",
            "file10.txt",
        ]
    );
    assert_eq!(shown("docs/guide/"), ["docs/guide/a.md", "docs/guide/b.md changed"]);
    assert_eq!(shown("fresh/deep"), ["fresh/deep/x changed"]);
    assert_eq!(shown("node_modules/pkg"), ["node_modules/pkg/index.js ignored"]);
    assert_eq!(shown("link"), ["link/guide/"]);
    assert_eq!(shown("node_modules/@scope"), ["node_modules/@scope/zod/ ignored"]);
    assert_eq!(shown("node_modules/@scope/zod"), ["node_modules/@scope/zod/index.js ignored"]);
    fs::create_dir(work.root.join("empty")).unwrap();
    assert!(shown("empty").is_empty());
    assert!(matches!(work.repo.tree("missing"), Err(Error::NoFile { .. })));
    assert!(matches!(work.repo.tree("../other"), Err(Error::InvalidPath { .. })));
}

#[test]
fn a_folder_of_a_submodule_shows_the_state_of_the_submodule() {
    let sandbox = Sandbox::new();
    let (parent, module) = sandbox.with_submodule();
    module.write("a.txt", "changed");
    module.write("src/new.rs", "");
    let entries = parent.repo.tree("libs/module").unwrap();
    let changed: Vec<_> = entries.iter().filter(|entry| entry.changed).map(|entry| entry.path.as_str()).collect();
    assert_eq!(changed, ["libs/module/src", "libs/module/a.txt"]);
    let inner = parent.repo.tree("libs/module/src").unwrap();
    assert_eq!((inner[1].path.as_str(), inner[1].changed), ("libs/module/src/new.rs", true));
}

#[test]
fn the_blame_gives_the_commit_of_each_line() {
    let sandbox = Sandbox::new();
    let work = sandbox.repo("work");
    let first = work.head();
    work.write("a.txt", "one\n2\nthree\n");
    work.run(&["commit", "--quiet", "--all", "--author=Other Person <o@forge.test>", "-m", "fix: the second line"]);
    let second = work.head();
    work.write("a.txt", "zero\none\n2\nthree\n");

    let lines = work.repo.blame("a.txt").unwrap();
    let shas: Vec<_> = lines.iter().map(|line| line.sha.as_str()).collect();
    assert_eq!(shas, ["", first.as_str(), second.as_str(), first.as_str()]);
    assert_eq!((lines[2].author.as_str(), lines[2].summary.as_str()), ("Other Person", "fix: the second line"));
    assert_eq!((lines[0].line, lines[3].line), (1, 4));
    assert!(lines[2].at.0 > 1_700_000_000_000);

    work.write("new.txt", "a\nb");
    assert_eq!(work.repo.blame("new.txt").unwrap().len(), 2);
    assert!(matches!(work.repo.blame("missing"), Err(Error::NoFile { .. })));
}

#[test]
fn the_submodules_of_a_commit_have_their_path_and_their_commit() {
    let sandbox = Sandbox::new();
    let (parent, module) = sandbox.with_submodule();
    let link = ("libs/module".to_string(), module.head());
    assert_eq!(parent.repo.submodules("HEAD").unwrap(), [link]);
    assert_eq!(parent.repo.submodules("HEAD~1").unwrap(), []);
    assert_eq!(module.repo.submodules("HEAD").unwrap(), []);
}
