//! The manager of the servers against a false server: a real process with a behavior that the test chooses.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod support;

use editor::{
    Language,
    lsp::{Error, Event, Kind, Servers, State, Timing},
};
use protocol::{Place as At, Problem, TextEdit};
use std::time::Duration;
use support::{LONG, Place, event, problems, runs, until};
use tokio::sync::mpsc::UnboundedReceiver;

const VTSLS: &str = "app/node_modules/.bin/vtsls";
const TEXT: &str = "const é🦀 = name; // BAD name\nlet other = name;\n";

fn timing() -> Timing {
    Timing { restart: Duration::from_millis(20), ..Timing::default() }
}

fn typescript(config: &str, timing: Timing) -> (Place, Servers, UnboundedReceiver<Event>) {
    let place = Place::new(&[("a.ts", TEXT), ("fake.json", config)]);
    place.link(VTSLS);
    let (servers, events) = Servers::with_timing(place.tools(), timing);
    (place, servers, events)
}

fn state(wanted: Kind) -> impl FnMut(Event) -> Option<State> {
    move |event| match event {
        Event::State { server, state, .. } if server == wanted => Some(state),
        _ => None,
    }
}

fn positions(places: &[At]) -> Vec<(&str, u32, u32)> {
    places.iter().map(|place| (place.path.as_str(), place.line, place.column)).collect()
}

async fn first_problem(events: &mut UnboundedReceiver<Event>) -> Problem {
    event(events, |event| match event {
        Event::Problems { mut problems, .. } if !problems.is_empty() => Some(problems.remove(0)),
        _ => None,
    })
    .await
}

#[tokio::test]
async fn each_encoding_gives_the_same_answers() {
    for config in ["{}", r#"{"encoding": "utf-8"}"#, r#"{"encoding": "utf-32"}"#] {
        let (place, servers, mut events) = typescript(config, timing());
        place.write("other.ts", "é name\n");
        let at = place.at("a.ts", 1, 13);
        servers.open(&place.root, "a.ts", TEXT).unwrap();
        let problem = first_problem(&mut events).await;
        assert_eq!((problem.place.line, problem.place.column, problem.end_column), (1, 22, 25), "{config}");
        assert_eq!((problem.source.as_str(), problem.place.text.as_str()), ("vtsls(E1)", TEXT.lines().next().unwrap()));

        let card = servers.hover(&place.root, &at, None).await.unwrap().unwrap();
        assert_eq!((card.signature.as_str(), card.text.as_str()), ("let name", "About name."));
        let definition = servers.definition(&place.root, &at, None).await.unwrap();
        assert_eq!(positions(&definition), [("a.ts", 1, 13)]);
        let references = servers.references(&place.root, &at, None).await.unwrap();
        assert_eq!(positions(&references), [("a.ts", 1, 13), ("a.ts", 1, 26), ("a.ts", 2, 13), ("other.ts", 1, 3)]);
        assert_eq!(references[3].text, "é name");
        let edits = servers.rename(&place.root, &at, "nom", None).await.unwrap();
        let renamed = editor::edits::apply(TEXT, &edits).unwrap();
        assert_eq!(renamed, TEXT.replace("name", "nom"));
        servers.stop_all().await;
    }
}

#[tokio::test]
async fn problems_follow_the_text_of_the_window() {
    let (place, servers, mut events) = typescript("{}", timing());
    servers.open(&place.root, "a.ts", "BAD\nBAD").unwrap();
    assert_eq!(problems(&mut events, "a.ts").await, ["BAD word", "BAD word"]);
    servers.change(&place.root, "a.ts", "good").unwrap();
    assert!(problems(&mut events, "a.ts").await.is_empty());
    servers.change(&place.root, "a.ts", "one BAD").unwrap();
    assert_eq!(problems(&mut events, "a.ts").await.len(), 1);
    servers.save(&place.root, "a.ts");
    until("the save", || !place.received("textDocument/didSave").is_empty()).await;
    assert_eq!(place.received("textDocument/didSave")[0]["text"], "one BAD");
    let versions: Vec<_> = place
        .received("textDocument/didChange")
        .iter()
        .map(|change| change["textDocument"]["version"].clone())
        .collect();
    assert_eq!(versions, [2, 3]);
}

