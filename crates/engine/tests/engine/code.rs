//! The Code tab: the files that the user writes while Claude works, the search and the tests.

use crate::app::{App, Window, until};
use fake_claude::Scenario;
use protocol::*;
use std::{ffi::OsStr, fs, os::unix::fs::PermissionsExt, path::PathBuf, sync::OnceLock};

const TEXT: &str = "one\ntwo\nthree\nfour\nfive\n";

struct Desk {
    app: App,
    window: Window,
    folder: std::path::PathBuf,
    repo: RepoId,
    workspace: WorkspaceId,
}

impl Desk {
    fn new(files: &[(&str, &str)]) -> Self {
        let app = App::new(Scenario::new());
        let folder = app.repo("nodes", files);
        let mut window = app.window();
        let workspace = window.workspace("Work", &[&folder]);
        let repo = window.repo("nodes");
        Self { app, window, folder, repo, workspace }
    }

    /// With the false language server. `config` says how it behaves.
    fn typescript(config: &str) -> Self {
        let files = [("a.ts", "const name = 1;\n"), ("fake.json", config), (".gitignore", "node_modules\nfake.log\n")];
        let desk = Self::new(&files);
        let tools = desk.folder.join("node_modules/.bin");
        fs::create_dir_all(&tools).unwrap();
        std::os::unix::fs::symlink(language_server(), tools.join("vtsls")).unwrap();
        desk
    }

    fn file(&mut self, path: &str, rev: Option<&str>) -> Result<FileText, Refusal> {
        let query = Query::File { repo: self.repo.clone(), path: path.into(), rev: rev.map(String::from) };
        self.window.ask(query).map(|reply| match reply {
            Reply::File(file) => file,
            other => panic!("{other:?}"),
        })
    }

    fn write(&mut self, path: &str, text: &str, base: &str) -> Result<(), Refusal> {
        let (repo, path, text, base) = (self.repo.clone(), path.into(), text.into(), base.into());
        self.window.command(Command::WriteFile { repo, path, text, base })
    }

    /// What the engine said about the last save.
    fn saved(&self) -> (String, Vec<(u32, u32)>, bool) {
        let saves = self.window.live.iter().rev().find_map(|live| match live {
            Live::FileSaved { hash, changed, merged, .. } => Some((hash.clone(), changed.clone(), *merged)),
            _ => None,
        });
        saves.expect("the news comes before the answer")
    }

    /// Waits until the last news about the problems has this number of them.
    fn problems(&mut self, count: usize) {
        self.window.until("the problems", |window| {
            let last = window.live.iter().rev().find_map(|live| match live {
                Live::Problems { problems, .. } => Some(problems.len()),
                _ => None,
            });
            (last == Some(count)).then_some(())
        });
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.folder.join(path)).unwrap()
    }
}

#[test]
fn the_text_of_the_user_and_the_text_of_claude_stay_together() {
    let mut desk = Desk::new(&[("a.txt", TEXT)]);
    let open = desk.file("a.txt", None).unwrap();
    assert_eq!((open.text.as_str(), open.binary), (TEXT, false));
    fs::write(desk.folder.join("a.txt"), TEXT.replace("five", "FIVE")).unwrap();
    desk.write("a.txt", &TEXT.replace("one", "ONE"), &open.hash).unwrap();
    assert_eq!(desk.read("a.txt"), "ONE\ntwo\nthree\nfour\nFIVE\n");
    let (hash, changed, merged) = desk.saved();
    assert!(merged, "the window does not have the line of Claude");

    let open = desk.file("a.txt", None).unwrap();
    assert_eq!((&hash, &changed), (&open.hash, &open.changed));
    assert_eq!(open.changed, [(1, 1), (5, 5)], "the lines that differ from the last commit");
    let before = desk.file("a.txt", Some("HEAD")).unwrap();
    assert_eq!(before.text, TEXT);

    desk.write("a.txt", "one\n", &hash).unwrap();
    let (next, _, merged) = desk.saved();
    assert!(!merged);
    desk.write("a.txt", "two\n", &next).unwrap();
    assert_eq!(desk.read("a.txt"), "two\n", "the hash of a save is the base of the next one");
}

