use super::{Alias, Code, DEFAULT, comment_of_file, comment_over, lines};
use crate::syntax::{children, field, line, literal, slice, walk};
use tree_sitter::Node;

pub fn read(root: Node, text: &str, code: &mut Code) {
    code.about = comment_of_file(root, text);
    for statement in children(root) {
        match statement.kind() {
            "import_statement" => import(statement, text, code),
            "export_statement" => export(statement, text, code),
            "lexical_declaration" | "variable_declaration" => {
                require(statement, text, code);
                code.loose.push(lines(statement));
            }
            "expression_statement" | "if_statement" | "for_statement" | "for_in_statement" | "try_statement" => {
                code.loose.push(lines(statement));
            }
            _ => {}
        }
    }
    walk(root, |node| {
        function(node, text, code);
        call(node, text, code);
        !matches!(node.kind(), "import_statement" | "comment" | "interface_declaration" | "type_alias_declaration")
    });
}

fn export(statement: Node, text: &str, code: &mut Code) {
    let is_default = children_of(statement).any(|child| child.kind() == "default");
    if let Some(value) = statement.child_by_field_name("value")
        && is_function(value)
        && value.child_by_field_name("name").is_none()
    {
        code.add(statement, DEFAULT, None, comment_over(statement, text), line(statement));
    }
    if is_default && let Some(name) = declared(statement).and_then(|one| field(one, "name", text)) {
        code.names.push(Alias { local: DEFAULT.into(), real: Some(name.into()), spec: String::new() });
    }
    if is_default && let Some(value) = statement.child_by_field_name("value").filter(|one| one.kind() == "identifier") {
        let real = Some(slice(value, text).into());
        code.names.push(Alias { local: DEFAULT.into(), real, spec: String::new() });
    }
    let spec = statement.child_by_field_name("source").and_then(|source| literal(source, text)).unwrap_or_default();
    for clause in children(statement).filter(|child| child.kind() == "export_clause") {
        for one in children(clause) {
            let Some(real) = field(one, "name", text) else { continue };
            let local = field(one, "alias", text).unwrap_or(real);
            if !spec.is_empty() || local != real {
                code.names.push(Alias { local: local.into(), real: Some(real.into()), spec: spec.into() });
            }
        }
    }
    if !spec.is_empty() && children_of(statement).any(|child| child.kind() == "*") {
        code.names.push(Alias { local: "*".into(), real: None, spec: spec.into() });
    }
    if declared(statement).is_some_and(|one| one.kind() == "lexical_declaration")
        || statement.child_by_field_name("value").is_some()
    {
        code.loose.push(lines(statement));
    }
}

fn children_of<'t>(node: Node<'t>) -> impl Iterator<Item = Node<'t>> {
    (0..node.child_count()).filter_map(move |at| node.child(at as _))
}

fn declared(statement: Node) -> Option<Node> {
    statement.child_by_field_name("declaration")
}

fn import(statement: Node, text: &str, code: &mut Code) {
    let Some(spec) = statement.child_by_field_name("source").and_then(|source| literal(source, text)) else { return };
    let mut add = |local: &str, real: Option<&str>| {
        code.names.push(Alias { local: local.into(), real: real.map(str::to_string), spec: spec.into() });
    };
    for part in children(statement).filter(|child| child.kind() == "import_clause").flat_map(children) {
        match part.kind() {
            "identifier" => add(slice(part, text), Some(DEFAULT)),
            "namespace_import" => {
                if let Some(name) = children(part).next() {
                    add(slice(name, text), None);
                }
            }
            "named_imports" => {
                for one in children(part) {
                    if let Some(real) = field(one, "name", text) {
                        add(field(one, "alias", text).unwrap_or(real), Some(real));
                    }
                }
            }
            _ => {}
        }
    }
}

