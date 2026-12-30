use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde_json::{Value, json};

/// The document of a comment that the user wrote in Markdown. `@[Name](account)` calls a person.
pub fn to_document(markdown: &str) -> Value {
    let mut events = Parser::new_ext(markdown, Options::ENABLE_STRIKETHROUGH);
    json!({ "type": "doc", "version": 1, "content": blocks(&mut events, Place::Page) })
}

/// Jira refuses a title, a quote and a rule in a quote or in a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Page,
    Inside,
}

/// Reads the blocks to the end of the block that holds them.
fn blocks(events: &mut Parser, place: Place) -> Vec<Value> {
    let mut out = Vec::new();
    // The item of a short list has its text without a paragraph.
    let mut loose = Texts::default();
    while let Some(event) = events.next() {
        let start = match event {
            Event::End(end) if !is_style(end) => break,
            Event::Rule => {
                out.extend(loose.paragraph());
                if place == Place::Page {
                    out.push(json!({ "type": "rule" }));
                }
                continue;
            }
            Event::Start(tag) if !is_style(tag.to_end()) => tag,
            inline => {
                loose.push(inline);
                continue;
            }
        };
        out.extend(loose.paragraph());
        match start {
            Tag::Paragraph => out.extend(texts(events).paragraph()),
            Tag::Heading { level, .. } if place == Place::Page => {
                let content = texts(events).finish();
                out.push(json!({ "type": "heading", "attrs": { "level": level as usize }, "content": content }));
            }
            Tag::Heading { .. } => {
                let mut title = Texts { marks: vec![json!({ "type": "strong" })], ..Texts::default() };
                title.read(events);
                out.extend(title.paragraph());
            }
            Tag::BlockQuote(_) => {
                let inside = blocks(events, Place::Inside);
                match place {
                    Place::Page if inside.is_empty() => {}
                    Place::Page => out.push(json!({ "type": "blockquote", "content": inside })),
                    Place::Inside => out.extend(inside),
                }
            }
            Tag::CodeBlock(kind) => out.push(code(events, &kind)),
            Tag::List(first) => out.push(list(events, first)),
            _ => out.extend(blocks(events, place)),
        }
    }
    out.extend(loose.paragraph());
    out
}

fn is_style(end: TagEnd) -> bool {
    matches!(end, TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image)
}

fn code(events: &mut Parser, kind: &CodeBlockKind) -> Value {
    let mut text = String::new();
    for event in events.by_ref() {
        match event {
            Event::Text(part) => text.push_str(&part),
            _ => break,
        }
    }
    let mut out = json!({ "type": "codeBlock" });
    if let CodeBlockKind::Fenced(words) = kind
        && let Some(language) = words.split_whitespace().next()
    {
        out["attrs"] = json!({ "language": language });
    }
    let text = text.strip_suffix('\n').unwrap_or(&text);
    if !text.is_empty() {
        out["content"] = json!([{ "type": "text", "text": text }]);
    }
    out
}

fn list(events: &mut Parser, first: Option<u64>) -> Value {
    let mut items = Vec::new();
    while let Some(Event::Start(Tag::Item)) = events.next() {
        let mut content = blocks(events, Place::Inside);
        // Jira refuses an item that is empty or that starts with a list.
        if content.first().is_none_or(|node| node["type"] != "paragraph" && node["type"] != "codeBlock") {
            content.insert(0, json!({ "type": "paragraph", "content": [] }));
        }
        items.push(json!({ "type": "listItem", "content": content }));
    }
    match first {
        Some(first) => json!({ "type": "orderedList", "attrs": { "order": first }, "content": items }),
        None => json!({ "type": "bulletList", "content": items }),
    }
}

fn texts(events: &mut Parser) -> Texts {
    let mut texts = Texts::default();
    texts.read(events);
    texts
}

/// The nodes of one paragraph.
#[derive(Default)]
struct Texts {
    nodes: Vec<Value>,
    marks: Vec<Value>,
    /// The account and the name of the person that the link in progress calls.
    person: Option<(String, String)>,
    /// How many nodes were there at the start of each open link.
    links: Vec<usize>,
}

