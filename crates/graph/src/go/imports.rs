use crate::import::Import;
use crate::syntax::{children, line, literal, walk};
use tree_sitter::Node;

pub fn imports(root: Node, text: &str) -> Vec<Import> {
    let mut imports = Vec::new();
    for declaration in children(root).filter(|child| child.kind() == "import_declaration") {
        walk(declaration, |node| {
            if node.kind() != "import_spec" {
                return true;
            }
            if let Some(path) = node.child_by_field_name("path").and_then(|path| literal(path, text)) {
                imports.push(Import { spec: path.into(), names: Vec::new(), line: line(node) });
            }
            false
        });
    }
    imports
}

#[cfg(test)]
mod tests {
    use crate::import::read;
    use crate::part::Lang;

    #[test]
    fn reads_single_and_grouped_imports() {
        let text = "package main\n\nimport \"fmt\"\nimport (\n\t\"example.test/app/store\"\n\tq `example.test/app/query`\n\t_ \"embed\"\n)\n\nvar x = \"example.test/app/no\"\n";
        let found: Vec<_> = read(Lang::Go, text).into_iter().map(|import| (import.spec, import.line)).collect();
        let expected = [("fmt", 3), ("example.test/app/store", 5), ("example.test/app/query", 6), ("embed", 7)];
        assert_eq!(found, expected.map(|(spec, line)| (spec.to_string(), line)));
    }
}
