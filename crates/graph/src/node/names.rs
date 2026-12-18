use crate::outline::{Name, NameKind, Outline};
use crate::route;
use crate::syntax::{children, field, line, literal, slice, walk};
use tree_sitter::Node;

pub fn names(root: Node, text: &str, outline: &mut Outline) {
    children(root).filter(|child| child.kind() == "export_statement").for_each(|child| exported(child, text, outline));
    walk(root, |node| {
        member(node, text, outline);
        true
    });
}

fn exported(statement: Node, text: &str, outline: &mut Outline) {
    for child in children(statement) {
        match child.kind() {
            "export_clause" => {
                for name in children(child).filter(|child| child.kind() == "export_specifier") {
                    let name = name.child_by_field_name("alias").or_else(|| name.child_by_field_name("name"));
                    if let Some(name) = name.filter(|name| slice(*name, text) != "default") {
                        outline.add_node(name, text, NameKind::Constant);
                    }
                }
            }
            "namespace_export" => children(child).for_each(|name| outline.add_node(name, text, NameKind::Constant)),
            _ => declared(child, text, outline),
        }
    }
}

fn declared(node: Node, text: &str, outline: &mut Outline) {
    let kind = match node.kind() {
        "function_declaration" | "generator_function_declaration" | "function_signature" => NameKind::Function,
        "class_declaration" | "abstract_class_declaration" | "class" => NameKind::Class,
        "interface_declaration" | "type_alias_declaration" | "enum_declaration" | "internal_module" => NameKind::Class,
        "ambient_declaration" => return children(node).for_each(|child| declared(child, text, outline)),
        "lexical_declaration" | "variable_declaration" => {
            for name in children(node).filter_map(|child| child.child_by_field_name("name")) {
                walk(name, |part| {
                    if matches!(part.kind(), "identifier" | "shorthand_property_identifier_pattern") {
                        outline.add_node(part, text, NameKind::Constant);
                    }
                    true
                });
            }
            return;
        }
        _ => return,
    };
    if let Some(name) = node.child_by_field_name("name") {
        outline.add_node(name, text, kind);
    }
}

fn member(node: Node, text: &str, outline: &mut Outline) {
    match node.kind() {
        "pair" => {
            let Some(key) = node.child_by_field_name("key") else { return };
            key_name(key, text, outline);
            if slice(key, text).trim_matches(['"', '\'']) == "path"
                && let Some(value) = node.child_by_field_name("value")
            {
                outline.add_route(value, text);
            }
        }
        "shorthand_property_identifier" => outline.add_node(node, text, NameKind::Key),
        "property_signature" | "method_signature" | "public_field_definition" | "field_definition"
            if !is_private(node, text) =>
        {
            if let Some(name) = node.child_by_field_name("name").or_else(|| node.child_by_field_name("property")) {
                key_name(name, text, outline);
            }
        }
        "method_definition" if !is_private(node, text) => {
            if let Some(name) = node.child_by_field_name("name").filter(|name| slice(*name, text) != "constructor")
                && name.kind() == "property_identifier"
            {
                outline.add_node(name, text, NameKind::Function);
            }
        }
        "assignment_expression" => {
            if let Some(left) = node.child_by_field_name("left") {
                assigned(left, text, outline);
            }
        }
        "call_expression" => call(node, text, outline),
        "decorator" => {
            if let Some(call) = children(node).find(|child| child.kind() == "call_expression") {
                decorator(call, text, outline);
            }
        }
        "string" | "template_string" => outline.add_sql(node, text),
        _ => {}
    }
}

fn key_name(key: Node, text: &str, outline: &mut Outline) {
    match key.kind() {
        "property_identifier" => outline.add_node(key, text, NameKind::Key),
        "string" => outline.add_literal(key, text, NameKind::Key),
        _ => {}
    }
}

fn is_private(node: Node, text: &str) -> bool {
    children(node).any(|child| child.kind() == "accessibility_modifier" && slice(child, text) != "public")
}

fn assigned(left: Node, text: &str, outline: &mut Outline) {
    let object = left.child_by_field_name("object").map(|object| slice(object, text));
    match left.kind() {
        "member_expression" if object != Some("this") => {
            if let Some(property) = left.child_by_field_name("property")
                && !(object == Some("module") && slice(property, text) == "exports")
            {
                key_name(property, text, outline);
            }
        }
        "subscript_expression" => {
            if let Some(index) = left.child_by_field_name("index") {
                outline.add_literal(index, text, NameKind::Key);
            }
        }
        _ => {}
    }
}

