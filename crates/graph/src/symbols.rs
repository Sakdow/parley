//! The names that a file declares: its functions, its types, its values, or the titles of a document.

use crate::Source;
use crate::part::{by_extension_of, by_name};
use crate::path::extension;
use crate::syntax::{children, field, line, parse};
use aho_corasick::AhoCorasick;
use protocol::{Symbol, SymbolKind};
use rayon::prelude::*;
use std::cmp::Reverse;
use tree_sitter::Node;

/// The names of one file, in the order of its lines. Empty for a language without a parser.
#[tracing::instrument(skip_all)]
pub fn symbols(path: &str, text: &str) -> Vec<Symbol> {
    if matches!(extension(path).to_ascii_lowercase().as_str(), "md" | "mdx" | "markdown") {
        return titles(path, text);
    }
    let Some(tree) = by_extension_of(path).and_then(|lang| parse(lang, text)) else { return Vec::new() };
    let mut names = Names { path, text, found: Vec::new() };
    children(tree.root_node()).for_each(|node| names.read(node, 0));
    names.found
}

/// The names that hold a text, the nearest first. It parses only the files with this text. `stop` ends the search.
#[tracing::instrument(skip_all)]
pub fn find_symbols(source: &dyn Source, text: &str, limit: usize, stop: &(dyn Fn() -> bool + Sync)) -> Vec<Symbol> {
    let wanted = text.to_lowercase();
    let Ok(finder) = AhoCorasick::builder().ascii_case_insensitive(true).build([text]) else { return Vec::new() };
    let files: Vec<String> = source.files().into_iter().filter(|path| by_name(path).is_some()).collect();
    let mut found: Vec<Symbol> = files
        .par_iter()
        .filter(|_| !stop())
        .filter_map(|path| Some((path, source.read(path)?)))
        .filter(|(_, text)| finder.is_match(&**text))
        .flat_map_iter(|(path, text)| symbols(path, &text))
        .filter(|symbol| symbol.name.to_lowercase().contains(&wanted))
        .collect();
    let nearness = |name: &str| {
        let name = name.to_lowercase();
        (Reverse(name == wanted), Reverse(name.starts_with(&wanted)), name.len())
    };
    found.sort_by(|a, b| {
        (nearness(&a.name), &a.name, &a.path, a.line).cmp(&(nearness(&b.name), &b.name, &b.path, b.line))
    });
    found.truncate(limit);
    found
}

struct Names<'a> {
    path: &'a str,
    text: &'a str,
    found: Vec<Symbol>,
}

impl Names<'_> {
    fn add(&mut self, node: Node, kind: SymbolKind, depth: u8) {
        let Some(name) = field(node, "name", self.text).filter(|name| !name.is_empty() && *name != "constructor")
        else {
            return;
        };
        let at = node.child_by_field_name("name").map_or_else(|| line(node), line);
        self.found.push(Symbol { path: self.path.into(), name: name.into(), kind, line: at, depth });
    }

    fn read(&mut self, node: Node, depth: u8) {
        match node.kind() {
            "export_statement"
            | "ambient_declaration"
            | "decorated_definition"
            | "type_declaration"
            | "const_declaration"
            | "var_declaration"
            | "var_spec_list"
            | "lexical_declaration"
            | "variable_declaration" => children(node).for_each(|child| self.read(child, depth)),
            "function_declaration"
            | "generator_function_declaration"
            | "function_signature"
            | "function_definition"
            | "method_declaration"
            | "method_definition" => self.add(node, SymbolKind::Function, depth),
            "class_declaration" | "abstract_class_declaration" | "class_definition" => {
                self.add(node, SymbolKind::Type, depth);
                if let Some(body) = node.child_by_field_name("body") {
                    children(body).for_each(|child| self.read(child, depth + 1));
                }
            }
            "interface_declaration" | "type_alias_declaration" | "enum_declaration" | "type_spec" | "type_alias" => {
                self.add(node, SymbolKind::Type, depth);
            }
            // A destructured value has a pattern in place of a name.
            "variable_declarator" if name_of(node, "name").is_some_and(|name| name.kind() == "identifier") => {
                let kind = if gives_function(node) { SymbolKind::Function } else { SymbolKind::Value };
                self.add(node, kind, depth);
            }
            "public_field_definition" | "field_definition" if gives_function(node) => {
                self.add(node, SymbolKind::Function, depth);
            }
            "const_spec" | "var_spec" => self.add(node, SymbolKind::Value, depth),
            "expression_statement" if depth == 0 => self.assigned(node),
            _ => {}
        }
    }

    /// `LIMIT = 20` at the top of a Python file.
    fn assigned(&mut self, statement: Node) {
        let Some(left) = children(statement)
            .find(|node| node.kind() == "assignment")
            .and_then(|node| name_of(node, "left"))
            .filter(|left| left.kind() == "identifier")
        else {
            return;
        };
        let name = self.text.get(left.byte_range()).unwrap_or_default().to_string();
        self.found.push(Symbol { path: self.path.into(), name, kind: SymbolKind::Value, line: line(left), depth: 0 });
    }
}

