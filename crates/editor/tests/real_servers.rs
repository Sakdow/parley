//! The real gopls and rust-analyzer on small projects.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod support;

use editor::{
    Language,
    lsp::{Event, Servers, Timing},
};
use protocol::{Level, Place as At, Problem};
use support::{Place, event, real, real_tools};
use tokio::sync::mpsc::UnboundedReceiver;

const GO: &[(&str, &str)] = &[
    ("go.mod", "module demo\n\ngo 1.21\n"),
    (
        "shop/cart.go",
        "package shop\n\n// Total adds the prices.\nfunc Total(prices []int) int {\n\tsum := 0 // é🦀\n\tfor _, price := range prices {\n\t\tsum += price\n\t}\n\treturn sum\n}\n",
    ),
    (
        "main.go",
        "package main\n\nimport (\n\t\"fmt\"\n\n\t\"demo/shop\"\n)\n\nfunc main() {\n\tfmt.Println(\"🦀\", shop.Total([]int{1}))\n}\n",
    ),
];

const RUST: &[(&str, &str)] = &[
    ("Cargo.toml", "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n"),
    (
        "src/lib.rs",
        "pub mod cart;\n\npub fn show() -> String {\n    format!(\"{}{}\", \"é🦀\", cart::total(&[1]))\n}\n",
    ),
    ("src/cart.rs", "/// Adds the prices.\npub fn total(prices: &[i32]) -> i32 {\n    prices.iter().sum()\n}\n"),
];

fn positions(places: &[At]) -> Vec<(&str, u32, u32)> {
    places.iter().map(|place| (place.path.as_str(), place.line, place.column)).collect()
}

async fn problem(events: &mut UnboundedReceiver<Event>, wanted: &str) -> Problem {
    event(events, |event| match event {
        Event::Problems { path, problems, .. } if path == wanted => {
            problems.into_iter().find(|problem| problem.level == Level::Error)
        }
        _ => None,
    })
    .await
}

async fn no_error(events: &mut UnboundedReceiver<Event>, wanted: &str) {
    event(events, |event| match event {
        Event::Problems { path, problems, .. } if path == wanted => {
            problems.iter().all(|problem| problem.level != Level::Error).then_some(())
        }
        _ => None,
    })
    .await;
}

