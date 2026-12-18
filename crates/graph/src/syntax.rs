use crate::part::Lang;
use regex::Regex;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::LazyLock;
use tree_sitter::{Language, Node, Parser, Point, Range, Tree};

/// A larger file is generated, and one parse of it would hold a whole map back.
const MAX_PARSE_BYTES: usize = 1_000_000;

thread_local! {
    static PARSERS: RefCell<HashMap<Lang, Parser>> = RefCell::default();
}

pub fn parse(lang: Lang, text: &str) -> Option<Tree> {
    if text.len() > MAX_PARSE_BYTES {
        return None;
    }
    let (grammar, ranges) = if lang == Lang::Vue { vue_scripts(text) } else { (lang, Vec::new()) };
    if lang == Lang::Vue && ranges.is_empty() {
        return None;
    }
    PARSERS.with_borrow_mut(|parsers| {
        let parser = match parsers.entry(grammar) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let mut parser = Parser::new();
                parser.set_language(&language(grammar)).ok()?;
                entry.insert(parser)
            }
        };
        parser.set_included_ranges(&ranges).ok()?;
        parser.parse(text, None)
    })
}

fn language(lang: Lang) -> Language {
    match lang {
        Lang::TypeScript | Lang::Vue => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        Lang::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        Lang::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        Lang::Python => tree_sitter_python::LANGUAGE.into(),
        Lang::Go => tree_sitter_go::LANGUAGE.into(),
    }
}

static SCRIPT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?is)<script\b([^>]*)>(.*?)</script\s*>").ok());

fn vue_scripts(text: &str) -> (Lang, Vec<Range>) {
    let mut grammar = Lang::TypeScript;
    let mut ranges = Vec::new();
    for block in SCRIPT.iter().flat_map(|script| script.captures_iter(text)) {
        if block.get(1).is_some_and(|tag| tag.as_str().contains("sx")) {
            grammar = Lang::Tsx;
        }
        if let Some(body) = block.get(2) {
            ranges.push(Range {
                start_byte: body.start(),
                end_byte: body.end(),
                start_point: point(text, body.start()),
                end_point: point(text, body.end()),
            });
        }
    }
    (grammar, ranges)
}

fn point(text: &str, at: usize) -> Point {
    let before = &text[..at];
    let column = before.rfind('\n').map_or(at, |line| at - line - 1);
    Point::new(before.matches('\n').count(), column)
}

/// Visits a node and its children in the order of the text. The children stay out if `visit` returns `false`.
pub fn walk<'t>(root: Node<'t>, mut visit: impl FnMut(Node<'t>) -> bool) {
    let mut cursor = root.walk();
    loop {
        if visit(cursor.node()) && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

pub fn children<'t>(node: Node<'t>) -> impl Iterator<Item = Node<'t>> {
    let mut cursor = node.walk();
    let mut more = cursor.goto_first_child();
    std::iter::from_fn(move || {
        while more {
            let child = cursor.node();
            more = cursor.goto_next_sibling();
            if child.is_named() {
                return Some(child);
            }
        }
        None
    })
}

pub fn slice<'a>(node: Node, text: &'a str) -> &'a str {
    text.get(node.byte_range()).unwrap_or_default()
}

pub fn field<'a>(node: Node, name: &str, text: &'a str) -> Option<&'a str> {
    node.child_by_field_name(name).map(|child| slice(child, text))
}

/// The line of a node, from 1.
pub fn line(node: Node) -> u32 {
    node.start_position().row as u32 + 1
}

/// The content of a literal without its quotes. `None` if a part of it is computed.
pub fn literal<'a>(node: Node, text: &'a str) -> Option<&'a str> {
    let raw = slice(node, text);
    match node.kind() {
        "string" | "template_string" | "interpreted_string_literal" | "raw_string_literal" => {}
        _ => return None,
    }
    if children(node).any(|child| matches!(child.kind(), "template_substitution" | "interpolation")) {
        return None;
    }
    let raw = raw.trim_start_matches(|letter: char| letter.is_ascii_alphabetic());
    ["\"\"\"", "'''", "\"", "'", "`"].iter().find_map(|quote| raw.strip_prefix(quote)?.strip_suffix(quote))
}

/// The source of a literal with spaces in the place of its quotes, so offsets and lines stay right.
pub fn unquoted(node: Node, text: &str) -> String {
    let start = node.start_byte();
    let raw = slice(node, text).as_bytes();
    let mut kept: Vec<u8> = raw.iter().map(|byte| if *byte == b'\n' { b'\n' } else { b' ' }).collect();
    let mut keep = |from: usize, to: usize| {
        if from < to && to <= raw.len() {
            kept[from..to].copy_from_slice(&raw[from..to]);
        }
    };
    if node.kind() == "concatenated_string" {
        children(node).filter(|part| part.kind() == "string").for_each(|part| {
            let (from, to) = content(part);
            keep(from - start, to - start);
        });
    } else {
        let (from, to) = content(node);
        keep(from - start, to - start);
    }
    String::from_utf8(kept).unwrap_or_default()
}

fn content(node: Node) -> (usize, usize) {
    let last = node.child_count().saturating_sub(1);
    match (node.child(0), node.child(last as _)) {
        (Some(open), Some(close)) if open.kind() == "string_start" && close.kind() == "string_end" => {
            (open.end_byte(), close.start_byte())
        }
        _ => (node.start_byte() + 1, node.end_byte().saturating_sub(1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(lang: Lang, text: &str, kind: &str, check: impl Fn(Node)) {
        let tree = parse(lang, text).unwrap();
        let mut found = false;
        walk(tree.root_node(), |node| {
            if node.kind() == kind && !found {
                found = true;
                check(node);
            }
            true
        });
        assert!(found, "no {kind} in {text}");
    }

    #[test]
    fn reads_literals_without_quotes() {
        first(Lang::Python, "x = rb'''a b'''", "string", |node| {
            assert_eq!(literal(node, "x = rb'''a b'''"), Some("a b"));
        });
        first(Lang::Python, "x = f'a {b}'", "string", |node| assert_eq!(literal(node, "x = f'a {b}'"), None));
        first(Lang::TypeScript, "x = `a`", "template_string", |node| assert_eq!(literal(node, "x = `a`"), Some("a")));
        first(Lang::Go, "package a\nvar x = \"b\"", "interpreted_string_literal", |node| {
            assert_eq!(literal(node, "package a\nvar x = \"b\""), Some("b"));
        });
    }

    #[test]
    fn joins_python_strings_and_keeps_the_lines() {
        let text = "x = ('one '\n     'two')";
        first(Lang::Python, text, "concatenated_string", |node| {
            assert_eq!(unquoted(node, text), " one  \n      two ");
        });
    }

    #[test]
    fn a_vue_file_keeps_its_line_numbers() {
        let text = "<template>\n  <p>é</p>\n</template>\n<script setup lang=\"ts\">\nimport a from './a'\n</script>\n";
        first(Lang::Vue, text, "import_statement", |node| assert_eq!(line(node), 5));
        assert!(parse(Lang::Vue, "<template></template>").is_none());
    }

    #[test]
    fn a_normal_file_parses_after_a_vue_file_on_the_same_thread() {
        assert!(parse(Lang::Vue, "<script>\nlet a = 1\n</script>").is_some());
        first(Lang::TypeScript, "import a from './a'", "import_statement", |node| assert_eq!(line(node), 1));
    }
}
