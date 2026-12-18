use crate::outline::{NameKind, Outline};
use crate::route;
use crate::syntax::{children, field, line, literal, slice, walk};
use tree_sitter::Node;

pub fn names(root: Node, text: &str, outline: &mut Outline) {
    for declaration in children(root) {
        match declaration.kind() {
            "function_declaration" | "method_declaration" => exported(declaration, NameKind::Function, text, outline),
            "type_declaration" => children(declaration).for_each(|spec| exported(spec, NameKind::Class, text, outline)),
            "const_declaration" | "var_declaration" => walk(declaration, |node| {
                if matches!(node.kind(), "const_spec" | "var_spec") {
                    exported(node, NameKind::Constant, text, outline);
                }
                matches!(node.kind(), "const_declaration" | "var_declaration" | "var_spec_list")
            }),
            _ => {}
        }
    }
    walk(root, |node| {
        member(node, text, outline);
        true
    });
}

fn exported(node: Node, kind: NameKind, text: &str, outline: &mut Outline) {
    let mut cursor = node.walk();
    for name in node.children_by_field_name("name", &mut cursor) {
        if slice(name, text).starts_with(|first: char| first.is_uppercase()) {
            outline.add_node(name, text, kind);
        }
    }
}

fn member(node: Node, text: &str, outline: &mut Outline) {
    match node.kind() {
        "field_declaration" => {
            exported(node, NameKind::Key, text, outline);
            if let Some(tag) = node.child_by_field_name("tag") {
                let names = literal(tag, text).into_iter().flat_map(tag_names);
                names.for_each(|name| outline.add(name, NameKind::Key, line(tag)));
            }
        }
        "keyed_element" => {
            if let Some(key) = children(node).next() {
                let key = if key.kind() == "literal_element" { children(key).next().unwrap_or(key) } else { key };
                outline.add_literal(key, text, NameKind::Key);
            }
        }
        "assignment_statement" => {
            for left in node.child_by_field_name("left").into_iter().flat_map(children) {
                if left.kind() == "index_expression"
                    && let Some(index) = left.child_by_field_name("index")
                {
                    outline.add_literal(index, text, NameKind::Key);
                }
            }
        }
        "call_expression" => {
            if let Some(function) = node.child_by_field_name("function")
                && let Some(arguments) = node.child_by_field_name("arguments")
                && let Some(first) = children(arguments).next()
                && function.kind() == "selector_expression"
                && route::is_server_call(
                    field(function, "operand", text).unwrap_or_default(),
                    field(function, "field", text).unwrap_or_default(),
                    children(arguments).count(),
                )
            {
                outline.add_route(first, text);
            }
        }
        "interpreted_string_literal" | "raw_string_literal" => outline.add_sql(node, text),
        _ => {}
    }
}

/// The names in a tag like `json:"full_text,omitempty" db:"body"`.
fn tag_names(tag: &str) -> impl Iterator<Item = &str> {
    tag.split('"').skip(1).step_by(2).filter_map(|value| value.split(',').next())
}

#[cfg(test)]
mod tests {
    use crate::outline::testing::names;
    use crate::part::Lang;

    #[test]
    fn exported_declarations_and_tags() {
        let text = "package store\n\nconst Limit, hidden = 1, 2\n\nvar (\n\tDefault = 1\n)\n\ntype Row struct {\n\tFullText string `json:\"full_text,omitempty\" db:\"body\"`\n\tsize int\n}\n\nfunc Load() {}\nfunc (r *Row) Save() {}\nfunc load() {}\n";
        assert_eq!(
            names(Lang::Go, text),
            [
                "Constant Limit 3",
                "Constant Default 6",
                "Class Row 9",
                "Function Load 14",
                "Function Save 15",
                "Key FullText 10",
                "Key full_text 10",
                "Key body 10",
            ]
        );
    }

    #[test]
    fn keys_of_maps_routes_and_columns() {
        let text = "package web\n\nfunc run() {\n\tout := map[string]any{\"page_id\": 1}\n\tout[\"title\"] = 2\n\tmux.HandleFunc(\"GET /pages/{id}\", show)\n\tr.POST(\"/imports\", create)\n\tclient.Get(\"/remote/x\", nil)\n\tdb.Query(`SELECT full_text FROM pages`)\n}\n";
        assert_eq!(
            names(Lang::Go, text),
            ["Key page_id 4", "Key title 5", "Route /pages/{id} 6", "Route /imports 7", "Column full_text 9"]
        );
    }
}