#[tokio::test]
async fn gopls_answers_every_question() {
    if real("gopls").is_none() || real("go").is_none() {
        return;
    }
    let place = Place::new(GO);
    let root = &place.root;
    // A cold gopls loads the standard library first.
    // Under the load of the whole suite, it needs more than a quick query.
    let timing = Timing { quick: Timing::default().slow, ..Timing::default() };
    let (servers, mut events) = Servers::with_timing(real_tools(&place.base().join("private")), timing);
    let call = place.find("main.go", "Total");

    let card = servers.hover(root, &call, None).await.unwrap().unwrap();
    assert_eq!(card.signature, "func shop.Total(prices []int) int");
    assert!(card.text.contains("Total adds the prices."), "{}", card.text);
    assert_eq!(positions(&servers.definition(root, &call, None).await.unwrap()), [("shop/cart.go", 4, 6)]);
    let references = servers.references(root, &call, None).await.unwrap();
    assert_eq!(positions(&references), [("main.go", 10, 25), ("shop/cart.go", 4, 6)]);
    let library = servers.definition(root, &place.find("main.go", "Println"), None).await.unwrap();
    assert!(library[0].path.starts_with('/') && library[0].text.contains("func Println"), "{library:?}");
    assert!(servers.hover(root, &library[0], None).await.unwrap().unwrap().signature.contains("Println"));

    let edits = servers.rename(root, &call, "Sum", None).await.unwrap();
    let files: Vec<_> = edits.iter().map(|edit| edit.path.as_str()).collect();
    assert_eq!(files, ["main.go", "shop/cart.go", "shop/cart.go"]);
    let mine: Vec<_> = edits.iter().filter(|edit| edit.path == "main.go").cloned().collect();
    assert!(editor::edits::apply(&place.read("main.go"), &mine).unwrap().contains("\"🦀\", shop.Sum([]int{1})"));
    assert!(servers.rename(root, &call, "not a name", None).await.is_err());

    let draft = place.read("main.go").replace("shop.Total([]int{1})", "shop.To");
    let cursor = At { column: call.column + 2, ..call.clone() };
    let found = servers.complete(root, &cursor, &draft).await.unwrap();
    assert_eq!((found[0].label.as_str(), found[0].kind.as_str()), ("Total", "function"));

    let symbols = servers.symbols(root, Language::Go, "Total").await.unwrap();
    assert!(symbols.iter().any(|symbol| symbol.place.path == "shop/cart.go"), "{symbols:?}");
    let formatted = servers.format(root, "main.go", "package main\nfunc  main( ) {}\n").await.unwrap().unwrap();
    assert!(formatted.contains("func main() {}"), "{formatted}");

    let broken = place.read("main.go").replace("shop.Total([]int{1})", "shop.Totl(1)");
    servers.open(root, "main.go", &broken).unwrap();
    let error = problem(&mut events, "main.go").await;
    assert_eq!((error.place.line, error.place.column), (10, 25), "{error:?}");
    servers.change(root, "main.go", &place.read("main.go")).unwrap();
    no_error(&mut events, "main.go").await;

    let unused = place.read("main.go").replace("import (", "import (\n\t\"os\"");
    servers.change(root, "main.go", &unused).unwrap();
    let error = problem(&mut events, "main.go").await;
    let fixes = servers.fixes(root, &error, None).await.unwrap();
    assert!(fixes.iter().any(|fix| !fix.edits.is_empty()), "{error:?} {fixes:?}");
    servers.change(root, "main.go", &place.read("main.go")).unwrap();
    no_error(&mut events, "main.go").await;

    place.write("shop/cart.go", "package shop\n\nfunc Total(prices string) int { return 0 }\n");
    servers.files_changed(root, vec![root.path().join("shop/cart.go")]).await;
    let error = problem(&mut events, "main.go").await;
    assert_eq!(error.place.line, 10, "{error:?}");
    servers.stop_all().await;
}

#[tokio::test]
async fn rust_analyzer_answers_every_question() {
    if real("rust-analyzer").is_none() || real("cargo").is_none() {
        return;
    }
    let place = Place::new(RUST);
    let root = &place.root;
    let (servers, mut events) = Servers::with_timing(
        real_tools(&place.base().join("private")),
        editor::lsp::Timing { quick: support::LONG, slow: support::LONG, ..Default::default() },
    );
    let call = place.find("src/lib.rs", "total");

    let card = servers.hover(root, &call, None).await.unwrap().unwrap();
    assert!(card.signature.contains("pub fn total(prices: &[i32]) -> i32"), "{card:?}");
    assert_eq!(card.text, "Adds the prices.");
    assert_eq!(positions(&servers.definition(root, &call, None).await.unwrap()), [("src/cart.rs", 2, 8)]);
    let references = servers.references(root, &call, None).await.unwrap();
    assert_eq!(positions(&references), [("src/cart.rs", 2, 8), ("src/lib.rs", 4, 34)]);

    let edits = servers.rename(root, &call, "sum", None).await.unwrap();
    let mine: Vec<_> = edits.iter().filter(|edit| edit.path == "src/lib.rs").cloned().collect();
    assert_eq!((edits.len(), mine.len()), (2, 1));
    assert!(editor::edits::apply(&place.read("src/lib.rs"), &mine).unwrap().contains("\"é🦀\", cart::sum(&[1])"));

    let draft = place.read("src/lib.rs").replace("cart::total(&[1])", "cart::to");
    let found = servers.complete(root, &At { column: call.column + 2, ..call.clone() }, &draft).await.unwrap();
    assert_eq!((found[0].label.as_str(), found[0].insert.as_str()), ("total", "total"), "{:?}", found[0]);

    let broken = place.read("src/lib.rs").replace("cart::total(&[1]))", "cart::total(&[1])");
    servers.open(root, "src/lib.rs", &broken).unwrap();
    assert_eq!(problem(&mut events, "src/lib.rs").await.place.path, "src/lib.rs");
    servers.change(root, "src/lib.rs", &place.read("src/lib.rs")).unwrap();
    no_error(&mut events, "src/lib.rs").await;
    servers.stop_all().await;
}
