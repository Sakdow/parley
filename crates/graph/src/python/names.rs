use crate::outline::{NameKind, Outline};
use crate::route;
use crate::syntax::{children, field, slice, walk};
use tree_sitter::Node;

pub fn names(root: Node, text: &str, outline: &mut Outline) {
    children(root).for_each(|statement| declared(statement, text, outline));
    walk(root, |node| {
        member(node, text, outline);
        // The parts of a joined string are one text.
        node.kind() != "concatenated_string"
    });
}

fn declared(node: Node, text: &str, outline: &mut Outline) {
    match node.kind() {
        "decorated_definition" => {
            if let Some(definition) = node.child_by_field_name("definition") {
                declared(definition, text, outline);
            }
        }
        "function_definition" => public(node, NameKind::Function, text, outline),
        "class_definition" => {
            public(node, NameKind::Class, text, outline);
            children_of_class(node, text, outline);
        }
        "expression_statement" => {
            for assignment in children(node).filter(|child| child.kind() == "assignment") {
                if let Some(left) =
                    assignment.child_by_field_name("left").filter(|left| is_constant(slice(*left, text)))
                {
                    outline.add_node(left, text, NameKind::Constant);
                }
            }
        }
        "if_statement" | "else_clause" | "elif_clause" | "try_statement" | "except_clause" | "block" => {
            children(node).for_each(|child| declared(child, text, outline));
        }
        _ => {}
    }
}

fn children_of_class(class: Node, text: &str, outline: &mut Outline) {
    for node in class.child_by_field_name("body").into_iter().flat_map(children) {
        if node.kind() == "expression_statement" {
            for assignment in children(node).filter(|child| child.kind() == "assignment") {
                if let Some(left) = assignment.child_by_field_name("left").filter(|left| left.kind() == "identifier")
                    && !slice(left, text).starts_with('_')
                {
                    outline.add_node(left, text, NameKind::Key);
                }
            }
        } else {
            declared(node, text, outline);
        }
    }
}

fn public(node: Node, kind: NameKind, text: &str, outline: &mut Outline) {
    if let Some(name) = node.child_by_field_name("name").filter(|name| !slice(*name, text).starts_with('_')) {
        outline.add_node(name, text, kind);
    }
}

fn is_constant(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_uppercase())
        && name.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
}

fn member(node: Node, text: &str, outline: &mut Outline) {
    match node.kind() {
        "pair" => {
            if let Some(key) = node.child_by_field_name("key") {
                outline.add_literal(key, text, NameKind::Key);
            }
        }
        "assignment" => {
            let left = node.child_by_field_name("left").filter(|left| left.kind() == "subscript");
            if let Some(key) = left.and_then(|left| left.child_by_field_name("subscript")) {
                outline.add_literal(key, text, NameKind::Key);
            }
        }
        "call" => call(node, text, outline),
        "decorator" => {
            let call = children(node).find(|child| child.kind() == "call");
            let method = call.and_then(|call| field(call.child_by_field_name("function")?, "attribute", text));
            if method.is_some_and(|method| route::is_verb(method) || method == "websocket")
                && let Some(arguments) = call.and_then(|call| call.child_by_field_name("arguments"))
            {
                first_route(arguments, text, outline);
            }
        }
        "concatenated_string" | "string" => outline.add_sql(node, text),
        _ => {}
    }
}

fn call(node: Node, text: &str, outline: &mut Outline) {
    let Some(function) = node.child_by_field_name("function") else { return };
    let Some(arguments) = node.child_by_field_name("arguments") else { return };
    let name = match function.kind() {
        "attribute" => field(function, "attribute", text),
        _ => Some(slice(function, text)),
    };
    let Some(name) = name else { return };
    let named = || children(arguments).filter(|argument| argument.kind() == "keyword_argument");
    match name {
        "dict" | "update" => {
            for key in named().filter_map(|argument| argument.child_by_field_name("name")) {
                outline.add_node(key, text, NameKind::Key);
            }
        }
        "setdefault" => {
            if let Some(key) = children(arguments).next() {
                outline.add_literal(key, text, NameKind::Key);
            }
        }
        "add_url_rule" | "add_api_route" | "add_route" | "add_api_websocket_route" | "Route" | "Mount" => {
            first_route(arguments, text, outline);
        }
        _ => {}
    }
    for argument in named() {
        if matches!(field(argument, "name", text), Some("prefix" | "url_prefix"))
            && let Some(value) = argument.child_by_field_name("value")
        {
            outline.add_route(value, text);
        }
    }
}

fn first_route(arguments: Node, text: &str, outline: &mut Outline) {
    if let Some(path) = children(arguments).next() {
        outline.add_route(path, text);
    }
}

#[cfg(test)]
mod tests {
    use crate::outline::testing::names;
    use crate::part::Lang;

    #[test]
    fn public_declarations() {
        let text = "LIMIT = 1\nlogger = log()\n_HIDDEN = 2\ndef load(): \n    def inner(): pass\n@cached\ndef save(): pass\ndef _private(): pass\nclass Store:\n    title: str\n    size: int = 1\n    _cache = {}\n    def __init__(self): pass\n    def read(self): pass\ntry:\n    import x\nexcept ImportError:\n    def fallback(): pass\n";
        assert_eq!(
            names(Lang::Python, text),
            [
                "Constant LIMIT 1",
                "Function load 4",
                "Function save 7",
                "Class Store 9",
                "Key title 10",
                "Key size 11",
                "Function read 14",
                "Function fallback 18",
            ]
        );
    }

    #[test]
    fn keys_of_dictionaries() {
        let text = "meta = {\"full_text\": a, 'title': b, name: c, f\"x_{i}\": d}\nmeta[\"space_key\"] = e\nmeta.update(page_id=1)\nmeta = dict(url=2)\nmeta.setdefault(\"labels\", [])\nvalue = meta[\"read_only\"]\n";
        assert_eq!(
            names(Lang::Python, text),
            ["Key full_text 1", "Key title 1", "Key space_key 2", "Key page_id 3", "Key url 4", "Key labels 5"]
        );
    }

    #[test]
    fn routes_of_servers() {
        let text = "@app.route(\"/pages/<int:id>\")\ndef show(id): pass\n@router.get(\"/search\")\nasync def search(): pass\nrouter = APIRouter(prefix=\"/api/v1\")\nrequests.get(\"/not/a/route\")\n";
        let routes: Vec<_> = names(Lang::Python, text).into_iter().filter(|name| name.starts_with("Route")).collect();
        assert_eq!(routes, ["Route /pages/<int:id> 1", "Route /search 3", "Route /api/v1 5"]);
    }

    #[test]
    fn columns_of_queries() {
        let text = "cur.execute(\n    \"SELECT page_id, \"\n    \"full_text FROM pages\"\n)\ncur.execute(f\"\"\"\n    UPDATE {TABLE} SET labels = %s\n\"\"\")\n";
        assert_eq!(names(Lang::Python, text), ["Column page_id 2", "Column full_text 3", "Column labels 6"]);
    }
}