fn name_of<'t>(node: Node<'t>, name: &str) -> Option<Node<'t>> {
    node.child_by_field_name(name)
}

fn gives_function(node: Node) -> bool {
    name_of(node, "value")
        .is_some_and(|value| matches!(value.kind(), "arrow_function" | "function_expression" | "generator_function"))
}

/// The titles of a Markdown text. A `#` in a block of code or in the front matter is not one.
fn titles(path: &str, text: &str) -> Vec<Symbol> {
    let mut found = Vec::new();
    let mut fence: Option<&str> = None;
    let mut in_front = text.lines().next().is_some_and(|line| line.trim_end() == "---");
    for (at, line) in text.lines().enumerate().skip(usize::from(in_front)) {
        if in_front {
            in_front = line.trim_end() != "---";
            continue;
        }
        let mark = ["```", "~~~"].into_iter().find(|mark| line.trim_start().starts_with(mark));
        match (fence, mark) {
            (Some(open), Some(mark)) if open == mark => fence = None,
            (None, Some(mark)) => fence = Some(mark),
            _ => {}
        }
        let depth = line.len() - line.trim_start_matches('#').len();
        let rest = &line[depth..];
        if fence.is_some() || mark.is_some() || !(1..=6).contains(&depth) || !rest.starts_with(' ') {
            continue;
        }
        let name: String = rest.trim().trim_end_matches('#').trim().replace(['`', '*'], "");
        if !name.is_empty() {
            let (line, depth) = (at as u32 + 1, depth as u8 - 1);
            found.push(Symbol { path: path.into(), name, kind: SymbolKind::Title, line, depth });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Memory;

    /// `  load Function 3`, with two spaces for each level.
    fn said(symbols: &[Symbol]) -> Vec<String> {
        let one = |s: &Symbol| format!("{}{} {:?} {}", "  ".repeat(s.depth.into()), s.name, s.kind, s.line);
        symbols.iter().map(one).collect()
    }

    #[test]
    fn a_typescript_file_gives_its_functions_and_its_types() {
        let text = "import { a } from './a'\nexport interface Row {\n  id: string\n}\nexport const LIMIT = 20\n\
                    export const read = async (id: string) => id\nconst { b, c } = a\nexport class Store {\n  \
                    constructor() {}\n  @cached()\n  load(id: string) {\n    const inner = 1\n  }\n  save = () => 1\n}\n\
                    export default function () {}\ntype Id = string\n";
        assert_eq!(
            said(&symbols("src/store.ts", text)),
            [
                "Row Type 2",
                "LIMIT Value 5",
                "read Function 6",
                "Store Type 8",
                "  load Function 11",
                "  save Function 14",
                "Id Type 17"
            ]
        );
    }

    #[test]
    fn python_and_go_give_their_names_too() {
        let python =
            "LIMIT = 20\n\n@cached\ndef load(id):\n    x = 1\n\nclass Store:\n    def save(self):\n        pass\n";
        assert_eq!(
            said(&symbols("a.py", python)),
            ["LIMIT Value 1", "load Function 4", "Store Type 7", "  save Function 8"]
        );
        let go = "package a\n\ntype Store struct{}\n\nconst Limit = 2\n\nfunc (s *Store) Save() {}\n\nfunc Load() {}\n";
        assert_eq!(said(&symbols("a.go", go)), ["Store Type 3", "Limit Value 5", "Save Function 7", "Load Function 9"]);
        assert!(symbols("a.txt", "function a() {}").is_empty());
    }

    #[test]
    fn a_document_gives_its_titles() {
        let text = "---\ntitle: x\n# not a title\n---\n# The `node`\n\n```sh\n# a comment\n```\n#tag\n### Limits ###\n";
        assert_eq!(said(&symbols("README.md", text)), ["The node Title 5", "    Limits Title 11"]);
    }

    #[test]
    fn a_search_puts_the_nearest_name_first() {
        let source = Memory::new([
            ("a.ts", "export function reloadPage() {}\nexport function load() {}\n"),
            ("b.ts", "export const loadAll = () => 1\n"),
            ("c.ts", "// load\n"),
            ("notes.md", "# load\n"),
        ]);
        let names = |limit, stop: bool| {
            let found = find_symbols(&source, "Load", limit, &|| stop);
            found.into_iter().map(|symbol| symbol.name).collect::<Vec<_>>()
        };
        assert_eq!(names(9, false), ["load", "loadAll", "reloadPage"]);
        assert_eq!(names(1, false), ["load"]);
        assert!(names(9, true).is_empty());
    }
}