impl Texts {
    /// Reads to the end of the block.
    fn read(&mut self, events: &mut Parser) {
        for event in events.by_ref() {
            if matches!(event, Event::End(end) if !is_style(end)) {
                break;
            }
            self.push(event);
        }
    }

    fn push(&mut self, event: Event) {
        if let Some((_, name)) = &mut self.person {
            match event {
                Event::Text(text) | Event::Code(text) => name.push_str(&text),
                Event::SoftBreak | Event::HardBreak => name.push(' '),
                Event::End(TagEnd::Link) => self.call(),
                _ => {}
            }
            return;
        }
        match event {
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => self.text(&text, false),
            Event::Code(text) => self.text(&text, true),
            // The user sees the two lines in the box, so the comment keeps them.
            Event::SoftBreak | Event::HardBreak => self.nodes.push(json!({ "type": "hardBreak" })),
            Event::Start(Tag::Emphasis) => self.marks.push(json!({ "type": "em" })),
            Event::Start(Tag::Strong) => self.marks.push(json!({ "type": "strong" })),
            Event::Start(Tag::Strikethrough) => self.marks.push(json!({ "type": "strike" })),
            Event::Start(Tag::Link { dest_url, .. }) if is_account(&dest_url) && self.takes_sign() => {
                self.person = Some((dest_url.to_string(), String::new()));
            }
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                self.marks.push(json!({ "type": "link", "attrs": { "href": &*dest_url } }));
                self.links.push(self.nodes.len());
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                let is_empty = self.links.pop() == Some(self.nodes.len());
                let url = self.marks.last().and_then(|mark| mark["attrs"]["href"].as_str()).map(String::from);
                if let Some(url) = url.filter(|_| is_empty) {
                    self.text(&url, false);
                }
                self.marks.pop();
            }
            Event::End(_) => {
                self.marks.pop();
            }
            _ => {}
        }
    }

    fn text(&mut self, text: &str, code: bool) {
        if text.is_empty() {
            return;
        }
        // Jira refuses the same mark two times, and a code with another mark than a link.
        let mut marks: Vec<Value> = Vec::new();
        for mark in &self.marks {
            if !marks.iter().any(|m| m["type"] == mark["type"]) && (!code || mark["type"] == "link") {
                marks.push(mark.clone());
            }
        }
        if code {
            marks.push(json!({ "type": "code" }));
        }
        let marks = Value::Array(marks);
        // The parser cuts a text at each character that could be a sign.
        if let Some(last) = self.nodes.last_mut().filter(|n| n["type"] == "text" && n["marks"] == marks)
            && let Value::String(before) = &mut last["text"]
        {
            return before.push_str(text);
        }
        self.nodes.push(json!({ "type": "text", "text": text, "marks": marks }));
    }

    /// Takes the `@` before a link. An `@` after a letter belongs to an email.
    fn takes_sign(&mut self) -> bool {
        let Some(Value::String(text)) = self.nodes.last_mut().and_then(|n| n.get_mut("text")) else { return false };
        let Some(before) = text.strip_suffix('@') else { return false };
        if before.ends_with(char::is_alphanumeric) {
            return false;
        }
        *text = before.to_string();
        if text.is_empty() {
            self.nodes.pop();
        }
        true
    }

    fn call(&mut self) {
        if let Some((id, name)) = self.person.take() {
            self.nodes.push(json!({ "type": "mention", "attrs": { "id": id, "text": format!("@{}", name.trim()) } }));
        }
    }

    fn finish(&mut self) -> Vec<Value> {
        let nodes = std::mem::take(&mut self.nodes);
        self.marks.clear();
        nodes.into_iter().flat_map(with_links).collect()
    }

    fn paragraph(&mut self) -> Option<Value> {
        let content = self.finish();
        (!content.is_empty()).then(|| json!({ "type": "paragraph", "content": content }))
    }
}

/// An account is a word such as `712020:0a1b-2c3d`. It is never an address.
fn is_account(url: &str) -> bool {
    !url.is_empty()
        && !url.starts_with("mailto:")
        && url.chars().all(|c| c.is_ascii_alphanumeric() || ":-_".contains(c))
}

