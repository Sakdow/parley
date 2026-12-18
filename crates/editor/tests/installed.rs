//! What the crate installs, from the network. Run it by hand:
//! `cargo test -p editor --test installed -- --ignored --test-threads=1`

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod support;

use editor::{
    Language,
    debug::{self, Debugger, Target},
    format::{self, Options},
    lsp::{Event, Servers},
    tests::{discover, run},
};
use protocol::{DebugState, Level, TestState};
use std::{collections::BTreeMap, path::Path, process::Command};
use support::{LONG, Place, event, real_tools};
use tokio::sync::mpsc::UnboundedReceiver;

/// Installs packages in the repository of the test, as its user would.
fn npm(place: &Place, packages: &[&str]) {
    let caches = Path::new(env!("CARGO_TARGET_TMPDIR")).join("caches");
    let mut command = Command::new("npm");
    command.args(["install", "--no-audit", "--no-fund", "--ignore-scripts"]).args(packages);
    command.env("npm_config_cache", caches.join("npm")).env("npm_config_userconfig", caches.join("npmrc"));
    let status = command.current_dir(place.root.path()).status().unwrap();
    assert!(status.success());
}

fn tools(place: &Place) -> editor::Toolbox {
    real_tools(&place.base().join("private"))
}

async fn first_error(events: &mut UnboundedReceiver<Event>, wanted: &str) -> (u32, String) {
    event(events, |event| match event {
        Event::Problems { path, problems, .. } if path == wanted => {
            let error = problems.iter().find(|problem| problem.level == Level::Error);
            error.map(|problem| (problem.place.line, problem.source.clone()))
        }
        _ => None,
    })
    .await
}

