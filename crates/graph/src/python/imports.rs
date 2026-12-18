use crate::import::Import;
use crate::syntax::{children, line, slice, walk};
use tree_sitter::Node;

pub fn imports(root: Node, text: &str) -> Vec<Import> {
    let mut imports = Vec::new();
    walk(root, |node| match node.kind() {
        "import_statement" => {
            for module in children(node).filter_map(|child| module_name(child, text)) {
                imports.push(Import { spec: module, names: Vec::new(), line: line(node) });
            }
            false
        }
        "import_from_statement" => {
            imports.extend(from_import(node, text));
            false
        }
        "expression_statement" | "return_statement" | "decorator" | "parameters" => false,
        _ => true,
    });
    imports
}

fn from_import(node: Node, text: &str) -> Option<Import> {
    let module = node.child_by_field_name("module_name")?;
    let names = children(node).filter(|child| child.id() != module.id()).filter_map(|child| module_name(child, text));
    Some(Import { spec: without_spaces(slice(module, text)), names: names.collect(), line: line(node) })
}

fn module_name(node: Node, text: &str) -> Option<String> {
    match node.kind() {
        "dotted_name" => Some(without_spaces(slice(node, text))),
        "aliased_import" => node.child_by_field_name("name").map(|name| without_spaces(slice(name, text))),
        _ => None,
    }
}

fn without_spaces(text: &str) -> String {
    text.split_whitespace().collect()
}

#[cfg(test)]
mod tests {
    use crate::import::read;
    use crate::part::Lang;

    fn forms(text: &str) -> Vec<String> {
        read(Lang::Python, text)
            .into_iter()
            .map(|import| format!("{} [{}] {}", import.spec, import.names.join(" "), import.line))
            .collect()
    }

    #[test]
    fn reads_every_form_of_import() {
        let text = "from __future__ import annotations\nimport os, pages.store as s\nfrom pages.api import fetch, load as l\nfrom . import markdown\nfrom .. import tools\nfrom .chunks import (\n    split,\n    join,\n)\nfrom ..base import *\n";
        assert_eq!(
            forms(text),
            [
                "os [] 2",
                "pages.store [] 2",
                "pages.api [fetch load] 3",
                ". [markdown] 4",
                ".. [tools] 5",
                ".chunks [split join] 6",
                "..base [] 10",
            ]
        );
    }

    #[test]
    fn reads_imports_inside_blocks() {
        let text = "if TYPE_CHECKING:\n    from pages import api\ntry:\n    import fast\nexcept ImportError:\n    import slow\ndef run():\n    from .late import x\n    return x\n";
        assert_eq!(forms(text), ["pages [api] 2", "fast [] 4", "slow [] 6", ".late [x] 8"]);
    }

    #[test]
    fn a_word_in_a_text_is_not_an_import() {
        assert!(forms("\"\"\"\nimport os\n\"\"\"\n# import sys\nx = 'import re'\n").is_empty());
    }
}
