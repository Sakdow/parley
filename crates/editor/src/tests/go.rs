use super::{File, children, command, escape_regex};
use crate::project::folder_with;
use protocol::TestCase;
use tree_sitter::Node;

pub(super) fn discover(file: &File<'_>) -> Vec<TestCase> {
    if !file.path.ends_with("_test.go") {
        return Vec::new();
    }
    let Some(tree) = file.parse(tree_sitter_go::LANGUAGE) else { return Vec::new() };
    let folder = file.root.folder_of(file.path);
    let module = folder_with(&["go.mod"], &folder, file.root.path()).unwrap_or_else(|| folder.clone());
    let package = match folder.strip_prefix(&module) {
        Ok(inside) if !inside.as_os_str().is_empty() => format!("./{}", inside.display()),
        _ => ".".to_owned(),
    };
    let mut start = command(["go", "test", "-count=1"]);
    let tags = build_tags(file.text);
    if !tags.is_empty() {
        start.push(format!("-tags={}", tags.join(",")));
    }
    let mut cases = Vec::new();
    let mut add = |node: Node<'_>, names: &[String]| {
        let pattern: Vec<_> = names.iter().flat_map(|name| name.split('/')).map(exact).collect();
        let mut command = start.clone();
        command.extend(["-run".into(), pattern.join("/"), package.clone()]);
        cases.push(file.case(names.join("/"), node, &module, command));
    };
    for node in children(tree.root_node()).into_iter().filter(|node| node.kind() == "function_declaration") {
        let name = node.child_by_field_name("name").map_or("", |name| file.text_of(name));
        let parameters = node.child_by_field_name("parameters").map_or("", |parameters| file.text_of(parameters));
        let is_test = (is_test_name(name, "Test") && parameters.contains("testing.T"))
            || (is_test_name(name, "Fuzz") && parameters.contains("testing.F"))
            || (is_test_name(name, "Example") && parameters == "()");
        if is_test && name != "TestMain" {
            let mut names = vec![name.to_owned()];
            add(node, &names);
            if let Some(body) = node.child_by_field_name("body") {
                subtests(file, body, &mut names, &mut add);
            }
        }
    }
    cases
}

fn subtests(file: &File<'_>, node: Node<'_>, names: &mut Vec<String>, add: &mut impl FnMut(Node<'_>, &[String])) {
    match (node.kind() == "call_expression").then(|| run_name(file, node)).flatten() {
        Some(Some(name)) => {
            names.push(name);
            add(node, names);
            children(node).into_iter().for_each(|child| subtests(file, child, names, add));
            names.pop();
        }
        // Nobody can name the tests inside a group whose name comes from the run.
        Some(None) => {}
        None => children(node).into_iter().for_each(|child| subtests(file, child, names, add)),
    }
}

/// The name in `t.Run("name", …)`. `Some(None)` if the name is not a literal.
fn run_name(file: &File<'_>, call: Node<'_>) -> Option<Option<String>> {
    let function = call.child_by_field_name("function").filter(|node| node.kind() == "selector_expression")?;
    let arguments = children(call.child_by_field_name("arguments")?);
    if file.text_of(function.child_by_field_name("field")?) != "Run" || arguments.len() != 2 {
        return None;
    }
    let text = file.text_of(arguments[0]);
    Some(match arguments[0].kind() {
        "interpreted_string_literal" => serde_json::from_str(text).ok(),
        "raw_string_literal" => Some(text.trim_matches('`').to_owned()),
        _ => None,
    })
}

fn is_test_name(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|rest| !rest.starts_with(char::is_lowercase))
}

/// Go replaces the spaces of a name before it compares.
fn exact(name: &str) -> String {
    format!("^{}$", escape_regex(&name.replace(char::is_whitespace, "_")))
}

/// The tags that the file asks for, for example `integration`. The system and the version of Go set the others.
fn build_tags(text: &str) -> Vec<&str> {
    const BUILT_IN: &[&str] = &[
        "linux", "darwin", "windows", "unix", "freebsd", "amd64", "arm64", "386", "arm", "cgo", "race", "gc", "ignore",
    ];
    let head = text.lines().take_while(|line| !line.starts_with("package "));
    let Some(line) = head.into_iter().find_map(|line| line.strip_prefix("//go:build ")) else { return Vec::new() };
    let mut tags: Vec<_> = line
        .split(|c: char| c.is_whitespace() || "()&|".contains(c))
        .filter(|tag| !tag.is_empty() && !tag.starts_with('!') && !tag.starts_with("go1") && !BUILT_IN.contains(tag))
        .collect();
    tags.dedup();
    tags
}

#[cfg(test)]
mod test {
    use super::super::fixture::{Project, names};
    use super::*;

    const TEXT: &str = r#"package cart

func TestAdd(t *testing.T) {
	t.Run("two items (a+b)", func(t *testing.T) {
		t.Run(`raw`, check)
	})
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) { t.Run("hidden", check) })
	}
	t.Run("a/b", check)
	cmd.Run("not a test")
}
func Testify(t *testing.T) {}
func TestMain(m *testing.M) {}
func TestHelper(a int) {}
func FuzzParse(f *testing.F) {}
func ExampleCart() {}
func (s *Suite) TestMethod() {}
"#;

    #[test]
    fn finds_tests_and_literal_subtests() {
        let project = Project::new(&[("go.mod", "module demo")]);
        let cases = project.discover("pkg/cart/cart_test.go", TEXT);
        assert_eq!(
            names(&cases),
            [
                ("TestAdd", 3),
                ("TestAdd/two items (a+b)", 4),
                ("TestAdd/two items (a+b)/raw", 5),
                ("TestAdd/a/b", 10),
                ("FuzzParse", 16),
                ("ExampleCart", 17),
            ]
        );
        let run = |index: usize| cases[index].command[4].as_str();
        assert_eq!(cases[0].command, ["go", "test", "-count=1", "-run", "^TestAdd$", "./pkg/cart"]);
        assert_eq!(run(1), r"^TestAdd$/^two_items_\(a\+b\)$");
        assert_eq!(run(3), "^TestAdd$/^a$/^b$");
    }

    #[test]
    fn runs_in_the_nearest_module() {
        let project = Project::new(&[("go.mod", ""), ("tools/go.mod", "")]);
        let case = &project.discover("tools/a_test.go", "package a\nfunc TestA(t *testing.T) {}")[0];
        assert_eq!((case.cwd.as_str(), case.command[5].as_str()), (project.folder("tools").as_str(), "."));
        assert!(project.discover("a.go", TEXT).is_empty());
    }

    #[test]
    fn passes_the_build_tags_of_the_file() {
        let text = "// doc\n\n//go:build integration && linux && !slow\n\npackage a\nfunc TestA(t *testing.T) {}";
        let case = &Project::new(&[]).discover("a_test.go", text)[0];
        assert_eq!(case.command[3], "-tags=integration");
        assert!(build_tags("package a\n//go:build late").is_empty());
    }
}
