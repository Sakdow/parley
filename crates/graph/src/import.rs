use crate::head::head;
use crate::part::Lang;
use crate::{go, node, python, syntax};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tree_sitter::Node;

pub type Imports = Arc<Vec<Import>>;

/// One import statement, as the file writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Import {
    /// The module that the statement names. A relative Python module keeps its dots.
    pub spec: String,
    /// The names of a Python `from` import. Each one can be a module.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// From 1.
    pub line: u32,
}

pub fn read(lang: Lang, text: &str) -> Vec<Import> {
    let mut imports = read_head(lang, text).unwrap_or_else(|| {
        syntax::parse(lang, text).map(|tree| read_tree(lang, tree.root_node(), text)).unwrap_or_default()
    });
    if lang == Lang::Vue {
        node::external_scripts(text, &mut imports);
    }
    imports
}

fn read_head(lang: Lang, text: &str) -> Option<Vec<Import>> {
    let head = head(lang, text);
    if head.is_empty() {
        return Some(Vec::new());
    }
    let tree = syntax::parse(lang, head).filter(|tree| !tree.root_node().has_error())?;
    Some(read_tree(lang, tree.root_node(), head))
}

pub fn read_tree(lang: Lang, root: Node, text: &str) -> Vec<Import> {
    match lang {
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript | Lang::Vue => node::imports(root, text),
        Lang::Python => python::imports(root, text),
        Lang::Go => go::imports(root, text),
    }
}
