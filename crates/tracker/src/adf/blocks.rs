use super::inline::{card, code_span, image, is_inline, line, longest_run, nameless, own_text};
use serde_json::Value;

/// The Markdown of a document. A node that this version does not know gives its text.
pub fn to_markdown(document: &Value) -> String {
    match document {
        Value::String(text) => text.clone(),
        _ => blocks(children(document)),
    }
}

pub fn kind(node: &Value) -> &str {
    node["type"].as_str().unwrap_or_default()
}

pub fn attr<'a>(node: &'a Value, name: &str) -> &'a str {
    node["attrs"][name].as_str().unwrap_or_default()
}

pub fn children(node: &Value) -> &[Value] {
    node["content"].as_array().map(Vec::as_slice).unwrap_or_default()
}

/// The blocks of a node. The texts that stand outside a paragraph make one.
fn parts(nodes: &[Value]) -> Vec<String> {
    let groups = nodes.chunk_by(|a, b| is_inline(a) && is_inline(b));
    let text = |group: &[Value]| match group.first() {
        Some(first) if !is_inline(first) => block(first),
        _ => line(group),
    };
    groups.map(text).filter(|text| !text.trim().is_empty()).collect()
}

fn blocks(nodes: &[Value]) -> String {
    parts(nodes).join("\n\n")
}

fn block(node: &Value) -> String {
    let inside = children(node);
    match kind(node) {
        "paragraph" | "caption" => line(inside),
        "heading" => {
            let level = node["attrs"]["level"].as_u64().unwrap_or(1).clamp(1, 6) as usize;
            let title = line(inside).replace("  \n", " ");
            if title.is_empty() { title } else { format!("{} {title}", "#".repeat(level)) }
        }
        "bulletList" | "decisionList" => list(inside, |_| "- ".into()),
        "orderedList" => {
            let first = node["attrs"]["order"].as_u64().unwrap_or(1) as usize;
            list(inside, |index| format!("{}. ", first + index))
        }
        "taskList" => tasks(inside),
        "codeBlock" => code(node),
        "blockquote" => quote(&blocks(inside)),
        "panel" => {
            let note = match attr(node, "panelType") {
                "info" | "note" => "[!NOTE]\n",
                "tip" | "success" => "[!TIP]\n",
                "warning" => "[!WARNING]\n",
                "error" => "[!CAUTION]\n",
                _ => "",
            };
            quote(&format!("{note}{}", blocks(inside)))
        }
        "table" => table(inside),
        "rule" => "---".into(),
        "media" => image(node),
        "blockCard" | "embedCard" => card(node),
        "expand" | "nestedExpand" => {
            let title = attr(node, "title").trim();
            let title = if title.is_empty() { String::new() } else { format!("**{title}**") };
            [title, blocks(inside)].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n\n")
        }
        _ if inside.is_empty() && own_text(node).is_empty() => nameless(node),
        _ if inside.is_empty() => own_text(node).into(),
        _ => blocks(inside),
    }
}

/// Moves each line after the first one to the right, so it stays in its item.
fn indented(text: &str, width: usize) -> String {
    let space = " ".repeat(width);
    let mut lines = text.split('\n');
    let first = lines.next().unwrap_or_default().to_string();
    lines.fold(first, |all, line| if line.is_empty() { all + "\n" } else { format!("{all}\n{space}{line}") })
}

fn list(items: &[Value], mark: impl Fn(usize) -> String) -> String {
    let item = |(index, item): (usize, &Value)| {
        let mark = mark(index);
        format!("{mark}{}", indented(&body(children(item)), mark.len())).trim_end().to_string()
    };
    items.iter().enumerate().map(item).collect::<Vec<_>>().join("\n")
}

/// The text of an item. A list under a text needs no empty line.
fn body(nodes: &[Value]) -> String {
    let is_list = |text: &str| text.starts_with("- ") || text.starts_with("1. ");
    parts(nodes).into_iter().fold(String::new(), |all, part| {
        let between = match all.is_empty() {
            true => "",
            false if is_list(&part) => "\n",
            false => "\n\n",
        };
        all + between + &part
    })
}