/// `const { load } = require('./api')`
fn require(statement: Node, text: &str, code: &mut Code) {
    for one in children(statement) {
        let (Some(name), Some(value)) = (one.child_by_field_name("name"), one.child_by_field_name("value")) else {
            continue;
        };
        let first = value.child_by_field_name("arguments").and_then(|list| children(list).next());
        let Some(spec) = first.filter(|_| field(value, "function", text) == Some("require")) else { continue };
        let Some(spec) = literal(spec, text) else { continue };
        let mut add = |local: &str, real: Option<&str>| {
            code.names.push(Alias { local: local.into(), real: real.map(str::to_string), spec: spec.into() });
        };
        match name.kind() {
            "identifier" => add(slice(name, text), None),
            _ => children(name).for_each(|part| match part.kind() {
                "shorthand_property_identifier_pattern" => add(slice(part, text), Some(slice(part, text))),
                "pair_pattern" => {
                    if let (Some(real), Some(local)) = (field(part, "key", text), field(part, "value", text)) {
                        add(local, Some(real));
                    }
                }
                _ => {}
            }),
        }
    }
}

fn is_function(node: Node) -> bool {
    matches!(
        node.kind(),
        "arrow_function" | "function_expression" | "generator_function" | "function_declaration" | "function"
    )
}

/// A function that a call wraps, such as `memo(() => …)`.
fn is_wrapped(value: Node) -> bool {
    value.kind() == "call_expression"
        && value.child_by_field_name("arguments").into_iter().flat_map(children).any(is_function)
}

fn function(node: Node, text: &str, code: &mut Code) {
    match node.kind() {
        "function_declaration" | "generator_function_declaration" => {
            let over = exported(node);
            code.add(over, field(node, "name", text).unwrap_or_default(), None, comment_over(over, text), line(node));
        }
        "method_definition" => {
            let owner = owner(node, text);
            let name = field(node, "name", text).unwrap_or_default();
            code.add(node, name, owner, comment_over(node, text), line(node));
        }
        "variable_declarator" => {
            let holds = node.child_by_field_name("value").is_some_and(|one| is_function(one) || is_wrapped(one));
            let name = node.child_by_field_name("name").filter(|name| holds && name.kind() == "identifier");
            let Some(name) = name else { return };
            let is_alone =
                node.parent().is_some_and(|list| children(list).filter(|one| one.kind() == node.kind()).count() == 1);
            let over = if is_alone { node.parent().map_or(node, exported) } else { node };
            code.add(over, slice(name, text), None, comment_over(over, text), line(node));
        }
        "public_field_definition" | "field_definition" => {
            let name = field(node, "name", text).or_else(|| field(node, "property", text)).unwrap_or_default();
            if node.child_by_field_name("value").is_some_and(is_function) {
                code.add(node, name, owner(node, text), comment_over(node, text), line(node));
            }
        }
        "pair" if node.child_by_field_name("value").is_some_and(is_function) => {
            let (first, last) = lines(node);
            if last - first + 1 >= super::NESTED {
                let name = field(node, "key", text).unwrap_or_default().trim_matches(['"', '\'']);
                code.add(node, name, owner(node, text), comment_over(node, text), line(node));
            }
        }
        _ => {}
    }
}

/// The statement with its `export`.
fn exported(node: Node) -> Node {
    node.parent().filter(|parent| parent.kind() == "export_statement").unwrap_or(node)
}

/// The class of a method, or the constant that holds its object.
fn owner(node: Node, text: &str) -> Option<String> {
    let mut up = node.parent();
    while let Some(here) = up {
        match here.kind() {
            "class_declaration" | "class" | "abstract_class_declaration" | "variable_declarator" => {
                return field(here, "name", text).map(str::to_string);
            }
            "statement_block" | "program" => return None,
            _ => up = here.parent(),
        }
    }
    None
}

fn call(node: Node, text: &str, code: &mut Code) {
    match node.kind() {
        "call_expression" => {
            if let Some(function) = node.child_by_field_name("function") {
                named(function, text, code);
            }
            // A function that goes to another one, such as `lines.map(trim)`.
            node.child_by_field_name("arguments")
                .into_iter()
                .flat_map(children)
                .filter(|one| one.kind() == "identifier")
                .for_each(|one| code.call(None, slice(one, text), line(one)));
        }
        "new_expression" => {
            if let Some(class) = field(node, "constructor", text) {
                code.call(Some(class), "constructor", line(node));
            }
        }
        "jsx_self_closing_element" | "jsx_opening_element" => {
            if let Some(name) = node.child_by_field_name("name").filter(|name| {
                name.kind() != "identifier" || slice(*name, text).starts_with(|first: char| first.is_uppercase())
            }) {
                named(name, text, code);
            }
        }
        "jsx_expression" => {
            children(node)
                .filter(|one| one.kind() == "identifier")
                .for_each(|one| code.call(None, slice(one, text), line(one)));
        }
        _ => {}
    }
}

