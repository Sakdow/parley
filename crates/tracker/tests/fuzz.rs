//! No document of Jira stops the engine, no Markdown gives a document that Jira refuses, and a plain text stays plain.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use proptest::{prelude::*, test_runner::RngSeed};
use serde_json::{Value, json};
use tracker::adf::{to_document, to_markdown};

const KINDS: [&str; 34] = [
    "doc",
    "paragraph",
    "heading",
    "bulletList",
    "orderedList",
    "listItem",
    "taskList",
    "taskItem",
    "decisionList",
    "decisionItem",
    "codeBlock",
    "blockquote",
    "panel",
    "table",
    "tableRow",
    "tableHeader",
    "tableCell",
    "rule",
    "mediaSingle",
    "mediaGroup",
    "media",
    "expand",
    "blockCard",
    "inlineCard",
    "mediaInline",
    "hardBreak",
    "mention",
    "emoji",
    "date",
    "status",
    "extension",
    "layoutSection",
    "text",
    "future",
];

const WORDS: &str = "[a-zé*_`~<>#&; |\\\\\\[\\]()!.0-9+-]{0,12}";

fn attrs() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        Just(json!([1, "two"])),
        (WORDS, any::<i64>()).prop_map(|(text, number)| json!({
            "text": text, "alt": text, "url": text, "title": text, "language": text, "id": text, "shortName": text,
            "level": number, "order": number.unsigned_abs() >> 1, "colspan": number, "rowspan": number,
            "timestamp": number.to_string(),
            "state": "DONE", "panelType": "info", "data": { "url": text, "name": text },
        })),
    ]
}

fn marks() -> impl Strategy<Value = Value> {
    let mark = prop::sample::select(vec!["strong", "em", "strike", "code", "link", "underline", "future"]);
    let mark = (mark, WORDS).prop_map(|(kind, url)| json!({ "type": kind, "attrs": { "href": url } }));
    prop::collection::vec(mark, 0..4).prop_map(Value::Array)
}

fn node() -> impl Strategy<Value = Value> {
    let kind = || prop::sample::select(KINDS.to_vec());
    let leaf = prop_oneof![
        6 => (WORDS, marks()).prop_map(|(text, marks)| json!({ "type": "text", "text": text, "marks": marks })),
        2 => (kind(), attrs()).prop_map(|(kind, attrs)| json!({ "type": kind, "attrs": attrs })),
        1 => prop_oneof![Just(Value::Null), Just(json!(7)), Just(json!({})), Just(json!("text"))],
    ];
    leaf.prop_recursive(5, 60, 5, move |inner| {
        (kind(), attrs(), prop::collection::vec(inner, 0..5))
            .prop_map(|(kind, attrs, content)| json!({ "type": kind, "attrs": attrs, "content": content }))
    })
}

fn markdown() -> impl Strategy<Value = String> {
    let part = prop_oneof![
        prop::sample::select(vec![
            "# ",
            "- ",
            "1. ",
            "> ",
            "```",
            "\n",
            "\n\n",
            "    ",
            "  ",
            "**",
            "*",
            "_",
            "~~",
            "`",
            "[",
            "](",
            ")",
            "![",
            "@[",
            "](712020:a-1)",
            "@",
            "https://a.test/x",
            "<https://a.test>",
            "<b>",
            "---",
            "|",
            "\\",
            "&amp;",
            "  \n",
            "\t",
            "\r\n",
        ])
        .prop_map(String::from),
        "[a-zé ]{1,6}",
    ];
    prop::collection::vec(part, 0..24).prop_map(|parts| parts.concat())
}

/// The letters of a document, without its lines and its spaces.
fn letters(node: &Value) -> String {
    let own = node["text"].as_str().unwrap_or_default().chars().filter(|c| !c.is_whitespace());
    own.chain(node["content"].as_array().into_iter().flatten().flat_map(|n| letters(n).chars().collect::<Vec<_>>()))
        .collect()
}

proptest! {
    // One seed, so a run on another computer finds the same stories. A new seed is a new search.
    #![proptest_config(ProptestConfig {
        cases: 3000,
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn any_document_reads_without_a_stop(node in node()) {
        to_markdown(&node);
        to_markdown(&json!({ "type": "doc", "version": 1, "content": [node] }));
    }

    #[test]
    fn any_markdown_gives_a_document_that_jira_accepts(text in markdown()) {
        let document = to_document(&text);
        prop_assert_eq!(fake_jira::document_fault(&document), None, "{}", document);
    }

    #[test]
    fn a_plain_text_comes_back_with_the_same_letters(
        text in "[a-c1*_`~<>#&;|\\\\\\[\\]()!.:/=\"' \n+-]{1,24}"
    ) {
        let content = json!([{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }]);
        let document = json!({ "type": "doc", "version": 1, "content": content });
        let markdown = to_markdown(&document);
        let back = to_document(&markdown);
        prop_assert_eq!(letters(&back), letters(&document), "{}", markdown);
        let signs = back.to_string();
        prop_assert!(!signs.contains("\"strong\"") && !signs.contains("\"em\"") && !signs.contains("listItem"), "{}", markdown);
    }
}