/// Cuts a text at its addresses, because Jira shows an address without a mark as a plain text.
fn with_links(node: Value) -> Vec<Value> {
    let marks = node["marks"].as_array().cloned().unwrap_or_default();
    let closed = marks.iter().any(|m| m["type"] == "link" || m["type"] == "code");
    let Some(text) = node["text"].as_str().filter(|_| !closed) else { return vec![clean(node)] };
    let mut out = Vec::new();
    let mut add = |text: &str, link: bool| {
        let mut marks = marks.clone();
        if link {
            marks.push(json!({ "type": "link", "attrs": { "href": text } }));
        }
        if !text.is_empty() {
            out.push(clean(json!({ "type": "text", "text": text, "marks": marks })));
        }
    };
    let mut rest = text;
    while let Some((start, end)) = address(rest) {
        add(&rest[..start], false);
        add(&rest[start..end], true);
        rest = &rest[end..];
    }
    add(rest, false);
    out
}

/// The place of the first address of a text.
fn address(text: &str) -> Option<(usize, usize)> {
    let starts = text.match_indices("http").map(|(at, _)| at);
    starts.into_iter().find_map(|start| {
        let rest = &text[start..];
        let name = rest.strip_prefix("https://").or(rest.strip_prefix("http://"))?;
        let end = rest.find(|c: char| c.is_whitespace() || "<>\"".contains(c)).unwrap_or(rest.len());
        let mut url = rest[..end].trim_end_matches(['.', ',', ':', ';', '!', '?', '\'']);
        // The parenthesis of the sentence is not a part of the address.
        while url.ends_with(')') && url.matches(')').count() > url.matches('(').count() {
            url = url[..url.len() - 1].trim_end_matches(['.', ',', ':', ';', '!', '?', '\'']);
        }
        let is_whole = name.starts_with(char::is_alphanumeric) && !text[..start].ends_with(char::is_alphanumeric);
        is_whole.then_some((start, start + url.len()))
    })
}