fn named(function: Node, text: &str, code: &mut Code) {
    match function.kind() {
        "identifier" => code.call(None, slice(function, text), line(function)),
        "member_expression" => {
            if let Some(property) = function.child_by_field_name("property") {
                code.call(field(function, "object", text), slice(property, text), line(property));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{calls, code, items, names};
    use crate::part::Lang;

    #[test]
    fn functions_methods_and_constants_that_hold_a_function() {
        let text = "/** Loads a page. Slow. */\nexport async function load(id) {\n  return id\n}\n\n// Cuts it\nconst cut = (text) => text.split(' ')\n\nexport const Card = memo(() => {\n  const small = () => 1\n  const large = () => {\n    small()\n    return 2\n  }\n  return large\n})\n\nclass Store {\n  constructor() {}\n  save = () => {}\n  /** Reads one. */\n  read() { return 1 }\n}\n\nconst api = {\n  list() { return [] },\n  short: () => 1,\n}\nexport default () => {\n  load(1)\n}\n";
        assert_eq!(
            items(&code(Lang::TypeScript, text)),
            [
                "default 29-31",
                "load 2-4 Loads a page.",
                "cut 7-7 Cuts it",
                "Card 9-16",
                "large 11-14",
                "Store.constructor 19-19",
                "Store.save 20-20",
                "Store.read 22-22 Reads one.",
                "api.list 26-26",
            ]
        );
    }

    #[test]
    fn calls_with_their_object() {
        let text = "function run() {\n  load(1)\n  this.store.save(x)\n  lines.map(trim)\n  new Store()\n  return <Card onClick={open}><b>{text}</b></Card>\n}\n";
        assert_eq!(
            calls(&code(Lang::Tsx, text)),
            [
                "load 2",
                "store.save 3",
                "x 3",
                "lines.map 4",
                "trim 4",
                "Store.constructor 5",
                "Card 6",
                "open 6",
                "text 6"
            ]
        );
    }

    #[test]
    fn names_that_come_from_other_files() {
        let text = "import page, { load as fetch, type Row } from './api'\nimport * as text from './text'\nconst { cut, join: glue } = require('./cut')\nexport { trim as clean } from './trim'\nexport * from './all'\nfunction run() {}\nexport default run\n";
        assert_eq!(
            names(&code(Lang::TypeScript, text)),
            [
                "page = default of ./api",
                "fetch = load of ./api",
                "Row = Row of ./api",
                "text = * of ./text",
                "cut = cut of ./cut",
                "glue = join of ./cut",
                "clean = trim of ./trim",
                "* = * of ./all",
                "default = run of",
            ]
            .map(|line| if line.ends_with(" of") { format!("{line} ") } else { line.to_string() })
        );
    }

    #[test]
    fn a_line_of_the_file_that_is_in_no_function() {
        let code = code(
            Lang::TypeScript,
            "import a from './a'\nconst LIMIT = 4\ninterface Row {\n  id: string\n}\napp.get('/', show)\nfunction show() {\n  return 1\n}\n",
        );
        let loose: Vec<_> = (1..=9).filter(|line| code.is_loose(*line)).collect();
        assert_eq!(loose, [2, 6]);
        assert_eq!(code.at(8).map(|at| code.items[at].name.as_str()), Some("show"));
    }

    #[test]
    fn the_comment_at_the_top_is_about_the_file() {
        let about = |text| code(Lang::TypeScript, text).about;
        assert_eq!(about("// The pages of a space.\nimport a from './a'\n"), "The pages of a space.");
        assert_eq!(about("// The pages.\n\nconst a = 1\n"), "The pages.");
        assert_eq!(about("// Only the constant.\nconst a = 1\n"), "");
    }

    #[test]
    fn a_vue_file_keeps_the_lines_of_its_script() {
        let text = "<template/>\n<script setup lang=\"ts\">\nimport { load } from './api'\nfunction open() {\n  load(1)\n}\n</script>\n";
        let code = code(Lang::Vue, text);
        assert_eq!((items(&code), calls(&code)), (vec!["open 4-6".into()], vec!["load 5".into()]));
    }
}
