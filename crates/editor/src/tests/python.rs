use super::{File, children, command};
use crate::{
    project::{self, Manager, Python},
    toolbox::is_program,
};
use protocol::TestCase;
use std::path::Path;
use tree_sitter::Node;

pub(super) fn discover(file: &File<'_>) -> Vec<TestCase> {
    let name = Path::new(file.path).file_stem().and_then(|name| name.to_str()).unwrap_or_default();
    let usual = name.starts_with("test_") || name.ends_with("_test") || name == "tests";
    if !usual && !file.text.contains("pytest") && !file.text.contains("unittest") {
        return Vec::new();
    }
    let Some(tree) = file.parse(tree_sitter_python::LANGUAGE) else { return Vec::new() };
    let project = Python::around(&file.root.folder_of(file.path), file.root.path());
    let mut finder = Finder { file, command: runner(file, &project), project, cases: Vec::new() };
    finder.visit(tree.root_node(), &[]);
    finder.cases
}

fn runner(file: &File<'_>, project: &Python) -> Vec<String> {
    let environments = crate::root::folders_up(&project.folder, file.root.path());
    let local = environments
        .iter()
        .flat_map(|folder| [folder.join(".venv/bin/python"), folder.join("venv/bin/python")])
        .find(|path| is_program(path));
    let mut parts = match (project.manager, local) {
        (Some(Manager::Poetry), _) => command(["poetry", "run", "pytest"]),
        (Some(Manager::Uv), _) => command(["uv", "run", "pytest"]),
        (Some(Manager::Pipenv), _) => command(["pipenv", "run", "pytest"]),
        (None, Some(python)) => command([&python.to_string_lossy(), "-m", "pytest"]),
        (None, None) => command(["python3", "-m", "pytest"]),
    };
    // One test alone never reaches the coverage that the project asks for.
    if project::pytest_measures_coverage(&project.folder) {
        parts.push("--no-cov".into());
    }
    parts
}

struct Finder<'a> {
    file: &'a File<'a>,
    project: Python,
    command: Vec<String>,
    cases: Vec<TestCase>,
}

impl<'a> Finder<'a> {
    fn visit(&mut self, node: Node<'_>, classes: &[&str]) {
        match node.kind() {
            "function_definition" => {
                let name = self.name(node);
                if name.starts_with("test") {
                    self.add(node, classes, name);
                }
            }
            "class_definition" => self.class(node, classes),
            _ => children(node).into_iter().for_each(|child| self.visit(child, classes)),
        }
    }

    fn class(&mut self, node: Node<'_>, classes: &[&str]) {
        let name = self.name(node);
        let parents = node.child_by_field_name("superclasses").map_or("", |parents| self.file.text_of(parents));
        let Some(body) = node.child_by_field_name("body") else { return };
        let inside: Vec<_> = classes.iter().copied().chain([name]).collect();
        let unittest = parents.contains("TestCase");
        let built = children(body)
            .into_iter()
            .any(|child| child.kind() == "function_definition" && self.name(child) == "__init__");
        if !unittest && (!name.starts_with("Test") || built) {
            return;
        }
        let before = self.cases.len();
        self.visit(body, &inside);
        if self.cases.len() > before {
            self.add(node, classes, name);
            self.cases[before..].rotate_right(1);
        }
    }

    fn name(&self, node: Node<'_>) -> &'a str {
        node.child_by_field_name("name").map_or("", |name| self.file.text_of(name))
    }

    fn add(&mut self, node: Node<'_>, classes: &[&str], name: &str) {
        let parts: Vec<_> = classes.iter().copied().chain([name]).collect();
        let name = parts.join("::");
        let mut command = self.command.clone();
        command.push(format!("{}::{name}", self.file.inside(&self.project.folder)));
        self.cases.push(self.file.case(name, node, &self.project.folder, command));
    }
}

#[cfg(test)]
mod test {
    use super::super::fixture::{Project, names};

    const TEXT: &str = r#"
import pytest

def test_flat(): pass
def helper(): pass

@pytest.mark.parametrize("n", [1, 2])
async def test_many(n): pass

class TestCart:
    def setup_method(self): pass
    def test_add(self): pass
    class TestEmpty:
        def test_total(self): pass

class TestBuilt:
    def __init__(self): pass
    def test_never(self): pass

class Old(unittest.TestCase):
    def testOld(self): pass

class TestNothing: pass

if True:
    def test_conditional(): pass
"#;

    #[test]
    fn finds_functions_classes_and_parametrized_tests() {
        let cases = Project::new(&[]).discover("tests/test_cart.py", TEXT);
        assert_eq!(
            names(&cases),
            [
                ("test_flat", 4),
                ("test_many", 8),
                ("TestCart", 10),
                ("TestCart::test_add", 12),
                ("TestCart::TestEmpty", 13),
                ("TestCart::TestEmpty::test_total", 14),
                ("Old", 20),
                ("Old::testOld", 21),
                ("test_conditional", 26),
            ]
        );
        assert_eq!(cases[3].command, ["python3", "-m", "pytest", "tests/test_cart.py::TestCart::test_add"]);
    }

    #[test]
    fn uses_the_manager_of_the_project() {
        let text = "def test_a(): pass";
        let project = Project::new(&[
            (
                "poetry/pyproject.toml",
                "[tool.poetry]\nname = \"a\"\n[tool.pytest.ini_options]\naddopts = \"--cov=a\"\n",
            ),
            ("uv/pyproject.toml", "[project]\nname = \"b\"\n"),
            ("uv/uv.lock", ""),
            ("pipenv/Pipfile", ""),
        ]);
        let poetry = &project.discover("poetry/tests/test_a.py", text)[0];
        assert_eq!(poetry.command, ["poetry", "run", "pytest", "--no-cov", "tests/test_a.py::test_a"]);
        assert_eq!(poetry.cwd, project.folder("poetry"));
        assert_eq!(project.discover("uv/test_a.py", text)[0].command[..3], ["uv", "run", "pytest"]);
        assert_eq!(project.discover("pipenv/test_a.py", text)[0].command[..3], ["pipenv", "run", "pytest"]);
    }

    #[test]
    fn a_local_environment_runs_its_own_pytest() {
        let project = Project::new(&[("pytest.ini", "")]);
        let python = project.root.path().join(".venv/bin/python");
        crate::toolbox::write_program(&python, "");
        let case = &project.discover("test_a.py", "def test_a(): pass")[0];
        assert_eq!(case.command, [&*python.to_string_lossy(), "-m", "pytest", "test_a.py::test_a"]);
    }

    #[test]
    fn a_normal_module_has_no_test() {
        assert!(Project::new(&[]).discover("src/app.py", "def test_connection(): pass").is_empty());
    }
}