#[test]
fn the_language_server_reads_the_text_that_is_not_saved() {
    let mut desk = Desk::typescript("{}");
    desk.file("a.ts", None).unwrap();
    let (repo, path) = (desk.repo.clone(), "a.ts".to_string());
    let edit =
        |text: Option<&str>| Command::EditFile { repo: repo.clone(), path: path.clone(), text: text.map(String::from) };
    desk.window.command(edit(Some("BAD;\nconst name = 1;\n"))).unwrap();
    desk.problems(1);

    // Something else writes the file, and the text of the window stays.
    fs::write(desk.folder.join("a.ts"), "const other = 2;\n").unwrap();
    desk.window.until("the new file", |window| {
        window
            .live
            .iter()
            .any(|live| matches!(live, Live::FilesChanged { paths, .. } if paths.contains(&path)))
            .then_some(())
    });
    let at = |line| Place { repo: repo.clone(), path: path.clone(), line, column: 7, text: String::new() };
    let mut lines = |query: Query| {
        let Reply::Places(places) = desk.window.ask(query).unwrap() else { panic!("no places") };
        places.iter().map(|place| place.line).collect::<Vec<_>>()
    };
    assert_eq!(lines(Query::Definition { at: at(2), text: None }), [2]);
    let text = Some("\n\nconst name = name;\n".to_string());
    assert_eq!(lines(Query::References { at: at(3), text }), [3, 3]);

    desk.window.command(edit(Some("BAD;\n"))).unwrap();
    desk.problems(1);
    desk.window.command(edit(None)).unwrap();
    desk.problems(0);
}

#[test]
fn a_server_that_crashed_too_often_starts_again_by_hand() {
    let mut desk = Desk::typescript(r#"{"crash_on": ["textDocument/didOpen"]}"#);
    desk.file("a.ts", None).unwrap();
    let crashed = |window: &mut Window| {
        let is = |server: &&LanguageServer| matches!(server.state, LanguageState::Crashed { .. });
        window.until("the crash", |window| server(window).filter(is).cloned())
    };
    let LanguageServer { repo, language, .. } = crashed(&mut desk.window);
    let mut second = desk.app.window();
    second.ask(Query::File { repo: repo.clone(), path: "a.ts".into(), rev: None }).unwrap();
    crashed(&mut second);

    fs::write(desk.folder.join("fake.json"), "{}").unwrap();
    desk.window.command(Command::InstallLanguage { repo, language }).unwrap();
    desk.window.until("the server", |window| {
        server(window).is_some_and(|server| matches!(server.state, LanguageState::Ready { .. })).then_some(())
    });
}

/// The last news about the language server that this window heard.
fn server(window: &Window) -> Option<&LanguageServer> {
    window.live.iter().rev().find_map(|live| match live {
        Live::Language(server) => Some(server),
        _ => None,
    })
}

/// The false language server of the crate `editor`. Cargo does not compile the binary of a dependency.
fn language_server() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    let build = || {
        let claude = fake_claude::bin_path();
        let profile = claude.parent().unwrap();
        let name = profile.file_name().and_then(OsStr::to_str).unwrap();
        let mut cargo = std::process::Command::new(env!("CARGO"));
        cargo.args(["build", "--quiet", "-p", "editor", "--bin", "fake-tool"]);
        cargo.args(["--profile", if name == "debug" { "dev" } else { name }]);
        assert!(cargo.arg("--target-dir").arg(profile.parent().unwrap()).status().unwrap().success());
        profile.join("fake-tool")
    };
    BIN.get_or_init(build).clone()
}

#[test]
fn two_versions_of_one_line_wait_for_a_choice() {
    let mut desk = Desk::new(&[("a.txt", TEXT)]);
    let open = desk.file("a.txt", None).unwrap();
    fs::write(desk.folder.join("a.txt"), TEXT.replace("two", "Claude")).unwrap();
    let refusal = desk.write("a.txt", &TEXT.replace("two", "user"), &open.hash).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::Changed);
    assert_eq!(desk.read("a.txt"), TEXT.replace("two", "Claude"), "nothing is lost on the disk");
    let decision = desk.window.until("the question", |window| {
        let is_conflict = |d: &&Decision| matches!(d.kind, DecisionKind::Conflict { .. });
        window.replica.decisions.values().find(is_conflict).map(|decision| decision.id.clone())
    });
    desk.window.decide(&decision, Answer::Keep { side: Side::Yours }).unwrap();
    let wanted = TEXT.replace("two", "user");
    until("the version of the user", || (desk.read("a.txt") == wanted).then_some(()));
}