/// A node without a mark has no list of marks.
fn clean(mut node: Value) -> Value {
    if node["marks"].as_array().is_some_and(Vec::is_empty)
        && let Some(node) = node.as_object_mut()
    {
        node.remove("marks");
    }
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adf::to_markdown;

    fn content(markdown: &str) -> Value {
        to_document(markdown)["content"].take()
    }

    /// The content of the only paragraph.
    fn line(markdown: &str) -> Value {
        let mut content = content(markdown);
        assert_eq!((content.as_array().unwrap().len(), &content[0]["type"]), (1, &json!("paragraph")), "{markdown}");
        content[0]["content"].take()
    }

    fn text(text: &str, marks: &[&str]) -> Value {
        let marks: Vec<Value> = marks.iter().map(|kind| json!({ "type": kind })).collect();
        clean(json!({ "type": "text", "text": text, "marks": marks }))
    }

    fn link(text: &str, url: &str) -> Value {
        json!({ "type": "text", "text": text, "marks": [{ "type": "link", "attrs": { "href": url } }] })
    }

    #[test]
    fn an_image_or_a_link_without_a_text_keeps_its_address() {
        for (markdown, url) in
            [("![](https://a.test/b.png)", "https://a.test/b.png"), ("[](https://a.test)", "https://a.test")]
        {
            assert_eq!(line(markdown), json!([link(url, url)]), "{markdown}");
        }
    }

    #[test]
    fn a_document_has_its_version() {
        assert_eq!(to_document(""), json!({ "type": "doc", "version": 1, "content": [] }));
        assert_eq!(content("a\n\nb").as_array().unwrap().len(), 2);
    }

    #[test]
    fn the_styles_become_marks() {
        assert_eq!(
            line("a **b** *c* ~~d~~"),
            json!([
                text("a ", &[]),
                text("b", &["strong"]),
                text(" ", &[]),
                text("c", &["em"]),
                text(" ", &[]),
                text("d", &["strike"]),
            ])
        );
        assert_eq!(
            line("**a *b* `c`**"),
            json!([
                text("a ", &["strong"]),
                text("b", &["strong", "em"]),
                text(" ", &["strong"]),
                text("c", &["code"]),
            ])
        );
        assert_eq!(line("snake_case [x] & 1 < 2"), json!([text("snake_case [x] & 1 < 2", &[])]));
        assert_eq!(line("a\nb"), json!([text("a", &[]), { "type": "hardBreak" }, text("b", &[])]));
        assert_eq!(line("a <b>c</b>"), json!([text("a <b>c</b>", &[])]));
    }

    #[test]
    fn a_mention_needs_the_sign_and_an_account() {
        let wren = json!({ "type": "mention", "attrs": { "id": "712020:0a-1", "text": "@Wren Ash" } });
        assert_eq!(line("@[Wren Ash](712020:0a-1)"), json!([wren]));
        assert_eq!(line("Hi @[Wren Ash](712020:0a-1), see"), json!([text("Hi ", &[]), wren, text(", see", &[])]));
        assert_eq!(line("[Wren](712020:0a-1)"), json!([link("Wren", "712020:0a-1")]));
        assert_eq!(line("me@[a](b)"), json!([text("me@", &[]), link("a", "b")]));
        assert_eq!(line("@[a](https://a.test)"), json!([text("@", &[]), link("a", "https://a.test")]));
    }

    #[test]
    fn an_address_becomes_a_link() {
        assert_eq!(line("[a](https://a.test)"), json!([link("a", "https://a.test")]));
        assert_eq!(line("<https://a.test>"), json!([link("https://a.test", "https://a.test")]));
        assert_eq!(line("![a](https://a.test/b.png)"), json!([link("a", "https://a.test/b.png")]));
        assert_eq!(
            line("See (https://a.test/x_y?z=1)."),
            json!([text("See (", &[]), link("https://a.test/x_y?z=1", "https://a.test/x_y?z=1"), text(").", &[]),])
        );
        let nested = "https://a.test/a_(b)";
        assert_eq!(line(nested), json!([link(nested, nested)]));
        assert_eq!(
            line("`https://a.test` http:// xhttp://a"),
            json!([text("https://a.test", &["code"]), text(" http:// xhttp://a", &[]),])
        );
    }

    #[test]
    fn a_list_holds_lists_and_codes() {
        let said = |words: &str| json!({ "type": "paragraph", "content": [text(words, &[])] });
        let item = |content: Value| json!({ "type": "listItem", "content": content });
        let inner = json!({ "type": "orderedList", "attrs": { "order": 3 }, "content": [item(json!([said("b")]))] });
        assert_eq!(
            content("- a\n\n  3. b\n- c"),
            json!([
                { "type": "bulletList", "content": [item(json!([said("a"), inner])), item(json!([said("c")]))] },
            ])
        );
        let empty = json!({ "type": "paragraph", "content": [] });
        assert_eq!(
            content("-\n- # b"),
            json!([{ "type": "bulletList", "content": [
            item(json!([empty])),
            item(json!([{ "type": "paragraph", "content": [text("b", &["strong"])] }])),
        ] }])
        );
    }

    #[test]
    fn a_code_block_has_its_language_and_no_mark() {
        assert_eq!(
            content("```rust ignore\nlet a = 1;\n\n```"),
            json!([
                { "type": "codeBlock", "attrs": { "language": "rust" }, "content": [text("let a = 1;\n", &[])] },
            ])
        );
        assert_eq!(content("```\n```"), json!([{ "type": "codeBlock" }]));
    }

    #[test]
    fn a_comment_reads_as_the_user_wrote_it() {
        for markdown in [
            "One line with **bold**, *italic*, ~~gone~~ and `code`.",
            "## Why\n\nBecause.\n\n---\n\n> A quote\n>\n> of two parts",
            "- a\n  - b\n  - c\n- d\n\n1. e\n2. f",
            "```sql\nselect 1;\n```",
            "[a page](https://a.test/x) and <https://a.test/y>",
            "a  \nb",
            "\\*no style\\* and snake_case",
        ] {
            assert_eq!(to_markdown(&to_document(markdown)), markdown);
        }
    }
}
