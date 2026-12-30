//! The functions that a file declares, and what each line of it calls.

mod go;
mod node;
mod python;

use crate::part::Lang;
use crate::syntax::{children, line, slice};
use tree_sitter::Node;

/// A function in another one has its own place from this number of lines.
const NESTED: u32 = 4;
const MAX_ABOUT: usize = 160;

#[derive(Debug, Default)]
pub struct Code {
    pub items: Vec<Item>,
    pub calls: Vec<Call>,
    pub names: Vec<Alias>,
    /// The first and the last line of the statements of the file that are in no function and that do something.
    pub loose: Vec<(u32, u32)>,
    /// The first sentence of the comment of the file.
    pub about: String,
}

/// A function or a method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    /// The class or the type of a method.
    pub owner: Option<String>,
    /// The first line with the decorators.
    pub first: u32,
    /// The line of the name.
    pub line: u32,
    pub last: u32,
    pub about: String,
    pub is_default: bool,
}

/// A function that a line calls or gives to another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    /// The last word before the name: `store` in `this.store.load()`.
    pub object: Option<String>,
    pub name: String,
    pub line: u32,
}

/// A name that an import brings in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alias {
    pub local: String,
    /// The name in the other file. `None` for the whole module.
    pub real: Option<String>,
    pub spec: String,
}

/// The name of an export without a name.
pub const DEFAULT: &str = "default";

pub fn read_tree(lang: Lang, root: Node, text: &str) -> Code {
    let mut code = Code::default();
    match lang {
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript | Lang::Vue => node::read(root, text, &mut code),
        Lang::Python => python::read(root, text, &mut code),
        Lang::Go => go::read(root, text, &mut code),
    }
    code
}

impl Item {
    /// The name on the map. A method has its class.
    pub fn label(&self) -> String {
        match &self.owner {
            Some(owner) => format!("{owner}.{}", self.name),
            None => self.name.clone(),
        }
    }
}

impl Code {
    /// The smallest function that holds a line.
    pub fn at(&self, line: u32) -> Option<usize> {
        let holds = |item: &Item| (item.first..=item.last).contains(&line);
        let found = self.items.iter().enumerate().filter(|(_, item)| holds(item));
        found.min_by_key(|(_, item)| item.last - item.first).map(|(at, _)| at)
    }

    pub fn is_loose(&self, line: u32) -> bool {
        self.loose.iter().any(|(first, last)| (*first..=*last).contains(&line)) && self.at(line).is_none()
    }

    fn add(&mut self, node: Node, name: &str, owner: Option<String>, about: String, line: u32) {
        let (first, last) = lines(node);
        let is_nested = self.items.iter().any(|item| (item.first..=item.last).contains(&first) && item.last >= last);
        if name.is_empty() || (is_nested && last - first + 1 < NESTED) {
            return;
        }
        self.items.push(Item { name: name.into(), owner, first, line, last, about, is_default: false });
    }

    fn call(&mut self, object: Option<&str>, name: &str, line: u32) {
        let object = object.and_then(last_word).map(str::to_string);
        self.calls.push(Call { object, name: name.into(), line });
    }
}

fn lines(node: Node) -> (u32, u32) {
    (line(node), node.end_position().row as u32 + 1)
}

/// `store` in `this.store`, `store()` or `self.stores[0]`.
fn last_word(text: &str) -> Option<&str> {
    let is_word = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
    let text = text.trim_end_matches(|letter: char| !is_word(letter));
    let start = text
        .rfind(|letter: char| !is_word(letter))
        .map_or(0, |at| at + text[at..].chars().next().map_or(1, char::len_utf8));
    text.get(start..).filter(|word| !word.is_empty())
}

/// The first sentence of a comment, without its marks.
fn first_sentence(comment: &str) -> String {
    let mut text = String::new();
    for line in comment.lines() {
        let line = line.trim().trim_start_matches(['/', '*', '#', '!']).trim_end_matches("*/").trim();
        if line.starts_with('@') || (line.is_empty() && !text.is_empty()) {
            break;
        }
        if !line.is_empty() {
            text = if text.is_empty() { line.into() } else { format!("{text} {line}") };
        }
    }
    let text = text.trim_matches(|letter: char| letter.is_whitespace() || matches!(letter, '"' | '\''));
    let end = text.match_indices(". ").map(|(at, _)| at + 1).next().unwrap_or(text.len());
    let text = &text[..end];
    if is_tool_mark(text) {
        return String::new();
    }
    match text.char_indices().nth(MAX_ABOUT) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.into(),
    }
}

