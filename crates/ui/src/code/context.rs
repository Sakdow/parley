//! Whether a place of the editor is in code, in a string or in a comment. The editor asks it at each Enter, bracket and
//! quote. It parses only the lines around the place, so a file of 20 000 lines costs as little as a short one.

use gpui_kit::{
    App, SharedString,
    base::input::language_config::LanguageConfig,
    component::{
        highlighter::LanguageRegistry,
        input::{
            AutoClosingPair, BracketPair, IndentationRules, LanguageProvider, Rope, RopeExt as _, SyntaxContext,
            SyntaxContextProvider, set_language_provider,
        },
    },
};
use regex::Regex;
use ropey::extra::esoterica::ropes_are_instances;
use std::{cell::RefCell, ops::Range, rc::Rc, sync::LazyLock};
use tree_sitter::{Node, Parser, Tree};

/// The lines that the parse reads before the place. A string or a comment that opens farther up reads as code.
const BEFORE: usize = 300;
/// The lines that the parse reads after the place, so the node around the place is whole.
const AFTER: usize = 60;

/// Gives the editors this answer in place of a parse of the whole file. Call it after `gpui_kit::init`.
pub(crate) fn install(cx: &mut App) {
    set_language_provider(Rc::new(Languages), cx);
}

struct Languages;

impl LanguageProvider for Languages {
    fn language_name(&self, name: &str) -> SharedString {
        let known = LanguageRegistry::singleton().language(name).map(|config| config.name);
        known.unwrap_or_else(|| name.to_lowercase().into())
    }

    fn config(&self, name: &str) -> Rc<LanguageConfig> {
        Rc::new(editing(name))
    }

    fn syntax_context_provider(&self, name: &str) -> Option<Rc<dyn SyntaxContextProvider>> {
        let language = LanguageRegistry::singleton().language(name)?.language?;
        let mut parser = Parser::new();
        parser.set_language(&language).ok()?;
        Some(Rc::new(Near { parser: RefCell::new(parser), last: RefCell::new(None) }))
    }
}

/// The brackets and the pairs of a language. Plain text has none, only Python opens a block with a colon.
fn editing(language: &str) -> LanguageConfig {
    static PYTHON: LazyLock<Option<IndentationRules>> = LazyLock::new(|| {
        let more = Regex::new(r"[\{\(\[:]\s*$").ok()?;
        let less = Regex::new(r"^\s*[\}\)\]]").ok()?;
        Some(IndentationRules::new(more, less))
    });
    let outside = [SyntaxContext::String, SyntaxContext::Comment];
    match language {
        "text" => LanguageConfig::default().brackets([]).auto_closing_pairs([]),
        "json" => LanguageConfig::default()
            .brackets([BracketPair::new("{", "}"), BracketPair::new("[", "]")])
            .auto_closing_pairs(
                [("{", "}"), ("[", "]"), ("\"", "\"")]
                    .map(|(open, close)| AutoClosingPair::new(open, close).not_in(outside)),
            ),
        "python" => match PYTHON.clone() {
            Some(rules) => LanguageConfig::default().indentation_rules(rules),
            None => LanguageConfig::default(),
        },
        _ => LanguageConfig::default(),
    }
}

struct Near {
    parser: RefCell<Parser>,
    /// The last text, the bytes that its tree covers, and the tree. Each key in a row asks for the same text.
    last: RefCell<Option<(Rope, Range<usize>, Tree)>>,
}

impl SyntaxContextProvider for Near {
    fn context_at(&self, text: &Rope, offset: usize) -> SyntaxContext {
        let offset = offset.min(text.len());
        let mut last = self.last.borrow_mut();
        let reuse = last.as_mut().is_some_and(|(seen, bytes, _)| {
            bytes.contains(&offset) && (ropes_are_instances(seen, text) || same_text(seen, text))
        });
        if !reuse {
            let row = text.offset_to_point(offset).row;
            let first = row.saturating_sub(BEFORE);
            let end = (row + AFTER).min(text.lines_len().saturating_sub(1));
            let bytes = text.line_start_offset(first)..text.line_end_offset(end);
            let source = text.slice(bytes.clone()).to_string();
            let Some(tree) = self.parser.borrow_mut().parse(&source, None) else { return SyntaxContext::Code };
            *last = Some((text.clone(), bytes, tree));
        }
        let Some((_, bytes, tree)) = last.as_ref() else { return SyntaxContext::Code };
        let at = offset - bytes.start;
        let source = |byte: usize| text.get_byte(bytes.start + byte);
        classify_at(tree.root_node(), at, source)
    }
}