fn call(node: Node, text: &str, outline: &mut Outline) {
    let Some(function) = node.child_by_field_name("function").filter(|one| one.kind() == "member_expression") else {
        return;
    };
    let Some(arguments) = node.child_by_field_name("arguments") else { return };
    let part = |name| field(function, name, text).unwrap_or_default();
    if route::is_server_call(part("object"), part("property"), children(arguments).count())
        && let Some(first) = children(arguments).next()
    {
        outline.add_route(first, text);
    }
}

/// `@Get("pages")` in a controller. The first slash is optional.
fn decorator(call: Node, text: &str, outline: &mut Outline) {
    if field(call, "function", text).is_some_and(route::is_verb)
        && let Some(first) = call.child_by_field_name("arguments").and_then(|arguments| children(arguments).next())
        && let Some(path) = literal(first, text).filter(|path| !path.is_empty())
        && let Some(path) = route::clean(&format!("/{}", path.trim_start_matches('/')))
    {
        outline.names.push(Name { text: path, kind: NameKind::Route, line: line(first) });
    }
}

#[cfg(test)]
mod tests {
    use crate::outline::testing::names;
    use crate::part::Lang;

    #[test]
    fn only_exported_declarations_count() {
        let text = "export function load() {}\nfunction hidden() {}\nexport const LIMIT = 1, other = 2\nexport default class Store {}\nexport interface Row { full_text: string }\nexport type Id = string\nexport enum Mode { A }\nconst a = 1\nexport { a as alias, hidden as default }\nexport * as tools from './tools'\n";
        assert_eq!(
            names(Lang::TypeScript, text),
            [
                "Function load 1",
                "Constant LIMIT 3",
                "Constant other 3",
                "Class Store 4",
                "Class Row 5",
                "Class Id 6",
                "Class Mode 7",
                "Constant alias 9",
                "Constant tools 10",
                "Key full_text 5",
            ]
        );
    }

    #[test]
    fn keys_of_objects_and_members_of_classes() {
        let text = "const row = { title: 1, 'page-id': 2, short, [computed]: 3, load() {} }\nrow.full_text = 1\nrow['space_key'] = 2\nthis.state = 3\nmodule.exports = row\nclass A {\n  field = 1\n  private secret = 2\n  #hidden = 3\n  constructor() {}\n  run() {}\n  private stop() {}\n}\nconst { title: taken } = row\n";
        assert_eq!(
            names(Lang::TypeScript, text),
            [
                "Key title 1",
                "Key page-id 1",
                "Key short 1",
                "Function load 1",
                "Key full_text 2",
                "Key space_key 3",
                "Key field 7",
                "Function run 11",
            ]
        );
    }

    #[test]
    fn routes_of_servers_and_not_of_clients() {
        let text = "app.get('/pages/:id', show)\nrouter.use('/admin', admin)\naxios.get('/remote/things', options)\nconst routes = [{ path: '/about', component: About }]\nclass C { @Post('imports') create() {} }\n";
        let routes: Vec<_> =
            names(Lang::TypeScript, text).into_iter().filter(|name| name.starts_with("Route")).collect();
        assert_eq!(routes, ["Route /pages/:id 1", "Route /admin 2", "Route /about 4", "Route /imports 5"]);
    }

    #[test]
    fn columns_of_queries() {
        let text = "const q = `\n  SELECT p.id, p.full_text AS body\n  FROM ${table} p`\nawait db.query('INSERT INTO pages (title, space_key) VALUES ($1, $2)')\n";
        assert_eq!(
            names(Lang::JavaScript, text),
            ["Column id 2", "Column body 2", "Column title 4", "Column space_key 4"]
        );
    }

    #[test]
    fn plain_javascript_exports() {
        let names = names(
            Lang::JavaScript,
            "exports.load = load\nmodule.exports = { save, remove: drop }\nclass A { size = 1 }\n",
        );
        assert_eq!(names, ["Key load 1", "Key save 2", "Key remove 2", "Key size 3"]);
    }
}