#[test]
fn a_new_file_exists_after_its_first_save_and_a_path_stays_in_the_repository() {
    let mut desk = Desk::new(&[("a.txt", TEXT)]);
    desk.write("docs/new.md", "# New\n", "").unwrap();
    assert_eq!(desk.read("docs/new.md"), "# New\n");
    let status = desk.window.until("the new file in the status", |window| {
        window.replica.status.get(&desk.repo).filter(|status| status.dirty > 0).cloned()
    });
    assert_eq!(status.dirty, 1);
    let Reply::Tree(tree) = desk.window.ask(Query::Tree { repo: desk.repo.clone(), folder: String::new() }).unwrap()
    else {
        panic!()
    };
    let names: Vec<(&str, bool, bool)> = tree.iter().map(|e| (e.name.as_str(), e.dir, e.changed)).collect();
    assert_eq!(names, [("docs", true, true), ("a.txt", false, false)]);
    for path in ["../out.txt", "/etc/hosts", "docs/../../out.txt"] {
        assert!(desk.write(path, "x", "").is_err(), "{path}");
        assert!(desk.file(path, None).is_err(), "{path}");
    }
    assert!(!desk.app.path("repos/out.txt").exists());
}

#[test]
fn the_search_finds_names_and_lines() {
    let mut desk =
        Desk::new(&[("src/basket.ts", "const total = 1;\nconst Total = 2;\n"), ("src/other.ts", "total();\n")]);
    let find = Query::FindFile { workspace: desk.workspace.clone(), text: "bask".into() };
    let Reply::Files(files) = desk.window.ask(find).unwrap() else { panic!() };
    assert_eq!(files[0].path, "src/basket.ts");
    let grep = Grep {
        repos: vec![desk.repo.clone()],
        pattern: "total".into(),
        regex: false,
        case: true,
        word: true,
        globs: Vec::new(),
        limit: 100,
    };
    let Reply::Places(places) = desk.window.ask(Query::Grep(grep)).unwrap() else { panic!() };
    let mut places: Vec<(&str, u32)> = places.iter().map(|place| (place.path.as_str(), place.line)).collect();
    places.sort();
    assert_eq!(places, [("src/basket.ts", 1), ("src/other.ts", 1)]);
}

#[test]
fn the_names_of_a_file_and_of_a_repository_have_their_line() {
    let store = "export interface Row {}\n\nexport class Store {\n  readRow() {}\n}\n";
    let mut desk = Desk::new(&[("src/store.ts", store), ("src/page.ts", "import { readRow } from './store'\n")]);
    let names = |desk: &mut Desk, query: Query| -> Vec<(String, u32)> {
        let Reply::Symbols(symbols) = desk.window.ask(query).unwrap() else { panic!() };
        symbols.into_iter().map(|symbol| (symbol.name, symbol.line)).collect()
    };
    let repo = desk.repo.clone();
    let find = Query::Names { repo: repo.clone(), text: "row".into(), limit: 10 };
    assert_eq!(names(&mut desk, find), [("Row".into(), 1), ("readRow".into(), 4)]);
    let of = |text: Option<&str>| Query::Symbols {
        repo: repo.clone(),
        path: "src/store.ts".into(),
        text: text.map(String::from),
    };
    assert_eq!(names(&mut desk, of(None)), [("Row".into(), 1), ("Store".into(), 3), ("readRow".into(), 4)]);
    assert_eq!(names(&mut desk, of(Some("\nconst draft = 1\n"))), [("draft".into(), 2)]);
}

#[test]
fn a_repository_shares_the_profiles_of_its_claude_folder() {
    let profile = "---\nname: Migrations\ndescription: Writes a migration\n---\nWrite its way back too.\n";
    let mut desk = Desk::new(&[("a.txt", TEXT), (".claude/agents/migrations.md", profile)]);
    let query = Query::SharedProfiles { workspace: desk.workspace.clone() };
    let Reply::Profiles(found) = desk.window.ask(query).unwrap() else { panic!() };
    let [SharedProfile { repo, profile }] = found.as_slice() else { panic!("{found:?}") };
    assert_eq!((repo, &profile.name[..]), (&desk.repo, "Migrations"));
    assert_eq!(profile.workspace.as_ref(), Some(&desk.workspace), "the other workspaces do not get it");
}

