//! Tests that the crate finds and runs with the real runners, and texts that the real tools format.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod support;

use editor::{
    format::{self, Options},
    lsp::Servers,
    tests::{discover, run},
};
use protocol::{TestCase, TestState};
use support::{LONG, Place, real, real_tools};

async fn outcome(place: &Place, case: &TestCase) -> TestState {
    let mut running = run(&real_tools(&place.base().join("private")), &"repo".into(), case, LONG * 4);
    let mut last = TestState::Running;
    while let Some(state) = running.next().await {
        last = state;
    }
    last
}

/// Runs each test of the file. A name that starts with `bad` must fail, with `boom` in its output.
async fn check(place: &Place, path: &str, count: usize) {
    let cases = discover(&place.root, path, &place.read(path));
    assert_eq!(cases.len(), count, "{cases:?}");
    for case in cases {
        let state = outcome(place, &case).await;
        let last = case.name.rsplit([':', '/', '>', ' ']).next().unwrap().to_lowercase();
        match state {
            TestState::Passed { .. } => assert!(!last.contains("bad"), "{} passed", case.name),
            TestState::Failed { output, .. } => {
                let group = case.command.join(" ");
                assert!(last.contains("bad") || !last.contains("good"), "{group}\n{output}");
                assert!(output.contains("boom"), "{group}\n{output}");
            }
            TestState::Running => panic!("{} never ended", case.name),
        }
    }
}

#[tokio::test]
async fn go_runs_one_test_at_a_time() {
    if real("go").is_none() {
        return;
    }
    let text = "//go:build slow\n\npackage shop\n\nimport \"testing\"\n\nfunc TestGood(t *testing.T) {}\nfunc TestBad(t *testing.T) { t.Fatal(\"boom\") }\nfunc TestGroup(t *testing.T) {\n\tt.Run(\"is (good)\", func(t *testing.T) {})\n\tt.Run(\"is bad\", func(t *testing.T) { t.Fatal(\"boom\") })\n}\n";
    let place = Place::new(&[("go.mod", "module demo\n\ngo 1.21\n"), ("shop/cart_test.go", text)]);
    check(&place, "shop/cart_test.go", 5).await;
    let mut gone = discover(&place.root, "shop/cart_test.go", text).remove(0);
    gone.command[5] = "^TestGone$".into();
    let TestState::Failed { output, .. } = outcome(&place, &gone).await else { panic!("a missing test passed") };
    assert!(output.contains("No test ran"), "{output}");
}

#[tokio::test]
async fn cargo_runs_one_test_at_a_time() {
    if real("cargo").is_none() {
        return;
    }
    let text = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn good() {}\n    #[test]\n    #[ignore]\n    fn bad() { panic!(\"boom\") }\n}\n";
    let manifest = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n";
    let place = Place::new(&[("Cargo.toml", manifest), ("src/lib.rs", "mod shop;\n"), ("src/shop.rs", text)]);
    check(&place, "src/shop.rs", 2).await;
}

#[tokio::test]
async fn node_runs_one_test_at_a_time() {
    if real("node").is_none() {
        return;
    }
    let text = "import { test, describe, it } from 'node:test';\ntest('good', () => {});\ntest('bad', () => { throw new Error('boom') });\ndescribe('shop (1)', () => {\n  it('is good', () => {});\n  it('is bad', () => { throw new Error('boom') });\n});\n";
    let place = Place::new(&[("package.json", "{\"type\": \"module\"}"), ("cart.test.js", text)]);
    check(&place, "cart.test.js", 5).await;
}

#[tokio::test]
async fn gofmt_and_rustfmt_format_from_the_standard_input() {
    let manifest = "[package]\nname = \"demo\"\nedition = \"2024\"\n\n[workspace]\n";
    let place = Place::new(&[("Cargo.toml", manifest), ("rustfmt.toml", "max_width = 40\n"), ("a.go", "kept")]);
    let servers = Servers::new(real_tools(&place.base().join("private"))).0;
    let format =
        async |path: &str, text: &str| format::format(&servers, &place.root, path, text, &Options::default()).await;
    if real("gofmt").is_some() {
        let result = format("a.go", "package a\n\nfunc  a( ) {}\n\nvar b = 1\n").await.unwrap().unwrap();
        assert_eq!((result.text.as_str(), result.edits.len()), ("package a\n\nfunc a() {}\n\nvar b = 1\n", 1));
        assert!(format("a.go", "package").await.unwrap_err().to_string().contains("gofmt"));
        assert_eq!(place.read("a.go"), "kept");
    }
    if real("rustfmt").is_some() {
        let result = format("src/a.rs", "async fn a(first: u32, second: u32, third: u32) {}\n").await.unwrap().unwrap();
        assert_eq!(result.text.lines().count(), 6, "{}", result.text);
    }
}