#[tokio::test]
async fn a_server_starts_once_and_tells_its_states() {
    let (place, servers, mut events) = typescript("{}", timing());
    let at = place.at("a.ts", 1, 13);
    let many = (
        servers.hover(&place.root, &at, None),
        servers.definition(&place.root, &at, None),
        servers.references(&place.root, &at, None),
    );
    let (hover, definition, references) = tokio::join!(many.0, many.1, many.2);
    assert!(hover.unwrap().is_some() && !definition.unwrap().is_empty() && !references.unwrap().is_empty());
    assert_eq!((place.starts().len(), place.received("textDocument/didOpen").len()), (1, 1));
    assert_eq!(event(&mut events, state(Kind::TypeScript)).await, State::Starting);
    assert_eq!(event(&mut events, state(Kind::TypeScript)).await, State::Ready { warning: None });
    let title = event(&mut events, |event| match event {
        Event::Progress { title, done: true, .. } => Some(title),
        _ => None,
    });
    assert_eq!(title.await, "Reading");
    servers.stop_all().await;
    assert_eq!(event(&mut events, state(Kind::TypeScript)).await, State::Stopped);
    until("the end of the process", || !runs(place.starts()[0])).await;
}

#[tokio::test]
async fn a_crash_starts_the_server_again_with_the_last_text() {
    let (place, servers, mut events) = typescript(r#"{"crash_on": ["textDocument/hover"]}"#, timing());
    servers.open(&place.root, "a.ts", "BAD").unwrap();
    assert_eq!(problems(&mut events, "a.ts").await.len(), 1);
    servers.change(&place.root, "a.ts", "BAD BAD").unwrap();
    assert_eq!(problems(&mut events, "a.ts").await.len(), 2);
    let error = servers.hover(&place.root, &place.at("a.ts", 1, 1), None).await.unwrap_err();
    assert!(matches!(error, Error::Down { server: Kind::TypeScript, .. }), "{error}");
    let mut after = Vec::new();
    let reason = event(&mut events, |event| match event {
        Event::Problems { problems, .. } => {
            after.push(problems.len());
            None
        }
        Event::State { state: State::Crashed { reason, restarts: true }, .. } => Some(reason),
        _ => None,
    })
    .await;
    assert!(reason.contains("the fake server fell"), "{reason}");
    assert_eq!(after, [0]);
    assert_eq!(problems(&mut events, "a.ts").await.len(), 2);
    assert_eq!(place.starts().len(), 2);
}

#[tokio::test]
async fn a_server_that_always_crashes_stays_down_until_a_restart() {
    let (place, servers, mut events) = typescript(r#"{"crash_on": ["textDocument/didOpen"]}"#, timing());
    servers.open(&place.root, "a.ts", "x").unwrap();
    event(&mut events, |event| {
        matches!(event, Event::State { state: State::Crashed { restarts: false, .. }, .. }).then_some(())
    })
    .await;
    assert_eq!(place.starts().len(), 3);
    let error = servers.open(&place.root, "a.ts", "y").unwrap_err().to_string();
    assert!(error.contains("crashed 3 times") && error.contains("the fake server fell"), "{error}");
    place.write("fake.json", "{}");
    servers.restart(&place.root, Language::TypeScript).await;
    let card = servers.hover(&place.root, &place.at("a.ts", 1, 1), None).await.unwrap().unwrap();
    assert_eq!((card.signature.as_str(), place.starts().len()), ("let y", 4));
}

#[tokio::test]
async fn a_use_during_a_restart_leaves_one_server() {
    let (place, servers, _events) = typescript("{}", timing());
    let at = place.at("a.ts", 1, 13);
    servers.open(&place.root, "a.ts", TEXT).unwrap();
    servers.hover(&place.root, &at, None).await.unwrap();
    let uses = async {
        servers.open(&place.root, "a.ts", TEXT).unwrap();
        servers.hover(&place.root, &at, None).await.unwrap();
    };
    tokio::join!(servers.restart(&place.root, Language::TypeScript), uses);
    servers.hover(&place.root, &at, None).await.unwrap();
    servers.stop_all().await;
    let starts = place.starts();
    assert!(starts.iter().all(|pid| !runs(*pid)), "a server still runs after the stop of all");
    assert_eq!(starts.len(), 2);
}

#[tokio::test]
async fn a_server_that_refuses_to_start_gives_the_reason() {
    let quick = Timing { start: Duration::from_millis(300), ..timing() };
    let (place, servers, _events) = typescript(r#"{"hang_on": ["initialize"]}"#, quick);
    let error = servers.hover(&place.root, &place.at("a.ts", 1, 1), None).await.unwrap_err().to_string();
    assert!(error.contains("did not start"), "{error}");
}

#[tokio::test]
async fn a_slow_answer_and_a_dropped_question_are_cancelled() {
    let quick = Timing { quick: Duration::from_secs(2), ..timing() };
    let (place, servers, _events) = typescript(r#"{"hang_on": ["textDocument/hover"]}"#, quick);
    let at = place.at("a.ts", 1, 13);
    servers.definition(&place.root, &at, None).await.unwrap();
    let error = servers.hover(&place.root, &at, None).await.unwrap_err();
    assert!(matches!(error, Error::TimedOut { .. }), "{error}");
    until("the cancel of the slow question", || place.received("$/cancelRequest").len() == 1).await;

    let mut question = Box::pin(servers.hover(&place.root, &at, None));
    let asked = || place.received("textDocument/hover").len() == 2;
    tokio::select! {
        _ = &mut question => panic!("the server answered"),
        () = until("the second question", asked) => {}
    }
    drop(question);
    until("the cancel of the dropped question", || place.received("$/cancelRequest").len() == 2).await;
    assert!(servers.definition(&place.root, &at, None).await.is_ok());
}

#[tokio::test]
async fn a_dropped_question_does_not_stop_the_start() {
    let (place, servers, _events) = typescript("{}", timing());
    let at = place.at("a.ts", 1, 13);
    let none = tokio::time::timeout(Duration::from_millis(1), servers.hover(&place.root, &at, None)).await;
    assert!(none.is_err() || none.unwrap().is_ok());
    assert!(servers.hover(&place.root, &at, None).await.unwrap().is_some());
    assert_eq!(place.starts().len(), 1);
}

#[tokio::test]
async fn a_question_that_meets_a_change_is_asked_again() {
    let (place, servers, _events) = typescript(r#"{"busy": 2}"#, timing());
    assert!(servers.hover(&place.root, &place.at("a.ts", 1, 13), None).await.unwrap().is_some());
    assert_eq!(place.received("textDocument/hover").len(), 3);
}

#[tokio::test]
async fn an_idle_server_stops_unless_the_window_needs_it() {
    let short = Timing { idle: Duration::from_millis(250), ..timing() };
    let (place, servers, mut events) = typescript("{}", short);
    servers.open(&place.root, "a.ts", TEXT).unwrap();
    servers.hover(&place.root, &place.at("a.ts", 1, 13), None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(runs(place.starts()[0]));
    servers.close(&place.root, "a.ts");
    event(&mut events, |event| matches!(event, Event::State { state: State::Stopped, .. }).then_some(())).await;
    assert!(servers.hover(&place.root, &place.at("a.ts", 1, 13), None).await.unwrap().is_some());
    assert_eq!(place.starts().len(), 2);
}

#[tokio::test]
async fn a_document_that_nobody_opened_comes_from_the_disk() {
    let (place, servers, _events) = typescript("{}", timing());
    let hover =
        async |line| servers.hover(&place.root, &place.at("a.ts", line, 5), None).await.unwrap().unwrap().signature;
    assert_eq!(hover(2).await, "let other");
    place.write("a.ts", "new\nlet changed = 1;");
    place.write("deep/new.ts", "");
    let files = ["a.ts", "deep/new.ts", "gone.ts", "image.png"].map(|name| place.root.path().join(name));
    servers.files_changed(&place.root, files.to_vec()).await;
    assert_eq!(hover(2).await, "let changed");
    assert_eq!((place.received("textDocument/didClose").len(), place.received("textDocument/didOpen").len()), (1, 2));
    let changes = &place.received("workspace/didChangeWatchedFiles")[0]["changes"];
    let kinds: Vec<_> = changes.as_array().unwrap().iter().map(|change| change["type"].as_u64().unwrap()).collect();
    assert_eq!((kinds.len(), kinds[1], kinds[2]), (3, 1, 3));
    let error = servers.hover(&place.root, &place.at("gone.ts", 1, 1), None).await.unwrap_err().to_string();
    assert!(error.contains("not on the disk"), "{error}");
}

#[tokio::test]
async fn the_text_of_a_question_wins_over_the_disk_and_the_window() {
    let (place, servers, _events) = typescript("{}", timing());
    let at = place.at("a.ts", 1, 1);
    let ask = async |text| servers.hover(&place.root, &at, text).await.unwrap().unwrap().signature;
    assert_eq!(ask(Some("draft")).await, "let draft");
    assert_eq!(ask(None).await, "let const");
    servers.open(&place.root, "a.ts", "window").unwrap();
    assert_eq!(ask(None).await, "let window");
    assert_eq!(ask(Some("typed")).await, "let typed");
    assert_eq!(ask(None).await, "let typed");
}

#[tokio::test]
async fn a_definition_can_be_outside_the_repository() {
    let (place, servers, _events) = typescript("{}", timing());
    let file = place.base().join("lib/outside.ts");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "\nexport const outside = 1;\n").unwrap();
    let found = servers.definition(&place.root, &place.at("a.ts", 1, 1), Some("outside")).await.unwrap();
    assert_eq!(positions(&found), [(&*file.to_string_lossy(), 2, 14)]);
    assert_eq!(found[0].text, "export const outside = 1;");
    let card = servers.hover(&place.root, &found[0], None).await.unwrap().unwrap();
    assert_eq!(card.signature, "let outside");
}

#[tokio::test]
async fn a_rename_starts_where_the_name_is_declared() {
    let (place, servers, _events) = typescript(r#"{"defines": "other.ts"}"#, timing());
    for (text, renamed) in [("export name = 1;", "other.ts"), ("export default 1;", "a.ts")] {
        place.write("other.ts", text);
        servers.files_changed(&place.root, vec![place.root.path().join("other.ts")]).await;
        let edits = servers.rename(&place.root, &place.at("a.ts", 1, 15), "nom", Some(TEXT)).await.unwrap();
        assert!(!edits.is_empty() && edits.iter().all(|edit| edit.path == renamed), "{text}: {edits:?}");
    }
}

#[tokio::test]
async fn a_completion_brings_its_other_edits_on_demand() {
    let (place, servers, _events) = typescript("{}", timing());
    let found = servers.complete(&place.root, &place.at("a.ts", 1, 6), "x.alp").await.unwrap();
    let labels: Vec<_> = found.iter().map(|item| (item.label.as_str(), item.kind.as_str())).collect();
    assert_eq!(labels, [("alpha", "function"), ("alphabet", "variable")]);
    let edits = servers.completion_edits(&place.root, "a.ts", &found[0]).await.unwrap();
    assert_eq!(edits, [TextEdit { path: "a.ts".into(), from: (1, 1), to: (1, 1), text: "import\n".into() }]);
    servers.complete(&place.root, &place.at("a.ts", 1, 3), "x.").await.unwrap();
    let contexts: Vec<_> =
        place.received("textDocument/completion").iter().map(|ask| ask["context"]["triggerKind"].clone()).collect();
    assert_eq!(contexts, [1, 2]);
}

#[tokio::test]
async fn fixes_have_edits_and_the_preferred_one_is_first() {
    let (place, servers, mut events) = typescript(r#"{"encoding": "utf-8"}"#, timing());
    servers.open(&place.root, "a.ts", "é BAD").unwrap();
    let problem = first_problem(&mut events).await;
    let fixes = servers.fixes(&place.root, &problem, None).await.unwrap();
    let titles: Vec<_> = fixes.iter().map(|fix| fix.title.as_str()).collect();
    assert_eq!(titles, ["Erase", "Say GOOD"]);
    assert_eq!(editor::edits::apply("é BAD", &fixes[1].edits).unwrap(), "é GOOD");
}

#[tokio::test]
async fn python_has_the_problems_and_the_fixes_of_two_servers() {
    let place = Place::new(&[("ruff.toml", ""), ("a.py", "")]);
    place.link("bin/basedpyright-langserver");
    place.link("bin/ruff");
    let (servers, mut events) = Servers::with_timing(place.tools(), timing());
    servers.open(&place.root, "a.py", "BAD\nLINT").unwrap();
    let mut all = Vec::new();
    while all.len() < 2 {
        all = problems(&mut events, "a.py").await;
    }
    assert_eq!(all, ["BAD word", "LINT word"]);
    servers.change(&place.root, "a.py", "\nLINT").unwrap();
    while all.len() > 1 {
        all = problems(&mut events, "a.py").await;
    }
    assert_eq!(all, ["LINT word"]);
    let answered = place.log().into_iter().find(|message| message["id"] == "c1" && !message["result"][0].is_null());
    assert_eq!(answered.unwrap()["result"][0]["diagnosticMode"], "openFilesOnly");
}

#[tokio::test]
async fn the_native_typescript_server_is_asked_for_its_problems() {
    let version = r#"{"version": "7.0.2"}"#;
    let place = Place::new(&[("node_modules/typescript/package.json", version)]);
    place.link("app/node_modules/.bin/tsc");
    let (servers, mut events) = Servers::with_timing(place.tools(), timing());
    servers.open(&place.root, "a.ts", "BAD").unwrap();
    assert_eq!(problems(&mut events, "a.ts").await.len(), 1);
    servers.change(&place.root, "a.ts", "fine").unwrap();
    assert!(problems(&mut events, "a.ts").await.is_empty());
    servers.change(&place.root, "a.ts", "BAD").unwrap();
    assert_eq!(problems(&mut events, "a.ts").await.len(), 1);
    servers.close(&place.root, "a.ts");
    assert!(problems(&mut events, "a.ts").await.is_empty());
}

#[tokio::test]
async fn rust_waits_for_the_end_of_the_first_read() {
    let quick = Timing { quick: Duration::from_secs(2), ..timing() };
    let place = Place::new(&[("a.rs", "fn a() {}"), ("fake.json", r#"{"loading": true}"#)]);
    place.link("bin/rust-analyzer");
    let (servers, mut events) = Servers::with_timing(place.tools(), quick);
    let error = servers.hover(&place.root, &place.at("a.rs", 1, 4), None).await.unwrap_err();
    assert!(matches!(error, Error::NotReady(Kind::Rust)), "{error}");
    place.write("fake.json", "{}");
    servers.restart(&place.root, Language::Rust).await;
    // The short limit is for the first read. On a busy machine, the next server can take longer to answer.
    let mut hover = servers.hover(&place.root, &place.at("a.rs", 1, 4), None).await;
    for _ in 0..20 {
        if !matches!(hover, Err(Error::TimedOut { .. } | Error::NotReady(_))) {
            break;
        }
        hover = servers.hover(&place.root, &place.at("a.rs", 1, 4), None).await;
    }
    assert!(hover.unwrap().is_some());
    let warning = event(&mut events, |event| match event {
        Event::State { state: State::Ready { warning }, .. } => Some(warning),
        _ => None,
    });
    assert_eq!(warning.await.as_deref(), Some("no manifest"));
}

#[tokio::test]
async fn a_missing_server_can_come_later() {
    let place = Place::new(&[("a.ts", TEXT)]);
    let (servers, mut events) = Servers::with_timing(place.tools(), timing());
    let error = servers.open(&place.root, "a.ts", "BAD").unwrap_err();
    assert!(matches!(&error, Error::Missing(install) if install.tool == "vtsls" && install.private), "{error}");
    assert!(servers.missing(&place.root, Language::TypeScript).is_some());
    assert!(matches!(servers.open(&place.root, "a.md", "").unwrap_err(), Error::NoLanguage(_)));
    place.link("private/node_modules/.bin/vtsls");
    assert!(servers.missing(&place.root, Language::TypeScript).is_none());
    servers.restart(&place.root, Language::TypeScript).await;
    assert_eq!(problems(&mut events, "a.ts").await, ["BAD word"]);
}

#[tokio::test]
async fn the_format_of_the_server_is_the_last_choice() {
    let (place, servers, _events) = typescript("{}", timing());
    let options = editor::format::Options::default();
    let format = async || editor::format::format(&servers, &place.root, "a.ts", "a  \nb\n", &options).await.unwrap();
    let result = format().await.unwrap();
    assert_eq!((result.text.as_str(), result.tool, result.edits.len()), ("a\nb\n", "the language server", 1));
    place.write("no-format", "");
    servers.restart(&place.root, Language::TypeScript).await;
    assert_eq!(format().await, None);
}

#[tokio::test]
async fn symbols_stay_inside_the_repository() {
    let (place, servers, _events) = typescript("{}", timing());
    place.write("other.ts", "let cart = 1;\n");
    let found = servers.symbols(&place.root, Language::TypeScript, "cart").await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].name.as_str(), found[0].container.as_str()), ("cart", "shop"));
    assert_eq!(
        (positions(&[found[0].place.clone()]), found[0].place.text.as_str()),
        (vec![("other.ts", 1, 5)], "let cart = 1;")
    );
}

#[tokio::test]
async fn the_servers_of_one_root_stop_alone() {
    let (place, servers, _events) = typescript("{}", timing());
    let (second, _, _) = typescript("{}", timing());
    for place in [&place, &second] {
        servers.hover(&place.root, &place.at("a.ts", 1, 13), None).await.unwrap();
    }
    tokio::time::timeout(LONG, servers.stop(&place.root)).await.unwrap();
    assert!(!runs(place.starts()[0]) && runs(second.starts()[0]));
    assert_eq!(place.log().last().unwrap()["method"], "exit");
    tokio::time::timeout(LONG, servers.stop_all()).await.unwrap();
    assert!(!runs(second.starts()[0]));
}

#[tokio::test]
async fn a_server_is_dead_when_its_stop_returns() {
    let (_place, servers, _events) = typescript("{}", timing());
    for _ in 0..15 {
        let (place, _, _) = typescript("{}", timing());
        servers.hover(&place.root, &place.at("a.ts", 1, 13), None).await.unwrap();
        servers.stop(&place.root).await;
        assert!(!runs(place.starts()[0]));
    }
}

#[tokio::test]
async fn a_refusal_of_the_server_is_an_error_with_its_text() {
    let (place, servers, _events) = typescript("{}", timing());
    let error = servers.rename(&place.root, &place.at("a.ts", 1, 13), "", None).await.unwrap_err();
    assert!(matches!(&error, Error::Refused { reason, .. } if reason == "the name is empty"), "{error}");
}