fn tasks(items: &[Value]) -> String {
    let item = |item: &Value| match kind(item) {
        // A list inside a list stands beside its item, not in it.
        "taskList" => format!("  {}", indented(&tasks(children(item)), 2)),
        _ => {
            let mark = if attr(item, "state") == "DONE" { "[x]" } else { "[ ]" };
            format!("- {mark} {}", indented(&body(children(item)), 2)).trim_end().to_string()
        }
    };
    items.iter().map(item).collect::<Vec<_>>().join("\n")
}

fn code_text(node: &Value) -> String {
    children(node).iter().map(own_text).collect()
}

fn code(node: &Value) -> String {
    let text = code_text(node);
    if text.trim().is_empty() {
        return String::new();
    }
    let fence = "`".repeat(3.max(longest_run(&text) + 1));
    format!("{fence}{}\n{}\n{fence}", attr(node, "language"), text.trim_end_matches('\n'))
}

fn quote(text: &str) -> String {
    let line = |line: &str| if line.is_empty() { ">".to_string() } else { format!("> {line}") };
    text.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

fn table(rows: &[Value]) -> String {
    let is_title = |row: &Value| !children(row).is_empty() && children(row).iter().all(|c| kind(c) == "tableHeader");
    let titled = rows.first().is_some_and(is_title);
    let mut lines = grid(rows);
    if !titled {
        // A table of Markdown always has a line of titles.
        lines.insert(0, Vec::new());
    }
    let width = lines.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return String::new();
    }
    let draw = |mut cells: Vec<String>| {
        cells.resize(width, String::new());
        format!("| {} |", cells.join(" | "))
    };
    let mut lines = lines.into_iter().map(draw);
    let title = lines.next().unwrap_or_default();
    let rule = format!("|{}", " --- |".repeat(width));
    [title, rule].into_iter().chain(lines).collect::<Vec<_>>().join("\n")
}

/// The cells of each row. A cell that covers several rows comes again in each of them, so the cells after it stay in
/// their column.
fn grid(rows: &[Value]) -> Vec<Vec<String>> {
    // For each column, the rows that its last cell still covers, and the text of this cell.
    let mut held: Vec<(u64, String)> = Vec::new();
    rows.iter().map(|row| cells(row, &mut held)).collect()
}

fn cells(row: &Value, held: &mut Vec<(u64, String)>) -> Vec<String> {
    let mut line = Vec::new();
    for cell in children(row) {
        while let Some((left, text)) = held.get_mut(line.len()).filter(|(left, _)| *left > 0) {
            *left -= 1;
            line.push(text.clone());
        }
        let mut text = cell_text(cell);
        for _ in 0..span(cell, "colspan") {
            let below = (span(cell, "rowspan") - 1, text.clone());
            match held.get_mut(line.len()) {
                Some(column) => *column = below,
                None => held.push(below),
            }
            // The other columns of a wide cell are empty.
            line.push(std::mem::take(&mut text));
        }
    }
    for (left, text) in held.iter_mut().skip(line.len()) {
        line.push(if *left > 0 { text.clone() } else { String::new() });
        *left = left.saturating_sub(1);
    }
    line
}

fn span(cell: &Value, side: &str) -> u64 {
    // A table of Jira never has more columns than this.
    let most = if side == "colspan" { 64 } else { u64::MAX };
    cell["attrs"][side].as_u64().unwrap_or(1).clamp(1, most)
}

