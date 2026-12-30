//! The documents of Jira (Atlassian Document Format).

use serde_json::{Value, json};

/// One paragraph for each block of text.
pub fn of(text: &str) -> Value {
    let paragraph =
        |text: &str| json!({ "type": "paragraph", "content": [{ "type": "text", "text": text.replace('\n', " ") }] });
    let blocks: Vec<Value> = text.split("\n\n").map(str::trim).filter(|t| !t.is_empty()).map(paragraph).collect();
    json!({ "type": "doc", "version": 1, "content": blocks })
}

const INLINE: &[&str] = &["text", "hardBreak", "mention", "emoji", "inlineCard", "date", "status"];
const LISTS: &[&str] = &["bulletList", "orderedList", "codeBlock", "paragraph"];

/// The nodes that a node can hold, for the part of the schema that a comment uses.
fn holds(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "doc" => &["paragraph", "heading", "bulletList", "orderedList", "codeBlock", "blockquote", "rule", "table"],
        "paragraph" | "heading" => INLINE,
        "blockquote" | "listItem" => LISTS,
        "bulletList" | "orderedList" => &["listItem"],
        "codeBlock" => &["text"],
        "table" => &["tableRow"],
        "tableRow" => &["tableHeader", "tableCell"],
        "tableHeader" | "tableCell" => &["paragraph", "bulletList", "orderedList", "codeBlock"],
        "text" | "hardBreak" | "mention" | "emoji" | "inlineCard" | "date" | "status" | "rule" => &[],
        _ => return None,
    })
}

/// Why Jira refuses this document, as the schema of the format says it.
pub fn fault(document: &Value) -> Option<String> {
    if document["type"] != "doc" || document["version"] != 1 {
        return Some("a document needs the type `doc` and the version 1".into());
    }
    inside(document)
}

fn inside(node: &Value) -> Option<String> {
    let kind = node["type"].as_str().unwrap_or_default();
    let Some(allowed) = holds(kind) else { return Some(format!("`{kind}` is not a node")) };
    let children = node["content"].as_array().map(Vec::as_slice).unwrap_or_default();
    let text = node["text"].as_str().unwrap_or_default();
    let marks: Vec<&str> = node["marks"].as_array().into_iter().flatten().filter_map(|m| m["type"].as_str()).collect();
    let own = match kind {
        "text" if text.is_empty() => Some("a text is empty".to_string()),
        "text" if marks.contains(&"code") && marks.iter().any(|m| !matches!(*m, "code" | "link")) => {
            Some("a code has another mark".into())
        }
        "text" if (1..marks.len()).any(|i| marks[..i].contains(&marks[i])) => Some("a mark is there two times".into()),
        "mention" if node["attrs"]["id"].as_str().is_none_or(str::is_empty) => Some("a mention has no id".into()),
        "codeBlock" if children.iter().any(|c| !c["marks"].is_null()) => Some("a code block has a mark".into()),
        "listItem" if !matches!(children.first().and_then(|c| c["type"].as_str()), Some("paragraph" | "codeBlock")) => {
            Some("a list item starts with a paragraph".into())
        }
        "bulletList" | "orderedList" | "blockquote" if children.is_empty() => Some(format!("`{kind}` is empty")),
        _ => None,
    };
    let wrong = || {
        let child = children.iter().filter_map(|c| c["type"].as_str()).find(|c| !allowed.contains(c))?;
        Some(format!("`{kind}` cannot hold `{child}`"))
    };
    own.or_else(wrong).or_else(|| children.iter().find_map(inside))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_gives_a_document_that_the_server_accepts() {
        let document = of("One\nline.\n\nTwo.");
        assert_eq!(document["content"].as_array().unwrap().len(), 2);
        assert_eq!(document["content"][0]["content"][0]["text"], "One line.");
        assert_eq!(fault(&document), None);
    }

    #[test]
    fn a_document_out_of_the_schema_is_refused() {
        let doc = |content: Value| fault(&json!({ "type": "doc", "version": 1, "content": content }));
        let text = |text: &str| json!([{ "type": "text", "text": text }]);
        assert!(fault(&json!("text")).is_some());
        assert!(doc(json!([{ "type": "paragraph", "content": text("") }])).is_some());
        assert!(doc(json!([{ "type": "strange" }])).is_some());
        let heading = json!({ "type": "heading", "attrs": { "level": 1 }, "content": text("a") });
        assert!(doc(json!([{ "type": "blockquote", "content": [heading] }])).is_some());
        let nested = json!({ "type": "bulletList", "content": [{ "type": "listItem", "content": [] }] });
        assert!(doc(json!([nested])).is_some());
    }
}
