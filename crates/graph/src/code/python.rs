use super::{Alias, Code, comment_of_file, comment_over, first_sentence, lines};
use crate::syntax::{children, field, line, slice, walk};
use tree_sitter::Node;

pub fn read(root: Node, text: &str, code: &mut Code) {
    code.about = docstring(root, text).unwrap_or_else(|| comment_of_file(root, text));
    for statement in children(root) {
        if matches!(statement.kind(), "expression_statement" | "for_statement" | "with_statement")
            && !children(statement).next().is_some_and(|one| one.kind() == "string")
        {
            code.loose.push(lines(statement));
        }
    }
    walk(root, |node| {
        match node.kind() {
            "function_definition" => function(node, text, code),
            "call" => call(node, text, code),
            "import_statement" => import(node, text, code),
            "import_from_statement" => import_from(node, text, code),
            _ => {}
        }
        true
    });
}

fn docstring(block: Node, text: &str) -> Option<String> {
    let first =
        children(block).find(|one| one.kind() != "comment").filter(|one| one.kind() == "expression_statement")?;
    let said = children(first).next().filter(|one| one.kind() == "string")?;
    Some(first_sentence(slice(said, text))).filter(|said| !said.is_empty())
}

fn function(node: Node, text: &str, code: &mut Code) {
    let over = node.parent().filter(|parent| parent.kind() == "decorated_definition").unwrap_or(node);
    let body = node.child_by_field_name("body");
    let about = body.and_then(|body| docstring(body, text)).unwrap_or_else(|| comment_over(over, text));
    code.add(over, field(node, "name", text).unwrap_or_default(), owner(over, text), about, line(node));
}

/// The class of a method. A function in a method has none.
fn owner(node: Node, text: &str) -> Option<String> {
    let class = node.parent()?.parent().filter(|one| one.kind() == "class_definition")?;
    field(class, "name", text).map(str::to_string)
}

fn call(node: Node, text: &str, code: &mut Code) {
    let Some(function) = node.child_by_field_name("function") else { return };
    match function.kind() {
        "identifier" => code.call(None, slice(function, text), line(function)),
        "attribute" => {
            if let Some(name) = function.child_by_field_name("attribute") {
                code.call(field(function, "object", text), slice(name, text), line(name));
            }
        }
        _ => {}
    }
    for argument in node.child_by_field_name("arguments").into_iter().flat_map(children) {
        let value =
            if argument.kind() == "keyword_argument" { argument.child_by_field_name("value") } else { Some(argument) };
        if let Some(value) = value.filter(|value| value.kind() == "identifier") {
            code.call(None, slice(value, text), line(value));
        }
    }
}

fn import(node: Node, text: &str, code: &mut Code) {
    for one in children(node) {
        let spec = field(one, "name", text).unwrap_or_else(|| slice(one, text)).to_string();
        let local = field(one, "alias", text).unwrap_or(&spec).to_string();
        code.names.push(Alias { local, real: None, spec });
    }
}

fn import_from(node: Node, text: &str, code: &mut Code) {
    let Some(module) = node.child_by_field_name("module_name") else { return };
    let spec = slice(module, text);
    for one in children(node).filter(|child| child.id() != module.id()) {
        if one.kind() == "wildcard_import" {
            code.names.push(Alias { local: "*".into(), real: None, spec: spec.into() });
            continue;
        }
        let real = field(one, "name", text).unwrap_or_else(|| slice(one, text));
        let local = field(one, "alias", text).unwrap_or(real);
        code.names.push(Alias { local: local.into(), real: Some(real.into()), spec: spec.into() });
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{calls, code, items, names};
    use crate::part::Lang;

    #[test]
    fn functions_methods_and_what_they_say() {
        let text = "\"\"\"Reads the pages. Slow.\"\"\"\nimport os\n\nLIMIT = 4\n\n@cached\ndef load(page):\n    \"\"\"Loads a page.\"\"\"\n    def small():\n        return 1\n    return small()\n\nclass Store:\n    # Saves one\n    def save(self):\n        return 1\n";
        let code = code(Lang::Python, text);
        assert_eq!(items(&code), ["load 6-11 Loads a page.", "Store.save 15-16 Saves one"]);
        assert_eq!(code.about, "Reads the pages.");
        assert_eq!((1..=16).filter(|line| code.is_loose(*line)).collect::<Vec<_>>(), [4]);
    }

    #[test]
    fn calls_and_the_names_of_other_files() {
        let text = "from .chunks import split as cut, join\nfrom pages import *\nimport pages.store as store\nimport text\n\ndef run(self):\n    cut(1)\n    self.store.save(join, key=text)\n";
        let code = code(Lang::Python, text);
        assert_eq!(calls(&code), ["cut 7", "store.save 8", "join 8", "text 8"]);
        assert_eq!(
            names(&code),
            [
                "cut = split of .chunks",
                "join = join of .chunks",
                "* = * of pages",
                "store = * of pages.store",
                "text = * of text",
            ]
        );
    }
}