#[test]
fn a_test_says_if_it_passes() {
    let mut desk = Desk::new(&[("tests/test_sum.py", "def test_good():\n    pass\n\n\ndef test_bad():\n    pass\n")]);
    let runner = desk.app.path("bin/pytest");
    fs::write(&runner, "#!/bin/sh\ncase \"$*\" in *test_bad*) echo 'assert 1 == 2'; exit 1;; esac\n").unwrap();
    fs::set_permissions(&runner, fs::Permissions::from_mode(0o755)).unwrap();
    let query = Query::Tests { repo: desk.repo.clone(), path: "tests/test_sum.py".into() };
    let Reply::Tests(tests) = desk.window.ask(query).unwrap() else { panic!() };
    assert_eq!(
        tests.iter().map(|test| (test.name.as_str(), test.line)).collect::<Vec<_>>(),
        [("test_good", 1), ("test_bad", 5)]
    );
    for test in tests {
        let line = test.line;
        // The computer of the test can have its own runner.
        let command = vec![runner.display().to_string(), test.name.clone()];
        desk.window.command(Command::RunTest { repo: desk.repo.clone(), test: TestCase { command, ..test } }).unwrap();
        let state = desk.window.until("the result of the test", |window| {
            window.live.iter().find_map(|live| match live {
                Live::Test { line: l, state, .. } if *l == line && *state != TestState::Running => Some(state.clone()),
                _ => None,
            })
        });
        match state {
            TestState::Passed { .. } => assert_eq!(line, 1),
            TestState::Failed { output, .. } => assert_eq!((line, output.trim()), (5, "assert 1 == 2")),
            TestState::Running => unreachable!("the search skips this state"),
        }
    }
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::GrayImage::new(width, height).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

#[test]
fn an_image_opens_with_its_kind_and_its_size() {
    let drawing = "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n";
    let mut desk = Desk::new(&[("logo.svg", drawing), ("notes.md", "BM is short for bitmap\n")]);
    let place = desk.folder.join("shot.png");
    fs::write(&place, png(30, 20)).unwrap();
    let file = desk.file("shot.png", None).unwrap();
    let image = file.image.unwrap();
    assert_eq!((image.kind, image.size, image.shown.as_path()), (ImageKind::Png, Some((30, 20)), place.as_path()));
    assert_eq!(image.bytes, fs::metadata(&place).unwrap().len());
    assert!(file.binary && file.text.is_empty());

    fs::write(&place, png(40, 10)).unwrap();
    let again = desk.file("shot.png", None).unwrap();
    assert_ne!(again.hash, file.hash, "the window sees that the bytes changed");
    assert_eq!(again.image.unwrap().size, Some((40, 10)));
    fs::write(&place, &png(40, 10)[..12]).unwrap();
    assert_eq!(desk.file("shot.png", None).unwrap().image.unwrap().size, None, "a broken image has no size");

    let file = desk.file("logo.svg", None).unwrap();
    assert_eq!((file.text.as_str(), file.binary, file.image.unwrap().kind), (drawing, false, ImageKind::Svg));
    assert_eq!(desk.file("logo.svg", Some("HEAD")).unwrap().image, None, "an old version is not on the disk");
    assert_eq!(desk.file("notes.md", None).unwrap().image, None);
}

#[test]
fn a_window_gets_a_smaller_copy_of_a_large_image() {
    let mut desk = Desk::new(&[("a.txt", TEXT)]);
    fs::write(desk.folder.join("wide.png"), png(9000, 30)).unwrap();
    let file = desk.file("wide.png", None).unwrap();
    let image = file.image.unwrap();
    assert_eq!(image.size, Some((9000, 30)));
    assert!(image.shown.ends_with(format!("previews/{}.png", file.hash)), "{:?}", image.shown);
    assert_eq!(image::image_dimensions(&image.shown).unwrap(), (8192, 27));
    fs::File::create(desk.folder.join("huge.png")).unwrap().set_len(200 << 20).unwrap();
    assert_eq!(desk.file("huge.png", None).unwrap_err().code, RefusalCode::TooLarge);
}