/// Reads both texts whole, so the next question about this text compares only its instance. The search for the pair of a
/// bracket asks about each bracket on its way.
fn same_text(seen: &mut Rope, text: &Rope) -> bool {
    let same = seen.len() == text.len() && *seen == *text;
    if same {
        *seen = text.clone();
    }
    same
}

/// The context of the innermost string or comment around a byte. A string starts after its first quote.
fn classify_at(root: Node, at: usize, byte: impl Fn(usize) -> Option<u8>) -> SyntaxContext {
    let found = root.descendant_for_byte_range(at, at);
    let found = found.or_else(|| at.checked_sub(1).and_then(|before| root.descendant_for_byte_range(before, before)));
    let mut current = found;
    while let Some(node) = current {
        if let Some(context) = node.is_named().then(|| kind(node.kind())).flatten() {
            let opens = matches!(
                node.kind(),
                "string" | "string_literal" | "raw_string_literal" | "template_string" | "string_start"
            );
            if context == SyntaxContext::String && at == node.start_byte() && opens {
                return SyntaxContext::Code;
            }
            return context;
        }
        current = node.parent();
    }
    // At the end of a line comment, a zero-width query can find the parent. A letter there still goes into the comment.
    if at > 0 && !matches!(byte(at - 1), Some(b'\n' | b'\r')) {
        let opens_line = |start: usize| match byte(start) {
            Some(b'#') => true,
            Some(b'/') => byte(start + 1) == Some(b'/'),
            _ => false,
        };
        let mut previous = root.descendant_for_byte_range(at - 1, at);
        while let Some(node) = previous {
            let line = node.kind() == "line_comment" || (node.kind() == "comment" && opens_line(node.start_byte()));
            if node.end_byte() == at && kind(node.kind()) == Some(SyntaxContext::Comment) && line {
                return SyntaxContext::Comment;
            }
            previous = node.parent();
        }
    }
    SyntaxContext::Code
}

fn kind(name: &str) -> Option<SyntaxContext> {
    let name = name.to_lowercase();
    if name == "interpolation" || name == "template_substitution" {
        Some(SyntaxContext::Code)
    } else if name.contains("comment") {
        Some(SyntaxContext::Comment)
    } else if name.contains("string") {
        Some(SyntaxContext::String)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(language: &str, text: &str, at: &str) -> SyntaxContext {
        let provider = Languages.syntax_context_provider(language).expect("a grammar");
        let offset = text.find(at).expect("the mark") + at.len();
        provider.context_at(&Rope::from(text), offset)
    }

    #[test]
    fn a_place_is_in_code_a_string_or_a_comment() {
        let text = "const a = \"in a string\";\n// a note\nlet b = 1;\n";
        assert_eq!(context("typescript", text, "\"in a"), SyntaxContext::String);
        assert_eq!(context("typescript", text, "a note"), SyntaxContext::Comment);
        assert_eq!(context("typescript", text, "let b"), SyntaxContext::Code);
    }

    #[test]
    fn a_long_file_reads_only_the_lines_around_the_place() {
        let mut text: String = (0..20_000).map(|line| format!("const value{line} = {line};\n")).collect();
        text.push_str("const last = \"in a string\";\n");
        let provider = Languages.syntax_context_provider("typescript").expect("a grammar");
        let offset = text.find("in a string").expect("the mark");
        let start = std::time::Instant::now();
        let found = provider.context_at(&Rope::from(text.as_str()), offset);
        assert_eq!(found, SyntaxContext::String);
        assert!(start.elapsed() < std::time::Duration::from_millis(50), "{:?}", start.elapsed());
    }

    #[test]
    fn a_text_that_was_read_is_known_by_its_instance() {
        let (mut seen, text) = (Rope::from("let a = 1;"), Rope::from("let a = 1;"));
        assert!(!ropes_are_instances(&seen, &text));
        assert!(same_text(&mut seen, &text));
        assert!(ropes_are_instances(&seen, &text));
        assert!(!same_text(&mut seen, &Rope::from("let b = 1;")));
    }
}
