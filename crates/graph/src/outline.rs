use crate::part::Lang;
use crate::sql::{self, Statement};
use crate::{go, node, python, syntax};
use tree_sitter::Node;

/// The names that other code can read, and the schema statements of one file.
#[derive(Debug, Default)]
pub struct Outline {
    pub names: Vec<Name>,
    pub statements: Vec<Statement>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub text: String,
    pub kind: NameKind,
    /// From 1.
    pub line: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NameKind {
    Function,
    Class,
    Constant,
    Key,
    Column,
    Route,
}

pub fn read_tree(lang: Lang, root: Node, text: &str) -> Outline {
    let mut outline = Outline::default();
    match lang {
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript | Lang::Vue => node::names(root, text, &mut outline),
        Lang::Python => python::names(root, text, &mut outline),
        Lang::Go => go::names(root, text, &mut outline),
    }
    outline
}

pub fn read_sql(text: &str) -> Outline {
    let mut outline = Outline::default();
    outline.sql(text, 1);
    outline
}

impl Outline {
    pub fn add(&mut self, text: &str, kind: NameKind, line: u32) {
        if is_name(text) {
            self.names.push(Name { text: text.into(), kind, line });
        }
    }

    pub fn add_node(&mut self, node: Node, text: &str, kind: NameKind) {
        self.add(syntax::slice(node, text), kind, syntax::line(node));
    }

    pub fn add_literal(&mut self, node: Node, text: &str, kind: NameKind) {
        if let Some(name) = syntax::literal(node, text) {
            self.add(name, kind, syntax::line(node));
        }
    }

    pub fn add_route(&mut self, node: Node, text: &str) {
        if let Some(route) = syntax::literal(node, text).and_then(crate::route::clean) {
            self.names.push(Name { text: route, kind: NameKind::Route, line: syntax::line(node) });
        }
    }

    pub fn add_sql(&mut self, node: Node, text: &str) {
        if sql::may_be_sql(syntax::slice(node, text)) {
            self.sql(&syntax::unquoted(node, text), syntax::line(node));
        }
    }

    fn sql(&mut self, text: &str, first_line: u32) {
        let found = sql::read(text, first_line);
        for (column, line) in found.columns {
            self.add(&column, NameKind::Column, line);
        }
        self.statements.extend(found.statements);
    }
}

fn is_name(text: &str) -> bool {
    const MAX_NAME: usize = 80;
    (2..=MAX_NAME).contains(&text.len())
        && text.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | b'-'))
}

#[cfg(test)]
pub mod testing {
    use super::*;

    /// The names of a text as `kind name line`.
    pub fn names(lang: Lang, text: &str) -> Vec<String> {
        let tree = syntax::parse(lang, text).unwrap();
        let outline = read_tree(lang, tree.root_node(), text);
        outline.names.iter().map(|name| format!("{:?} {} {}", name.kind, name.text, name.line)).collect()
    }
}