const TYPESCRIPT: &[(&str, &str)] = &[
    ("tsconfig.json", r#"{"compilerOptions": {"strict": true, "module": "nodenext"}, "include": ["src"]}"#),
    ("package.json", r#"{"name": "demo", "type": "module"}"#),
    (
        "src/cart.ts",
        "/** Adds the prices. */\nexport function total(prices: number[]): number {\n  return prices.length;\n}\n",
    ),
    (
        "src/main.ts",
        "import { total } from './cart.js';\n\nconst emoji = '🦀'; export const sum = total([1]);\nconst wrong: string = 1;\nexport const tools = { total };\n",
    ),
];

async fn typescript_works(place: &Place, servers: &Servers, events: &mut UnboundedReceiver<Event>) {
    let root = &place.root;
    servers.open(root, "src/main.ts", &place.read("src/main.ts")).unwrap();
    let error = first_error(events, "src/main.ts").await;
    assert_eq!(error.0, 4, "{error:?}");
    let mut call = place.find("src/main.ts", "total([1])");
    call.column += 1;
    let card = servers.hover(root, &call, None).await.unwrap().unwrap();
    assert!(card.signature.contains("total(prices: number[]): number"), "{card:?}");
    assert!(card.text.contains("Adds the prices."), "{card:?}");
    let definition = servers.definition(root, &call, None).await.unwrap();
    assert!(definition.iter().any(|place| (place.path.as_str(), place.line) == ("src/cart.ts", 2)), "{definition:?}");
    let references = servers.references(root, &call, None).await.unwrap();
    assert_eq!(references.len(), 4, "{references:?}");
    let edits = servers.rename(root, &call, "sumUp", None).await.unwrap();
    let files: Vec<_> = edits.iter().map(|edit| (edit.path.as_str(), edit.text.as_str())).collect();
    assert_eq!(
        files,
        [("src/cart.ts", "sumUp"), ("src/main.ts", "sumUp"), ("src/main.ts", "sumUp"), ("src/main.ts", "total: sumUp")],
        "{edits:?}"
    );
    let mine: Vec<_> = edits.into_iter().filter(|edit| edit.path == "src/main.ts").collect();
    assert!(
        editor::edits::apply(&place.read("src/main.ts"), &mine)
            .unwrap()
            .contains("'🦀'; export const sum = sumUp([1])")
    );

    let draft = "export const a = 1;\ntota\n";
    place.write("src/new.ts", draft);
    servers.files_changed(root, vec![root.path().join("src/new.ts")]).await;
    let found = servers.complete(root, &place.at("src/new.ts", 2, 5), draft).await.unwrap();
    let item = found.iter().find(|item| item.label == "total").unwrap_or_else(|| panic!("{found:?}"));
    let import = servers.completion_edits(root, "src/new.ts", item).await.unwrap();
    assert!(import.iter().any(|edit| edit.text.contains("./cart")), "{import:?}");
}

#[tokio::test]
#[ignore = "downloads from npm"]
async fn vtsls_reads_typescript_and_vue() {
    let place = Place::new(TYPESCRIPT);
    let (servers, mut events) = Servers::new(tools(&place));
    if servers.missing(&place.root, Language::TypeScript).is_none() {
        println!("a server is already in PATH, the test uses the private one only if there is no other");
    }
    servers.install(Language::TypeScript).await.unwrap();
    assert!(servers.missing(&place.root, Language::TypeScript).is_none());
    typescript_works(&place, &servers, &mut events).await;
    servers.stop_all().await;

    place.write("package.json", r#"{"type": "module", "dependencies": {"vue": "3"}}"#);
    npm(&place, &[]);
    let component = "<script setup lang=\"ts\">\nimport { total } from './cart.js'\nconst count: string = total([1])\n</script>\n<template><p>{{ count }}</p></template>\n";
    place.write("src/App.vue", component);
    servers.open(&place.root, "src/App.vue", component).unwrap();
    assert_eq!(first_error(&mut events, "src/App.vue").await.0, 3);
    let card = servers.hover(&place.root, &place.find("src/App.vue", "total([1])"), None).await.unwrap().unwrap();
    assert!(card.signature.contains("total"), "{card:?}");
    servers.stop_all().await;
}

#[tokio::test]
#[ignore = "downloads from npm"]
async fn typescript_7_answers_with_its_own_server() {
    let place = Place::new(TYPESCRIPT);
    npm(&place, &["typescript@7"]);
    let (servers, mut events) = Servers::new(tools(&place));
    typescript_works(&place, &servers, &mut events).await;
    servers.stop_all().await;
}

#[tokio::test]
#[ignore = "downloads from npm"]
async fn basedpyright_reads_python() {
    let place = Place::new(&[
        ("shop/__init__.py", ""),
        (
            "shop/cart.py",
            "def total(prices: list[int]) -> int:\n    \"\"\"Adds the prices.\"\"\"\n    return sum(prices)\n",
        ),
    ]);
    let text = "from shop.cart import total\n\nname: str = total([1])\n";
    place.write("main.py", text);
    let (servers, mut events) = Servers::new(tools(&place));
    servers.install(Language::Python).await.unwrap();
    servers.open(&place.root, "main.py", text).unwrap();
    assert_eq!(first_error(&mut events, "main.py").await.0, 3);
    let call = place.find("main.py", "total([1])");
    let card = servers.hover(&place.root, &call, None).await.unwrap().unwrap();
    assert!(card.signature.contains("def total(prices: list[int]) -> int") && card.text.contains("Adds"), "{card:?}");
    assert_eq!(servers.definition(&place.root, &call, None).await.unwrap()[0].path, "shop/cart.py");
    servers.stop_all().await;
}

const JAVASCRIPT_TEST: &str = "describe('shop (1)', () => {\n  it('is good', () => {});\n  it('is bad', () => { throw new Error('boom') });\n  it.each([1, 2])('adds %i', () => {});\n});\ntest('good', () => {});\n";

#[tokio::test]
#[ignore = "downloads from npm"]
async fn vitest_and_jest_run_one_test_at_a_time() {
    let vitest = "import { describe, it, test } from 'vitest';";
    for (runner, head) in [("vitest@5", vitest), ("vitest@3", vitest), ("jest", "")] {
        let place = Place::new(&[("package.json", "{}"), ("src/cart.test.js", &format!("{head}\n{JAVASCRIPT_TEST}"))]);
        npm(&place, &["--save-dev", runner]);
        let text = place.read("src/cart.test.js");
        let cases = discover(&place.root, "src/cart.test.js", &text);
        assert_eq!(cases.len(), 5);
        for case in cases {
            let mut running = run(&tools(&place), &"r".into(), &case, LONG);
            running.next().await;
            let state = running.next().await.unwrap();
            let fails = case.name.ends_with("bad") || case.name == "shop (1)";
            match &state {
                TestState::Failed { output, .. } => {
                    assert!(fails && output.contains("boom"), "{}\n{output}", case.name)
                }
                state => assert!(!fails, "{runner}: {}\n{state:?}", case.name),
            }
        }
        let mut gone = discover(&place.root, "src/cart.test.js", &text).remove(4);
        *gone.command.last_mut().unwrap() = "^gone$".into();
        let mut running = run(&tools(&place), &"r".into(), &gone, LONG);
        running.next().await;
        let Some(TestState::Failed { output, .. }) = running.next().await else {
            panic!("{runner} passed without a test")
        };
        assert!(output.contains("No test ran") || output.contains("No test"), "{output}");
    }
}

#[tokio::test]
#[ignore = "downloads from npm"]
async fn the_web_tools_of_the_repository_format() {
    let place = Place::new(&[("package.json", "{}"), (".prettierrc", r#"{"singleQuote": true}"#)]);
    place.write("eslint.config.mjs", "export default [{ rules: { 'prefer-const': 'error' } }];\n");
    npm(&place, &["--save-dev", "prettier", "eslint", "@biomejs/biome"]);
    let servers = Servers::new(tools(&place)).0;
    let format = async |path: &str, text: &str, eslint| {
        format::format(&servers, &place.root, path, text, &Options { eslint, ..Options::default() }).await
    };
    let text = "let a = \"x\";\nconsole.log( a )\n";
    let result = format("a.js", text, true).await.unwrap().unwrap();
    assert_eq!((result.text.as_str(), result.tool), ("const a = 'x';\nconsole.log(a);\n", "Prettier"));
    assert_eq!(format("a.js", text, false).await.unwrap().unwrap().text, "let a = 'x';\nconsole.log(a);\n");
    assert!(format("a.js", "let = ;", false).await.unwrap_err().to_string().contains("Prettier"));
    place.write("biome.json", "{}");
    let result = format("a.js", text, false).await.unwrap().unwrap();
    assert_eq!((result.text.as_str(), result.tool), ("let a = \"x\";\nconsole.log(a);\n", "Biome"));
}

#[tokio::test]
#[ignore = "downloads from PyPI"]
async fn the_python_tools_of_the_environment_work() {
    let text = "import pytest\n\n\ndef test_good():\n    prices = [1, 2]\n    total = sum(prices)\n    assert total == 3\n    assert prices\n\n\nclass TestCart:\n    def test_bad(self):\n        raise ValueError(\"boom\")\n\n    @pytest.mark.skip\n    def test_later(self):\n        pass\n\n    @pytest.mark.parametrize(\"n\", [1, 2])\n    def test_many(self, n):\n        assert n\n";
    let place = Place::new(&[("pyproject.toml", "[tool.ruff]\n"), ("tests/test_cart.py", text)]);
    let caches = Path::new(env!("CARGO_TARGET_TMPDIR")).join("caches/pip");
    for arguments in [
        &["python3", "-m", "venv", ".venv"][..],
        &[".venv/bin/python", "-m", "pip", "install", "--quiet", "pytest", "ruff", "black"],
    ] {
        let mut command = Command::new(arguments[0]);
        command.args(&arguments[1..]).env("PIP_CACHE_DIR", &caches).env("PIP_CONFIG_FILE", "/dev/null");
        assert!(command.current_dir(place.root.path()).status().unwrap().success());
    }

    let cases = discover(&place.root, "tests/test_cart.py", text);
    let names: Vec<_> = cases.iter().map(|case| case.name.as_str()).collect();
    assert_eq!(names, ["test_good", "TestCart", "TestCart::test_bad", "TestCart::test_later", "TestCart::test_many"]);
    for (case, failure) in cases.iter().zip([None, Some("boom"), Some("boom"), Some("No test ran"), None]) {
        let mut running = run(&tools(&place), &"r".into(), case, LONG);
        running.next().await;
        match (running.next().await.unwrap(), failure) {
            (TestState::Passed { .. }, None) => {}
            (TestState::Failed { output, .. }, Some(text)) => assert!(output.contains(text), "{output}"),
            (state, _) => panic!("{}: {state:?}", case.name),
        }
    }

    let (servers, mut events) = Servers::new(tools(&place));
    servers.install(Language::Python).await.unwrap();
    let unused = "import os\n\nx   = 1\n";
    place.write("main.py", unused);
    let format = async |tool: &str| {
        let result =
            format::format(&servers, &place.root, "main.py", unused, &Options::default()).await.unwrap().unwrap();
        assert_eq!((result.text.as_str(), result.tool), ("import os\n\nx = 1\n", tool));
    };
    format("ruff").await;
    place.write("pyproject.toml", "[tool.ruff]\n[tool.black]\n");
    format("black").await;
    servers.open(&place.root, "main.py", unused).unwrap();
    let lint = event(&mut events, |event| match event {
        Event::Problems { problems, .. } => problems.into_iter().find(|problem| problem.source.contains("F401")),
        _ => None,
    })
    .await;
    let fixes = servers.fixes(&place.root, &lint, None).await.unwrap();
    let removal =
        fixes.iter().find(|fix| fix.title.contains("Remove unused import")).unwrap_or_else(|| panic!("{fixes:?}"));
    assert_eq!(editor::edits::apply(unused, &removal.edits).unwrap().trim_start(), "x   = 1\n");
    servers.stop_all().await;

    debugs(&place, test_case(&place, "tests/test_cart.py"), 7, "1 passed").await;
}

async fn stopped(states: &mut UnboundedReceiver<DebugState>, line: u32) -> DebugState {
    let mut last = DebugState::default();
    let search = async {
        while let Some(state) = states.recv().await {
            if state.frames.first().is_some_and(|frame| frame.line == line) && !state.variables.is_empty() {
                return state;
            }
            last = state;
        }
        panic!("the session ended: {}", last.output)
    };
    tokio::time::timeout(LONG * 3, search).await.expect("the program never stopped there")
}

async fn output(states: &mut UnboundedReceiver<DebugState>) -> String {
    let mut output = String::new();
    while let Ok(Some(state)) = tokio::time::timeout(LONG, states.recv()).await {
        output = state.output;
    }
    output
}

/// Stops at `line`, where `total` is 3 and `prices` has children, then runs to the end.
async fn debugs(place: &Place, target: Target, line: u32, printed: &str) {
    let tools = tools(place);
    let path = match &target {
        Target::Program(path) => path.clone(),
        Target::Test(case) => case.path.clone(),
    };
    if let Some(install) = debug::missing(&tools, &place.root, &path).await {
        install.run(&tools).await.unwrap();
    }
    let breakpoints = BTreeMap::from([(path.clone(), vec![line])]);
    let (debugger, mut states) = Debugger::start(&tools, &place.root, &target, &breakpoints).await.unwrap();
    let state = stopped(&mut states, line).await;
    assert_eq!(state.frames[0].path.as_deref(), Some(path.as_str()), "{state:?}");
    let total = state.variables.iter().find(|variable| variable.name == "total").unwrap_or_else(|| panic!("{state:?}"));
    assert_eq!(total.value, "3");
    let prices = state.variables.iter().find(|variable| variable.name == "prices").unwrap();
    let children = debugger.expand(prices.children).await.unwrap();
    assert!(children.iter().any(|child| child.value == "2"), "{children:?}");
    debugger.step_over();
    stopped(&mut states, line + 1).await;
    debugger.resume();
    let output = output(&mut states).await;
    assert!(output.contains(printed), "{output}");
    debugger.stop().await;

    let (debugger, mut states) = Debugger::start(&tools, &place.root, &target, &breakpoints).await.unwrap();
    stopped(&mut states, line).await;
    assert!(!processes_of(place).is_empty());
    debugger.stop().await;
    support::until("the end of the program", || processes_of(place).is_empty()).await;
    let (debugger, mut states) = Debugger::start(&tools, &place.root, &target, &breakpoints).await.unwrap();
    stopped(&mut states, line).await;
    drop(debugger);
    support::until("the end of the program", || processes_of(place).is_empty()).await;
}

/// The processes that have the folder of the test in their command or as their working folder.
fn processes_of(place: &Place) -> Vec<String> {
    let base = place.base().to_string_lossy().into_owned();
    let processes = std::fs::read_dir("/proc").unwrap().flatten().map(|entry| entry.path());
    processes
        .filter_map(|process| {
            let command = std::fs::read(process.join("cmdline")).ok()?;
            let folder = std::fs::read_link(process.join("cwd")).unwrap_or_default();
            let command = String::from_utf8_lossy(&command).replace('\0', " ");
            (command.contains(&base) || folder.starts_with(&base)).then_some(command)
        })
        .collect()
}

fn test_case(place: &Place, path: &str) -> Target {
    Target::Test(discover(&place.root, path, &place.read(path)).remove(0))
}

#[tokio::test]
#[ignore = "downloads delve"]
async fn delve_debugs_go() {
    let body = "\tprices := []int{1, 2}\n\ttotal := prices[0] + prices[1]\n\tfmt.Println(\"sum\", total)\n\tfmt.Println(\"end\")\n}\n";
    let place = Place::new(&[("go.mod", "module demo\n\ngo 1.21\n")]);
    place.write("main.go", &format!("package main\n\nimport \"fmt\"\n\nfunc main() {{\n{body}"));
    place.write(
        "cart_test.go",
        &format!("package main\n\nimport (\n\t\"fmt\"\n\t\"testing\"\n)\n\nfunc TestCart(t *testing.T) {{\n{body}"),
    );
    debugs(&place, Target::Program("main.go".into()), 8, "sum 3").await;
    debugs(&place, test_case(&place, "cart_test.go"), 11, "sum 3").await;
    let left: Vec<_> = std::fs::read_dir(place.root.path()).unwrap().flatten().map(|entry| entry.file_name()).collect();
    assert_eq!(left.len(), 3, "{left:?}");

    place.write("main.go", "package main\n\nfunc main() { nothing() }\n");
    let (_debugger, mut states) =
        Debugger::start(&tools(&place), &place.root, &Target::Program("main.go".into()), &BTreeMap::new())
            .await
            .unwrap();
    let output = output(&mut states).await;
    assert!(output.contains("undefined: nothing"), "{output}");
}

#[tokio::test]
#[ignore = "downloads debugpy"]
async fn debugpy_debugs_python() {
    let body = "    prices = [1, 2]\n    total = sum(prices)\n    print('sum', total)\n    print('end')\n";
    let place = Place::new(&[("main.py", &format!("def main():\n{body}\nmain()\n"))]);
    debugs(&place, Target::Program("main.py".into()), 4, "sum 3").await;
}

#[tokio::test]
#[ignore = "downloads js-debug"]
async fn js_debug_debugs_node() {
    let body = "  const prices = [1, 2];\n  const total = prices[0] + prices[1];\n  console.log('sum', total);\n  console.log('end');\n}";
    let place = Place::new(&[("package.json", "{\"type\": \"module\"}")]);
    place.write("main.js", &format!("function main() {{\n{body}\nmain();\n"));
    place.write("cart.test.ts", &format!("import test from 'node:test';\ntest('cart', () => {{\n{body});\n"));
    debugs(&place, Target::Program("main.js".into()), 4, "sum 3").await;
    debugs(&place, test_case(&place, "cart.test.ts"), 5, "sum 3").await;
}
