use super::{File, children, command};
use crate::project::cargo_package;
use protocol::TestCase;
use std::path::{Component, Path, PathBuf};
use tree_sitter::Node;

pub(super) fn discover(file: &File<'_>) -> Vec<TestCase> {
    let Some(target) = Target::of(file) else { return Vec::new() };
    let Some(tree) = file.parse(tree_sitter_rust::LANGUAGE) else { return Vec::new() };
    let mut finder = Finder { file, target, cases: Vec::new() };
    finder.visit(tree.root_node(), &mut Vec::new());
    finder.cases
}

/// The part of a package that holds the file.
struct Target {
    package: PathBuf,
    arguments: Vec<String>,
    modules: Vec<String>,
}

impl Target {
    fn of(file: &File<'_>) -> Option<Self> {
        let (package, manifest) = cargo_package(&file.root.folder_of(file.path), file.root.path())?;
        let path = file.root.absolute(file.path).strip_prefix(&package).ok()?.to_path_buf();
        let name = manifest.get("package")?.get("name")?.as_str()?.to_owned();
        let target =
            |arguments: Vec<String>, modules: Vec<String>| Some(Self { package: package.clone(), arguments, modules });
        let declared = |kind: &str| {
            let targets = manifest.get(kind)?.as_array()?;
            let mine = targets
                .iter()
                .find(|target| target.get("path").and_then(|path| path.as_str()).map(Path::new) == Some(&path))?;
            Some(mine.get("name")?.as_str()?.to_owned())
        };
        let library =
            manifest.get("lib").and_then(|lib| lib.get("path")).and_then(|path| path.as_str()).unwrap_or("src/lib.rs");
        if path == Path::new(library) {
            return target(command(["--lib"]), Vec::new());
        }
        for (kind, option) in [("bin", "--bin"), ("test", "--test"), ("example", "--example")] {
            if let Some(name) = declared(kind) {
                return target(command([option, &name]), Vec::new());
            }
        }
        let parts: Vec<_> = path
            .with_extension("")
            .components()
            .filter_map(|part| match part {
                Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        let names: Vec<_> = parts.iter().map(String::as_str).collect();
        match names.as_slice() {
            ["src", "main"] => target(command(["--bin", &name]), Vec::new()),
            ["src", "bin", name] => target(command(["--bin", name]), Vec::new()),
            ["src", "bin", name, inside @ ..] => target(command(["--bin", name]), modules(inside)),
            ["src", inside @ ..] if package.join(library).exists() => target(command(["--lib"]), modules(inside)),
            ["src", inside @ ..] => target(command(["--bin", &name]), modules(inside)),
            ["tests", name] => target(command(["--test", name]), Vec::new()),
            ["tests", name, inside @ ..] if package.join("tests").join(name).join("main.rs").exists() => {
                target(command(["--test", name]), modules(inside))
            }
            ["examples", name] => target(command(["--example", name]), Vec::new()),
            _ => None,
        }
    }
}

/// `a/mod.rs` and `main.rs` give the name of their folder.
fn modules(parts: &[&str]) -> Vec<String> {
    let parts = match parts.split_last() {
        Some((&("mod" | "main"), folder)) => folder,
        _ => parts,
    };
    parts.iter().map(|part| (*part).to_owned()).collect()
}

struct Finder<'a> {
    file: &'a File<'a>,
    target: Target,
    cases: Vec<TestCase>,
}

#[derive(Default)]
struct Marks {
    test: bool,
    /// The macro makes several tests under the name of the function.
    cases: bool,
    ignored: bool,
}

impl Finder<'_> {
    fn visit(&mut self, node: Node<'_>, modules: &mut Vec<String>) {
        let mut marks = Marks::default();
        for child in children(node) {
            match child.kind() {
                "attribute_item" => {
                    self.mark(child, &mut marks);
                    continue;
                }
                "line_comment" | "block_comment" => continue,
                "function_item" if marks.test => self.add(child, modules, &marks),
                "mod_item" => {
                    if let (Some(name), Some(body)) =
                        (child.child_by_field_name("name"), child.child_by_field_name("body"))
                    {
                        modules.push(self.file.text_of(name).to_owned());
                        self.visit(body, modules);
                        modules.pop();
                    }
                }
                _ => {}
            }
            marks = Marks::default();
        }
    }