/// A cell of Markdown is one line.
fn cell_text(cell: &Value) -> String {
    let one = |node: &Value| match kind(node) {
        "codeBlock" => {
            let text = code_text(node);
            let line = |line: &str| if line.trim().is_empty() { String::new() } else { code_span(line) };
            text.trim_end().lines().map(line).collect()
        }
        _ => {
            let text = if is_inline(node) { line(std::slice::from_ref(node)) } else { block(node) };
            text.lines().map(|l| l.trim_end().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>()
        }
    };
    children(cell).iter().flat_map(one).collect::<Vec<_>>().join("<br>").replace('|', "\\|")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn markdown(content: Value) -> String {
        to_markdown(&json!({ "type": "doc", "version": 1, "content": content }))
    }

    fn node(kind: &str, content: Value) -> Value {
        json!({ "type": kind, "content": content })
    }

    fn text(text: &str) -> Value {
        json!({ "type": "text", "text": text })
    }

    #[test]
    fn a_color_has_its_name_and_a_grey_says_nothing() {
        let painted = |words: &str, kind: &str, color: &str| {
            let mark = json!({ "type": kind, "attrs": { "color": color } });
            json!({ "type": "text", "text": words, "marks": [mark, { "type": "strong" }] })
        };
        for (kind, color, name) in [
            ("textColor", "#ff5630", "color: red"),
            ("textColor", "#bf2600", "color: red"),
            ("textColor", "#36b37e", "color: green"),
            ("textColor", "#0747a6", "color: blue"),
            ("textColor", "#6554c0", "color: purple"),
            ("textColor", "#ff991f", "color: orange"),
            ("backgroundColor", "#f8e6a0", "background: yellow"),
            ("backgroundColor", "#d3f1a7", "background: green"),
        ] {
            let text = markdown(json!([node("paragraph", json!([painted("Delete this", kind, color)]))]));
            assert_eq!(text, format!("<span style=\"{name}\">**Delete this**</span>"), "{color}");
        }
        for (kind, color) in [("textColor", "#172b4d"), ("textColor", "red"), ("backgroundColor", "#dddee1")] {
            assert_eq!(markdown(json!([node("paragraph", json!([painted("Plain", kind, color)]))])), "**Plain**");
        }
    }

    fn marked(text: &str, marks: &[&str]) -> Value {
        let marks: Vec<Value> = marks.iter().map(|kind| json!({ "type": kind })).collect();
        json!({ "type": "text", "text": text, "marks": marks })
    }

    fn linked(text: &str, url: &str) -> Value {
        json!({ "type": "text", "text": text, "marks": [{ "type": "link", "attrs": { "href": url } }] })
    }

    fn paragraph(content: Value) -> Value {
        node("paragraph", content)
    }

    fn said(words: &str) -> Value {
        paragraph(json!([text(words)]))
    }

    fn item(content: Value) -> Value {
        node("listItem", content)
    }

    #[test]
    fn the_blocks_have_an_empty_line_between_them() {
        let title = json!({ "type": "heading", "attrs": { "level": 2 }, "content": [text("Why")] });
        let empty = paragraph(json!([]));
        assert_eq!(
            markdown(json!([title, said("One"), empty, { "type": "rule" }, said("Two")])),
            "## Why\n\nOne\n\n---\n\nTwo"
        );
        assert_eq!(markdown(json!([])), "");
        assert_eq!(to_markdown(&Value::Null), "");
        assert_eq!(to_markdown(&json!("Plain")), "Plain");
    }

    #[test]
    fn the_signs_of_a_style_touch_the_words() {
        let line = |content: Value| markdown(json!([paragraph(content)]));
        assert_eq!(line(json!([text("a "), marked("bold ", &["strong"]), text("b")])), "a **bold** b");
        assert_eq!(line(json!([marked("a", &["strong"]), marked("b", &["em", "strong"])])), "**a*b***");
        assert_eq!(line(json!([marked("a", &["strong"]), text(" "), marked("b", &["strong"])])), "**a b**");
        assert_eq!(line(json!([marked("no", &["strike"]), marked(" under", &["underline"])])), "~~no~~ under");
        assert_eq!(line(json!([marked("a*b", &["code", "strong"])])), "`a*b`");
        assert_eq!(line(json!([marked("a`b", &["code"]), text(" "), marked("`", &["code"])])), "``a`b`` `` ` ``");
        assert_eq!(line(json!([marked("a", &["strong"]), { "type": "hardBreak" }, text("b")])), "**a**  \nb");
        let small = |words: &str, kind: &str| json!({ "type": "text", "text": words, "marks": [{ "type": "subsup", "attrs": { "type": kind } }] });
        assert_eq!(
            line(json!([text("10"), small("6", "sup"), text(" H"), small("2", "sub")])),
            "10<sup>6</sup> H<sub>2</sub>"
        );
    }

    #[test]
    fn a_code_that_someone_wrote_in_a_paragraph_keeps_its_spaces() {
        let new = json!({ "type": "hardBreak" });
        let yaml = paragraph(json!([text("a:"), new, text("  b: 1"), new, text("  "), text("- c")]));
        assert_eq!(markdown(json!([yaml])), "a:  \n  b: 1  \n  \\- c");
    }

    #[test]
    fn a_link_keeps_its_text_and_its_address() {
        let line = |content: Value| markdown(json!([paragraph(content)]));
        assert_eq!(line(json!([linked("the page", "https://a.test/x")])), "[the page](https://a.test/x)");
        assert_eq!(line(json!([linked("https://a.test/x_y", "https://a.test/x_y")])), "<https://a.test/x_y>");
        assert_eq!(line(json!([linked("a [b]", "https://a.test/(x)")])), "[a \\[b\\]](<https://a.test/(x)>)");
        let card = |attrs: Value| json!({ "type": "inlineCard", "attrs": attrs });
        assert_eq!(line(json!([text("See "), card(json!({ "url": "https://a.test" }))])), "See <https://a.test>");
        let data = json!({ "data": { "url": "https://a.test", "name": "A page" } });
        assert_eq!(line(json!([card(data)])), "[A page](https://a.test)");
    }

    #[test]
    fn the_small_nodes_of_a_line_give_their_text() {
        let nodes = json!([
            { "type": "mention", "attrs": { "id": "712020:wren", "text": "@Wren" } },
            text(" "),
            { "type": "mention", "attrs": { "id": "712020:heron" } },
            text(" "),
            { "type": "emoji", "attrs": { "shortName": ":smile:", "text": "😄" } },
            { "type": "emoji", "attrs": { "shortName": ":ours:" } },
            text(" "),
            { "type": "status", "attrs": { "text": "READY", "color": "green" } },
            text(" "),
            { "type": "date", "attrs": { "timestamp": "1783412430000" } },
            text(" "),
            { "type": "mediaInline", "attrs": { "type": "file", "alt": "a.pdf" } },
        ]);
        assert_eq!(markdown(json!([paragraph(nodes)])), "@Wren @712020:heron 😄:ours: READY 2026-07-07 [image: a.pdf]");
    }

    #[test]
    fn a_list_holds_other_lists_and_more_than_one_paragraph() {
        let inner = node("bulletList", json!([item(json!([said("b")])), item(json!([said("c"), said("d")]))]));
        let list = node("bulletList", json!([item(json!([said("a"), inner])), item(json!([said("e")]))]));
        assert_eq!(markdown(json!([list])), "- a\n  - b\n  - c\n\n    d\n- e");
        let numbers = json!({ "type": "orderedList", "attrs": { "order": 9 }, "content": [
            item(json!([said("nine")])), item(json!([said("ten"), { "type": "codeBlock", "content": [text("x\n\ny")] }])),
        ] });
        assert_eq!(markdown(json!([numbers])), "9. nine\n10. ten\n\n    ```\n    x\n\n    y\n    ```");
    }

    #[test]
    fn a_task_says_if_it_is_done() {
        let task = |state: &str, words: &str| json!({ "type": "taskItem", "attrs": { "state": state, "localId": "1" }, "content": [text(words)] });
        let inner = node("taskList", json!([task("DONE", "c")]));
        let list = node("taskList", json!([task("TODO", "a"), task("DONE", "b"), inner]));
        assert_eq!(markdown(json!([list])), "- [ ] a\n- [x] b\n  - [x] c");
        let decision = json!({ "type": "decisionItem", "attrs": { "state": "DECIDED" }, "content": [text("Go")] });
        assert_eq!(markdown(json!([node("decisionList", json!([decision]))])), "- Go");
    }

    #[test]
    fn a_code_keeps_its_language_and_its_signs() {
        let code = json!({ "type": "codeBlock", "attrs": { "language": "sql" }, "content": [text("a * b\n```\n")] });
        assert_eq!(markdown(json!([code])), "````sql\na * b\n```\n````");
        assert_eq!(markdown(json!([said("a"), { "type": "codeBlock" }, { "type": "paragraph" }])), "a");
    }

    #[test]
    fn a_quote_and_a_panel_have_a_sign_on_each_line() {
        assert_eq!(markdown(json!([node("blockquote", json!([said("a"), said("b")]))])), "> a\n>\n> b");
        let panel =
            |kind: &str| markdown(json!([{ "type": "panel", "attrs": { "panelType": kind }, "content": [said("a")] }]));
        assert_eq!(panel("info"), "> [!NOTE]\n> a");
        assert_eq!(panel("error"), "> [!CAUTION]\n> a");
        assert_eq!(panel("custom"), "> a");
    }

    #[test]
    fn a_table_has_one_line_for_each_row() {
        let cell = |kind: &str, content: Value| json!({ "type": kind, "content": content });
        let titles =
            node("tableRow", json!([cell("tableHeader", json!([said("A")])), cell("tableHeader", json!([said("B")]))]));
        let list = node("bulletList", json!([item(json!([said("x")])), item(json!([said("y")]))]));
        let row = node(
            "tableRow",
            json!([cell("tableCell", json!([said("a|b"), said("c")])), cell("tableCell", json!([list]))]),
        );
        let wide = node(
            "tableRow",
            json!([{ "type": "tableCell", "attrs": { "colspan": 2 }, "content": [
            { "type": "codeBlock", "content": [text("one\ntwo")] },
        ] }]),
        );
        assert_eq!(
            markdown(json!([node("table", json!([titles, row, wide]))])),
            "| A | B |\n| --- | --- |\n| a\\|b<br>c | - x<br>- y |\n| `one`<br>`two` |  |"
        );
        assert_eq!(
            markdown(json!([node("table", json!([row]))])),
            "|  |  |\n| --- | --- |\n| a\\|b<br>c | - x<br>- y |"
        );
        assert_eq!(markdown(json!([node("table", json!([]))])), "");
        let code = node("tableCell", json!([{ "type": "codeBlock", "content": [text("select `a`\n\n  from b\n")] }]));
        let inner = node(
            "bulletList",
            json!([item(json!([said("x"), node("bulletList", json!([item(json!([said("y")]))]))]))]),
        );
        let row = node("tableRow", json!([code, node("tableCell", json!([inner]))]));
        assert_eq!(
            markdown(json!([node("table", json!([row]))])),
            "|  |  |\n| --- | --- |\n| `` select `a` ``<br><br>`  from b` | - x<br>  - y |"
        );
    }

    #[test]
    fn a_cell_that_covers_several_rows_keeps_the_next_ones_in_their_column() {
        let cell = |words: &str, attrs: Value| json!({ "type": "tableCell", "attrs": attrs, "content": [said(words)] });
        let one = |words: &str| cell(words, json!({}));
        let title = |words: &str| json!({ "type": "tableHeader", "content": [said(words)] });
        let row = |cells: Value| node("tableRow", cells);
        let table = node(
            "table",
            json!([
                row(json!([title("Country"), title("Case"), title("Result"), title("Who")])),
                row(json!([
                    cell("France", json!({ "rowspan": 3 })),
                    one("a"),
                    one("1"),
                    cell("Wren", json!({ "rowspan": 2 }))
                ])),
                row(json!([cell("b", json!({ "colspan": 2 }))])),
                row(json!([one("c"), one("3"), one("Heron")])),
                row(json!([one("Spain"), one("d"), one("4"), one("Sorrel")])),
            ]),
        );
        let expected = [
            "| Country | Case | Result | Who |",
            "| --- | --- | --- | --- |",
            "| France | a | 1 | Wren |",
            "| France | b |  | Wren |",
            "| France | c | 3 | Heron |",
            "| Spain | d | 4 | Sorrel |",
        ];
        assert_eq!(markdown(json!([table])), expected.join("\n"));
    }

    #[test]
    fn the_images_and_the_folds_keep_their_names() {
        let media = |attrs: Value| node("mediaSingle", json!([{ "type": "media", "attrs": attrs }]));
        assert_eq!(
            markdown(json!([media(json!({ "type": "file", "id": "1", "alt": "error.png" }))])),
            "[image: error.png]"
        );
        assert_eq!(markdown(json!([media(json!({ "type": "file", "id": "1" }))])), "[image]");
        let outside = json!({ "type": "external", "url": "https://a.test/b/c.png?x=1" });
        assert_eq!(markdown(json!([media(outside)])), "[image: c.png](https://a.test/b/c.png?x=1)");
        let named = json!({ "type": "external", "alt": "the [new] cart", "url": "https://a.test/(1)" });
        assert_eq!(markdown(json!([media(named)])), "[image: the new cart](<https://a.test/(1)>)");
        let opens = json!([{ "type": "link", "attrs": { "href": "https://a.test/page" } }]);
        let linked = json!([{ "type": "media", "attrs": { "type": "file", "alt": "map.png" }, "marks": opens }]);
        assert_eq!(markdown(json!([node("mediaSingle", linked)])), "[image: map.png] to <https://a.test/page>");
        let inside = json!({ "type": "external", "url": "data:image/png;base64,iVBORw0KGgo/AAA" });
        assert_eq!(markdown(json!([media(inside)])), "[image]");
        let fold = json!({ "type": "expand", "attrs": { "title": "Log" }, "content": [said("a")] });
        assert_eq!(markdown(json!([fold])), "**Log**\n\na");
        assert_eq!(
            markdown(json!([{ "type": "blockCard", "attrs": { "url": "https://a.test" } }])),
            "<https://a.test>"
        );
    }

    #[test]
    fn an_unknown_node_keeps_its_text() {
        let columns = node(
            "layoutSection",
            json!([node("layoutColumn", json!([said("a")])), node("future", json!([said("b")]))]),
        );
        assert_eq!(markdown(json!([columns])), "a\n\nb");
        let strange = json!([
            { "type": "extension", "attrs": { "extensionKey": "toc", "text": "Contents" } },
            { "type": "futureBlock", "attrs": { "text": "c" }, "content": [] },
            { "type": "futureWord", "text": "d" },
            { "no": "type" },
            7,
            null,
        ]);
        assert_eq!(markdown(strange), "Contents\n\nc\n\nd");
        let empty = json!([
            { "type": "extension", "attrs": { "extensionKey": "chart" } },
            { "type": "blockCard", "attrs": { "datasource": { "id": "1" } } },
            paragraph(json!([text("See "), { "type": "inlineExtension", "attrs": { "extensionKey": "total" } }])),
            node("layoutSection", json!([node("layoutColumn", json!([]))])),
        ]);
        let says = "[extension chart: only in the tracker]\n\n[blockCard: only in the tracker]\n\n\
                    See [inlineExtension total: only in the tracker]";
        assert_eq!(markdown(empty), says, "a part without a text never goes away in silence");
        assert_eq!(to_markdown(&json!({ "type": "doc", "content": "text" })), "");
    }

    #[test]
    fn a_plain_text_never_becomes_a_sign() {
        for (words, expected) in [
            ("snake_case and 2 * 3", "snake_case and 2 * 3"),
            ("_all_ *b* `c`", "\\_all\\_ \\*b\\* \\`c\\`"),
            ("List<String> a < b", "List\\<String> a < b"),
            ("[a](b) [c]", "\\[a](b) [c]"),
            ("[WARN]: disk full", "\\[WARN]: disk full"),
            ("# no title", "\\# no title"),
            ("#12 is a number", "#12 is a number"),
            ("- no list", "\\- no list"),
            ("-1 degree", "-1 degree"),
            ("12. no list", "12\\. no list"),
            ("1.5 seconds", "1.5 seconds"),
            ("> no quote", "\\> no quote"),
            ("C:\\temp \\*", "C:\\temp \\\\\\*"),
            ("&nbsp; a & b", "\\&nbsp; a & b"),
            ("~~a~~ ~10", "\\~\\~a\\~\\~ ~10"),
            ("* no list\n*", "\\* no list\n\\*"),
            ("a\n    b\n- c", "a\n    b\n\\- c"),
            ("a\n  - b\n  1. c", "a\n  \\- b\n  1\\. c"),
        ] {
            assert_eq!(markdown(json!([said(words)])), expected, "{words}");
        }
    }
}
