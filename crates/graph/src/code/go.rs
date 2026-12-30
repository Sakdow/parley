use super::{Alias, Code, comment_over, lines};
use crate::path::file_name;
use crate::syntax::{children, field, line, literal, slice, walk};
use tree_sitter::Node;

pub fn read(root: Node, text: &str, code: &mut Code) {
    if let Some(package) = children(root).find(|one| one.kind() == "package_clause") {
        code.about = comment_over(package, text);
    }
    for declaration in children(root) {
        match declaration.kind() {
            "function_declaration" => {
                let name = field(declaration, "name", text).unwrap_or_default();
                code.add(declaration, name, None, comment_over(declaration, text), line(declaration));
            }
            "method_declaration" => {
                let name = field(declaration, "name", text).unwrap_or_default();
                let owner = declaration.child_by_field_name("receiver").and_then(|receiver| type_of(receiver, text));
                code.add(declaration, name, owner, comment_over(declaration, text), line(declaration));
            }
            "var_declaration" | "const_declaration" => code.loose.push(lines(declaration)),
            _ => {}
        }
    }
    walk(root, |node| {
        match node.kind() {
            "import_spec" => import(node, text, code),
            "call_expression" => call(node, text, code),
            _ => {}
        }
        true
    });
}

/// `Store` in `(s *Store[T])`
fn type_of(receiver: Node, text: &str) -> Option<String> {
    let mut found = None;
    walk(receiver, |node| {
        if node.kind() == "type_identifier" && found.is_none() {
            found = Some(slice(node, text).to_string());
        }
        found.is_none()
    });
    found
}

fn import(spec: Node, text: &str, code: &mut Code) {
    let Some(path) = spec.child_by_field_name("path").and_then(|path| literal(path, text)) else { return };
    let name = field(spec, "name", text).unwrap_or_else(|| package_of(path));
    code.names.push(Alias { local: name.into(), real: None, spec: path.into() });
}

/// The name of a package is the last part of its path that is not a version.
fn package_of(path: &str) -> &str {
    let last = file_name(path);
    let is_version = last.strip_prefix('v').is_some_and(|rest| rest.bytes().all(|byte| byte.is_ascii_digit()));
    match path.rsplit_once('/') {
        Some((before, _)) if is_version => file_name(before),
        _ => last,
    }
}

fn call(node: Node, text: &str, code: &mut Code) {
    let named = |node: Node, code: &mut Code| match node.kind() {
        "identifier" => code.call(None, slice(node, text), line(node)),
        "selector_expression" => {
            if let Some(name) = node.child_by_field_name("field") {
                code.call(field(node, "operand", text), slice(name, text), line(name));
            }
        }
        _ => {}
    };
    if let Some(function) = node.child_by_field_name("function") {
        named(function, code);
    }
    node.child_by_field_name("arguments").into_iter().flat_map(children).for_each(|argument| named(argument, code));
}

#[cfg(test)]
mod tests {
    use super::super::testing::{calls, code, items, names};
    use crate::part::Lang;

    #[test]
    fn functions_and_methods_with_their_type() {
        let text = "// Package web serves the pages. Fast.\npackage web\n\nvar limit = 4\n\n// Load reads a page.\nfunc Load() {\n}\n\nfunc (s *Store) Save() error {\n\treturn nil\n}\n";
        let code = code(Lang::Go, text);
        assert_eq!(items(&code), ["Load 7-8 Load reads a page.", "Store.Save 10-12"]);
        assert_eq!(code.about, "Package web serves the pages.");
        assert!(code.is_loose(4));
    }

    #[test]
    fn calls_and_packages() {
        let text = "package web\n\nimport (\n\t\"net/http\"\n\tpg \"example.test/app/store\"\n\t\"example.test/kit/v2\"\n)\n\nfunc run(s *Server) {\n\tpg.Open(ctx)\n\ts.store.Save(1)\n\thttp.HandleFunc(\"/\", s.show)\n\tlisten()\n}\n";
        let code = code(Lang::Go, text);
        assert_eq!(
            calls(&code),
            ["pg.Open 10", "ctx 10", "store.Save 11", "http.HandleFunc 12", "s.show 12", "listen 13"]
        );
        assert_eq!(
            names(&code),
            ["http = * of net/http", "pg = * of example.test/app/store", "kit = * of example.test/kit/v2"]
        );
    }
}