/// A comment for a tool says nothing about the code.
fn is_tool_mark(text: &str) -> bool {
    const MARKS: &[&str] = &[
        "eslint",
        "prettier",
        "@ts-",
        "ts-",
        "noqa",
        "type:",
        "pylint",
        "go:",
        "nolint",
        "istanbul",
        "-*-",
        "Copyright",
        "SPDX",
    ];
    MARKS.iter().any(|mark| text.starts_with(mark))
}

/// The comments that end on the line before a node.
fn comment_over(node: Node, text: &str) -> String {
    let mut first = node.start_position().row;
    let mut found = Vec::new();
    // In Python the comment over the first statement of a block stands before the block.
    let block = node.parent().filter(|block| block.start_byte() == node.start_byte() && block.kind() == "block");
    let mut next = block.unwrap_or(node).prev_sibling();
    while let Some(comment) = next.filter(|one| one.kind() == "comment" && one.end_position().row + 1 == first) {
        // A comment at the end of a line of code is about this line.
        let is_alone = comment.prev_sibling().is_none_or(|one| one.end_position().row < comment.start_position().row);
        if !is_alone {
            break;
        }
        found.push(slice(comment, text));
        first = comment.start_position().row;
        next = comment.prev_sibling();
    }
    found.reverse();
    first_sentence(&found.join("\n"))
}

/// The comment at the top of a file. A line without text separates it from the first statement.
fn comment_of_file(root: Node, text: &str) -> String {
    let comments: Vec<_> = children(root).take_while(|node| node.kind() == "comment").collect();
    let (Some(first), Some(last)) = (comments.first(), comments.last()) else { return String::new() };
    let is_far = last.next_named_sibling().is_none_or(|next| next.start_position().row > last.end_position().row + 1);
    let is_import = last.next_named_sibling().is_some_and(|next| next.kind().contains("import"));
    if !is_far && !is_import {
        return String::new();
    }
    first_sentence(text.get(first.start_byte()..last.end_byte()).unwrap_or_default())
}

#[cfg(test)]
mod testing {
    use super::*;
    use crate::syntax::parse;

    pub fn code(lang: Lang, text: &str) -> Code {
        read_tree(lang, parse(lang, text).expect("the text parses").root_node(), text)
    }

    /// `Store.load 3-9 what it does`
    pub fn items(code: &Code) -> Vec<String> {
        let said = |item: &Item| format!("{} {}-{} {}", item.label(), item.first, item.last, item.about);
        code.items.iter().map(|item| said(item).trim_end().to_string()).collect()
    }

    /// `store.load 4`
    pub fn calls(code: &Code) -> Vec<String> {
        let said = |call: &Call| match &call.object {
            Some(object) => format!("{object}.{} {}", call.name, call.line),
            None => format!("{} {}", call.name, call.line),
        };
        code.calls.iter().map(said).collect()
    }

    /// `load = fetch of ./api`
    pub fn names(code: &Code) -> Vec<String> {
        let said = |name: &Alias| format!("{} = {} of {}", name.local, name.real.as_deref().unwrap_or("*"), name.spec);
        code.names.iter().map(said).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_object_of_a_call_is_its_last_word() {
        assert_eq!(last_word("this.store"), Some("store"));
        assert_eq!(last_word("open(path)"), Some("path"));
        assert_eq!(last_word("é.stores[0]"), Some("0"));
        assert_eq!(last_word("()"), None);
    }

    #[test]
    fn a_comment_gives_its_first_sentence() {
        assert_eq!(first_sentence("/**\n * Reads a page. It can fail.\n * @param id\n */"), "Reads a page.");
        assert_eq!(first_sentence("// Reads\n// a page"), "Reads a page");
        assert_eq!(first_sentence("\"\"\"Cuts a text.\n\n    More.\n    \"\"\""), "Cuts a text.");
        assert_eq!(first_sentence("// eslint-disable-next-line"), "");
        assert_eq!(first_sentence(&format!("// {}", "a".repeat(400))).chars().count(), MAX_ABOUT + 1);
    }
}