    fn mark(&self, attribute: Node<'_>, marks: &mut Marks) {
        let text = self.file.text_of(attribute).trim_start_matches(['#', '[', ' ']);
        let path = text.split(['(', ']', '=', ' ']).next().unwrap_or_default();
        match path.rsplit("::").next().unwrap_or_default() {
            "test" => marks.test = true,
            "rstest" | "test_case" | "test_matrix" | "parameterized" => (marks.test, marks.cases) = (true, true),
            "ignore" => marks.ignored = true,
            _ => {}
        }
    }

    fn add(&mut self, node: Node<'_>, modules: &[String], marks: &Marks) {
        let Some(name) = node.child_by_field_name("name") else { return };
        let inside: Vec<_> = modules.iter().map(String::as_str).chain([self.file.text_of(name)]).collect();
        let shown = inside.join("::");
        let full = self.target.modules.iter().map(String::as_str).chain(inside).collect::<Vec<_>>().join("::");
        let mut parts = command(["cargo", "test"]);
        parts.extend(self.target.arguments.clone());
        parts.push("--".into());
        if !marks.cases {
            parts.push("--exact".into());
        }
        if marks.ignored {
            parts.push("--include-ignored".into());
        }
        parts.push(full);
        self.cases.push(self.file.case(shown, node, &self.target.package, parts));
    }
}

#[cfg(test)]
mod test {
    use super::super::fixture::{Project, names};

    const TEXT: &str = r#"
fn add() {}
#[cfg(test)]
mod tests {
    use super::*;
    /// Doc.
    #[test]
    fn adds() {}
    #[tokio::test(flavor = "multi_thread")]
    // why
    #[ignore = "slow"]
    async fn waits() {}
    #[rstest]
    #[case(1)]
    fn many(#[case] n: u32) {}
    #[inline]
    fn helper() {}
    mod deep { #[test] fn down() {} }
}
"#;

    fn project() -> Project {
        Project::new(&[
            ("Cargo.toml", "[workspace]\nmembers = [\"a\"]\n"),
            ("a/Cargo.toml", "[package]\nname = \"demo\"\n[[test]]\nname = \"all\"\npath = \"tests/all/entry.rs\"\n"),
            ("a/src/lib.rs", ""),
            ("b/Cargo.toml", "[package]\nname = \"tool\"\n"),
            ("b/tests/it/main.rs", ""),
        ])
    }

    fn tail(path: &str) -> Option<String> {
        let cases = project().discover(path, "#[test] fn x() {}");
        cases.first().map(|case| case.command[2..].join(" "))
    }

    #[test]
    fn finds_the_tests_of_each_module() {
        let project = project();
        let cases = project.discover("a/src/shop/cart.rs", TEXT);
        assert_eq!(
            names(&cases),
            [("tests::adds", 8), ("tests::waits", 12), ("tests::many", 15), ("tests::deep::down", 18)]
        );
        assert_eq!(cases[0].command, ["cargo", "test", "--lib", "--", "--exact", "shop::cart::tests::adds"]);
        assert_eq!(cases[1].command[4..], ["--exact", "--include-ignored", "shop::cart::tests::waits"]);
        assert_eq!(cases[2].command[4..], ["shop::cart::tests::many"]);
        assert_eq!(cases[0].cwd, project.folder("a"));
    }

    #[test]
    fn each_file_belongs_to_its_target() {
        assert_eq!(tail("a/src/lib.rs").as_deref(), Some("--lib -- --exact x"));
        assert_eq!(tail("a/src/shop/mod.rs").as_deref(), Some("--lib -- --exact shop::x"));
        assert_eq!(tail("a/src/main.rs").as_deref(), Some("--bin demo -- --exact x"));
        assert_eq!(tail("a/src/bin/other.rs").as_deref(), Some("--bin other -- --exact x"));
        assert_eq!(tail("a/tests/flow.rs").as_deref(), Some("--test flow -- --exact x"));
        assert_eq!(tail("a/tests/all/entry.rs").as_deref(), Some("--test all -- --exact x"));
        assert_eq!(tail("b/src/shop.rs").as_deref(), Some("--bin tool -- --exact shop::x"));
        assert_eq!(tail("b/tests/it/cart.rs").as_deref(), Some("--test it -- --exact cart::x"));
        assert_eq!(tail("a/tests/common/mod.rs"), None);
        assert_eq!(tail("loose.rs"), None);
    }
}
