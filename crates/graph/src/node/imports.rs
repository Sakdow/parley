use crate::import::Import;
use crate::syntax::{children, line, literal, walk};
use regex::Regex;
use std::sync::LazyLock;
use tree_sitter::Node;

pub fn imports(root: Node, text: &str) -> Vec<Import> {
    let mut imports = Vec::new();
    for statement in children(root) {
        if matches!(statement.kind(), "import_statement" | "export_statement")
            && let Some(source) = source(statement)
            && let Some(spec) = literal(source, text)
        {
            imports.push(import(spec, statement));
        }
    }
    if text.contains("require(") || text.contains("import(") {
        calls(root, text, &mut imports);
        imports.sort_by_key(|import| import.line);
    }
    imports
}

fn source(statement: Node) -> Option<Node> {
    statement.child_by_field_name("source").or_else(|| {
        children(statement)
            .find(|child| child.kind() == "import_require_clause")
            .and_then(|clause| clause.child_by_field_name("source"))
    })
}

fn calls(root: Node, text: &str, imports: &mut Vec<Import>) {
    walk(root, |node| {
        if node.kind() == "call_expression"
            && let Some(function) = node.child_by_field_name("function")
            && (function.kind() == "import" || &text[function.byte_range()] == "require")
            && let Some(first) = node.child_by_field_name("arguments").and_then(|list| children(list).next())
            && let Some(spec) = literal(first, text)
        {
            imports.push(import(spec, node));
        }
        true
    });
}

fn import(spec: &str, node: Node) -> Import {
    Import { spec: spec.into(), names: Vec::new(), line: line(node) }
}

static EXTERNAL: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"(?i)<script\b[^>]*\bsrc\s*=\s*["']([^"']+)["']"#).ok());

/// A Vue file can keep its script in another file.
pub fn external_scripts(text: &str, imports: &mut Vec<Import>) {
    for found in EXTERNAL.iter().flat_map(|external| external.captures_iter(text)) {
        if let (Some(tag), Some(spec)) = (found.get(0), found.get(1)) {
            let line = text[..tag.start()].matches('\n').count() as u32 + 1;
            imports.push(Import { spec: spec.as_str().into(), names: Vec::new(), line });
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::import::read;
    use crate::part::Lang;

    fn specs(lang: Lang, text: &str) -> Vec<(String, u32)> {
        read(lang, text).into_iter().map(|import| (import.spec, import.line)).collect()
    }

    #[test]
    fn reads_every_form_of_import() {
        let text = r#"import a from './a'
import type { B } from "./b"
import './side-effect'
import {
  c,
} from './c'
export { d } from './d'
export * from './e'
export type { F } from './f'
import g = require('./g')
const h = require('./h')
const i = () => import('./i')
export const j = 1
"#;
        let found = specs(Lang::TypeScript, text);
        let expected = [
            ("./a", 1),
            ("./b", 2),
            ("./side-effect", 3),
            ("./c", 4),
            ("./d", 7),
            ("./e", 8),
            ("./f", 9),
            ("./g", 10),
            ("./h", 11),
            ("./i", 12),
        ];
        assert_eq!(found, expected.map(|(spec, line)| (spec.to_string(), line)));
    }

    #[test]
    fn reads_jsx_and_plain_javascript() {
        assert_eq!(specs(Lang::Tsx, "import A from './A'\nexport const b = () => <A x={1} />\n").len(), 1);
        assert_eq!(specs(Lang::JavaScript, "const { a } = require('./a')\nmodule.exports = { a }\n").len(), 1);
    }

    #[test]
    fn a_computed_import_is_ignored() {
        assert_eq!(specs(Lang::TypeScript, "const a = import(`./pages/${name}`)\nrequire(name)\n").len(), 0);
    }

    #[test]
    fn a_word_in_a_comment_or_a_string_is_not_an_import() {
        assert_eq!(specs(Lang::TypeScript, "// import a from './a'\nconst b = \"require('./b')\"\n").len(), 0);
    }

    #[test]
    fn reads_the_script_blocks_of_a_vue_file() {
        let text = "<script lang=\"ts\">\nexport default {}\n</script>\n<script setup lang=\"ts\">\nimport B from './B.vue'\n</script>\n<template><B /></template>\n";
        assert_eq!(specs(Lang::Vue, text), [("./B.vue".to_string(), 5)]);
        assert_eq!(specs(Lang::Vue, "<template/>\n<script src=\"./a.ts\"></script>"), [("./a.ts".to_string(), 2)]);
    }
}
