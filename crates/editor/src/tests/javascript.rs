use super::{File, children, command, escape_regex};
use crate::{
    project::{Package, folder_with},
    toolbox::in_repository,
};
use protocol::TestCase;
use std::path::{Path, PathBuf};
use tree_sitter::Node;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Runner {
    Vitest,
    Jest,
    Node,
}

const CONFIGS: [(Runner, &[&str]); 2] = [
    (
        Runner::Vitest,
        &["vitest.config.ts", "vitest.config.js", "vitest.config.mts", "vitest.config.mjs", "vitest.workspace.ts"],
    ),
    (Runner::Jest, &["jest.config.js", "jest.config.ts", "jest.config.cjs", "jest.config.mjs", "jest.config.json"]),
];

pub(super) fn discover(file: &File<'_>) -> Vec<TestCase> {
    let Some((runner, folder)) = runner(file) else { return Vec::new() };
    let typescript = tree_sitter_typescript::LANGUAGE_TYPESCRIPT;
    let tree = match Path::new(file.path).extension().and_then(|extension| extension.to_str()) {
        Some("ts" | "mts" | "cts") => file.parse(typescript),
        Some("tsx") => file.parse(tree_sitter_typescript::LANGUAGE_TSX),
        _ => file.parse(tree_sitter_javascript::LANGUAGE),
    };
    let Some(tree) = tree else { return Vec::new() };
    let mut finder = Finder { file, runner, folder, cases: Vec::new() };
    finder.visit(tree.root_node(), &mut Vec::new());
    finder.cases
}

/// The runner of the file and the folder where it runs: from the imports, then from the nearest package.
fn runner(file: &File<'_>) -> Option<(Runner, PathBuf)> {
    let root = file.root.path();
    let folder = file.root.folder_of(file.path);
    let imports = |module: &str| ['"', '\''].iter().any(|quote| file.text.contains(&format!("{quote}{module}{quote}")));
    if imports("@playwright/test") {
        return None;
    }
    let packages = Package::around(&folder, root);
    let home = packages.first().map_or(root, |package| &package.folder).to_path_buf();
    let of = |runner: Runner| {
        let (_, files) = CONFIGS.iter().find(|(owner, _)| *owner == runner)?;
        let name = if runner == Runner::Vitest { "vitest" } else { "jest" };
        let nearest = packages.iter().find(|package| package.depends_on(name) || package.has(name));
        let config = folder_with(files, &folder, root);
        (config.is_some() || nearest.is_some()).then(|| config.unwrap_or_else(|| home.clone()))
    };
    if imports("node:test") {
        return Some((Runner::Node, home));
    }
    if imports("vitest") {
        return Some((Runner::Vitest, of(Runner::Vitest).unwrap_or(home)));
    }
    if imports("@jest/globals") {
        return Some((Runner::Jest, of(Runner::Jest).unwrap_or(home)));
    }
    let name = Path::new(file.path).file_name()?.to_str()?;
    if !name.contains(".test.") && !name.contains(".spec.") && !file.path.contains("__tests__/") {
        return None;
    }
    [Runner::Vitest, Runner::Jest].into_iter().find_map(|runner| Some((runner, of(runner)?)))
}

/// The name of a test or of a group.
#[derive(Clone)]
struct Title {
    shown: String,
    /// A regular expression for the runner. `.*` stands for each part that only the run knows.
    pattern: String,
}

struct Finder<'a> {
    file: &'a File<'a>,
    runner: Runner,
    folder: PathBuf,
    cases: Vec<TestCase>,
}

struct Callee<'a> {
    group: bool,
    /// The name is a template that the runner fills for each row.
    each: bool,
    skipped: bool,
    name: &'a str,
}

impl Finder<'_> {
    fn visit(&mut self, node: Node<'_>, groups: &mut Vec<Title>) {
        let found = (node.kind() == "call_expression").then(|| self.read(node)).flatten();
        let Some((group, title)) = found else {
            for child in children(node) {
                self.visit(child, groups);
            }
            return;
        };
        groups.push(title.clone().unwrap_or(Title { shown: "…".into(), pattern: ".*".into() }));
        let before = self.cases.len();
        if let Some(arguments) = node.child_by_field_name("arguments") {
            children(arguments).into_iter().for_each(|child| self.visit(child, groups));
        }
        // A group without a test of its own has nothing to run.
        if title.is_some() && (!group || self.cases.len() > before) {
            let shown = groups.iter().map(|title| title.shown.as_str()).collect::<Vec<_>>().join(" > ");
            // Vitest 5 writes ` > ` between the names, and the versions before it write a space.
            let between = if self.runner == Runner::Vitest { "( > | )" } else { " " };
            let pattern = groups.iter().map(|title| title.pattern.as_str()).collect::<Vec<_>>().join(between);
            let command = self.command(&if group { format!("^{pattern} ") } else { format!("^{pattern}$") });
            self.cases.insert(before, self.file.case(shown, node, &self.folder, command));
        }
        groups.pop();
    }

    /// Whether the call is a group, and its name if the text gives it.
    fn read(&self, call: Node<'_>) -> Option<(bool, Option<Title>)> {
        let arguments = call.child_by_field_name("arguments").filter(|node| node.kind() == "arguments")?;
        let callee = self.callee(call.child_by_field_name("function")?)?;
        let first = *children(arguments).first()?;
        if callee.skipped {
            return None;
        }
        let title = match first.kind() {
            "string" => Some(self.literal(first, callee.each)),
            "template_string" => Some(self.template(first, callee.each)),
            // A class or a function gives its name to the group.
            "identifier" | "member_expression" if callee.group && self.runner != Runner::Node => {
                let shown = self.file.text_of(first).to_owned();
                let name = shown.trim_end_matches(".name").to_owned();
                Some(Title { pattern: if name.contains('.') { ".*".into() } else { escape_regex(&name) }, shown: name })
            }
            _ => None,
        };
        let has_body = children(arguments).len() > 1;
        (has_body || title.is_some()).then_some((callee.group, title)).filter(|_| callee.name != "t" || has_body)
    }

    fn callee(&self, node: Node<'_>) -> Option<Callee<'_>> {
        match node.kind() {
            "identifier" => {
                let name = self.file.text_of(node);
                // `xit` and `fdescribe` are the same calls, skipped or alone.
                let group = match name.strip_prefix(['x', 'f']).unwrap_or(name) {
                    "describe" | "suite" => true,
                    "it" | "test" => false,
                    // The argument of a test of `node:test` makes the inner tests.
                    "t" if name == "t" && self.runner == Runner::Node => false,
                    _ => return None,
                };
                Some(Callee { group, each: false, skipped: false, name })
            }
            "member_expression" => {
                let mut callee = self.callee(node.child_by_field_name("object")?)?;
                match self.file.text_of(node.child_by_field_name("property")?) {
                    "each" | "for" => callee.each = true,
                    "todo" => callee.skipped = true,
                    "only" | "skip" | "concurrent" | "sequential" | "shuffle" | "fails" | "failing" | "skipIf"
                    | "runIf" | "test" => {}
                    "describe" => callee.group = true,
                    _ => return None,
                }
                Some(callee)
            }
            // `it.each(table)` and `it.skipIf(condition)` give the function that takes the name.
            "call_expression" => {
                let inner = node.child_by_field_name("function").filter(|node| node.kind() == "member_expression")?;
                let property = self.file.text_of(inner.child_by_field_name("property")?);
                matches!(property, "each" | "for" | "skipIf" | "runIf").then(|| self.callee(inner)).flatten()
            }
            _ => None,
        }
    }

    fn literal(&self, node: Node<'_>, each: bool) -> Title {
        let text: String = children(node)
            .into_iter()
            .map(|part| match part.kind() {
                "escape_sequence" => unescape(self.file.text_of(part)),
                _ => self.file.text_of(part).to_owned(),
            })
            .collect();
        Title { pattern: pattern(&text, each), shown: text }
    }

    fn template(&self, node: Node<'_>, each: bool) -> Title {
        let source = self.file.text_of(node);
        let (mut shown, mut regex) = (String::new(), String::new());
        let mut add = |text: &str| {
            shown.push_str(text);
            regex.push_str(&pattern(text, each));
        };
        let mut last = node.start_byte() + 1;
        let mut holes = Vec::new();
        for part in children(node) {
            if part.kind() == "template_substitution" {
                add(&self.file.text[last..part.start_byte()]);
                holes.push(part.byte_range());
                add("\u{0}");
                last = part.end_byte();
            }
        }
        add(self.file.text[last..node.end_byte()].trim_end_matches('`'));
        if holes.is_empty() {
            let text = source.trim_matches('`').to_owned();
            return Title { pattern: pattern(&text, each), shown: text };
        }
        for hole in holes {
            shown = shown.replacen('\u{0}', &self.file.text[hole], 1);
        }
        Title { shown, pattern: regex.replace('\u{0}', ".*") }
    }

    fn command(&self, pattern: &str) -> Vec<String> {
        let file = self.file.inside(&self.folder);
        let program = |name: &str| {
            let found = in_repository(name, &self.folder, self.file.root.path());
            let path = found.map(|path| path.strip_prefix(&self.folder).map(Path::to_path_buf).unwrap_or(path));
            path.unwrap_or_else(|| Path::new("node_modules/.bin").join(name)).to_string_lossy().into_owned()
        };
        match self.runner {
            Runner::Vitest => command([
                &program("vitest"),
                "run",
                &file,
                "--coverage.enabled=false",
                "-t",
                &pattern.replacen('^', "^\\s*", 1),
            ]),
            Runner::Jest => command([&program("jest"), "--coverage=false", "--runTestsByPath", &file, "-t", pattern]),
            Runner::Node => {
                let packages = Package::around(&self.folder, self.file.root.path());
                let loader = !file.ends_with("js") && packages.iter().any(|package| package.depends_on("tsx"));
                let mut parts = command(["node"]);
                if loader {
                    parts.extend(command(["--import", "tsx"]));
                }
                parts.extend(command(["--test", "--test-name-pattern", pattern.trim_end_matches(' '), &file]));
                parts
            }
        }
    }
}

/// A regular expression that matches the name of a test. The table functions fill `%s`, `$name` and `$#`.
fn pattern(text: &str, each: bool) -> String {
    if !each {
        return escape_regex(text);
    }
    let mut result = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['%', '$']) {
        result.push_str(&escape_regex(&rest[..at]));
        let sign = &rest[at..at + 1];
        let after = &rest[at + 1..];
        let length = match sign {
            "%" if after.starts_with('%') => {
                result.push('%');
                rest = &after[1..];
                continue;
            }
            "%" => after.chars().next().filter(|c| "sdifjopc#$".contains(*c)).map_or(0, char::len_utf8),
            _ => {
                let name =
                    after.len() - after.trim_start_matches(|c: char| c.is_alphanumeric() || "_.".contains(c)).len();
                if after.starts_with('#') { 1 } else { name }
            }
        };
        result.push_str(&if length == 0 { escape_regex(sign) } else { ".*".to_owned() });
        rest = &after[length..];
    }
    result + &escape_regex(rest)
}

fn unescape(sequence: &str) -> String {
    let body = &sequence[1..];
    let code = |hex: &str| u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).map(String::from);
    match body.chars().next() {
        Some('n') => "\n".into(),
        Some('t') => "\t".into(),
        Some('r') => "\r".into(),
        Some('u' | 'x') => code(body[1..].trim_matches(['{', '}'])).unwrap_or_default(),
        _ => body.to_owned(),
    }
}

#[cfg(test)]
mod test {
    use super::super::fixture::{Project, names};
    use super::*;

    const VITEST: (&str, &str) = ("package.json", r#"{"devDependencies": {"vitest": "5"}}"#);
    const JEST: (&str, &str) = ("package.json", r#"{"devDependencies": {"jest": "30"}}"#);

    fn filter(case: &TestCase) -> &str {
        case.command.last().unwrap()
    }

    #[test]
    fn finds_nested_tests_with_their_full_name() {
        let text = r#"
import { describe, it, expect } from "vitest";
describe("cart", () => {
  describe('with (2) items', () => {
    it("adds $1.50", async () => { expect(1).toBe(1) });
    it.skip("it's \"quoted\"", () => {});
  });
  test.concurrent(`plain`, () => {});
});
"#;
        let cases = Project::new(&[VITEST]).discover("src/cart.ts", text);
        assert_eq!(
            names(&cases),
            [
                ("cart", 3),
                ("cart > with (2) items", 4),
                ("cart > with (2) items > adds $1.50", 5),
                ("cart > with (2) items > it's \"quoted\"", 6),
                ("cart > plain", 8),
            ]
        );
        assert_eq!(filter(&cases[2]), r"^\s*cart( > | )with \(2\) items( > | )adds \$1\.50$");
        assert_eq!(filter(&cases[1]), r"^\s*cart( > | )with \(2\) items ");
        assert_eq!(cases[0].command[..3], ["node_modules/.bin/vitest", "run", "src/cart.ts"]);
    }

    #[test]
    fn a_table_matches_all_its_rows() {
        let text = r#"
import { it, describe } from "vitest";
it.each([[1, 2]])("adds %i + %i (100%%)", () => {});
it.each`
  a | b
  ${1} | ${2}
`("gives $a.b for $# and 5$", () => {});
describe.each(rows)("$name shop", () => { it("opens", () => {}) });
it.for([1])("for %s", () => {});
"#;
        let cases = Project::new(&[VITEST]).discover("a.test.ts", text);
        let filters: Vec<_> = cases.iter().map(|case| filter(case).trim_start_matches(r"^\s*")).collect();
        assert_eq!(
            filters,
            [r"adds .* \+ .* \(100%\)$", r"gives .* for .* and 5\$$", ".* shop ", ".* shop( > | )opens$", "for .*$"]
        );
        assert_eq!(cases[3].name, "$name shop > opens");
    }

    #[test]
    fn a_name_that_only_the_run_knows() {
        let text = r#"
describe(Cart, () => { it("works", () => {}) });
describe(`v${version} api`, () => { it(`returns ${status.ok}`, () => {}) });
for (const name of names) { it(name, () => {}) }
it.todo("later");
it("no body");
fdescribe("off", () => { fit("alone", () => {}) });
"#;
        let cases = Project::new(&[JEST]).discover("a.spec.js", text);
        assert_eq!(
            names(&cases),
            [
                ("Cart", 2),
                ("Cart > works", 2),
                ("v${version} api", 3),
                ("v${version} api > returns ${status.ok}", 3),
                ("no body", 6),
                ("off", 7),
                ("off > alone", 7),
            ]
        );
        assert_eq!(filter(&cases[3]), "^v.* api returns .*$");
    }

    #[test]
    fn jest_runs_in_the_package_of_the_file() {
        let project = Project::new(&[
            ("package.json", r#"{"devDependencies": {"jest": "30"}}"#),
            ("packages/a/package.json", "{}"),
            ("packages/b/jest.config.js", ""),
        ]);
        let text = "test('x', () => {})";
        let a = &project.discover("packages/a/src/a.test.js", text)[0];
        assert_eq!(a.cwd, project.folder("packages/a"));
        assert_eq!(
            a.command,
            ["node_modules/.bin/jest", "--coverage=false", "--runTestsByPath", "src/a.test.js", "-t", "^x$"]
        );
        assert_eq!(project.discover("packages/b/b.test.js", text)[0].cwd, project.folder("packages/b"));
    }

    #[test]
    fn node_runs_its_own_tests() {
        let text = "import test from 'node:test';\ntest('outer', async (t) => { await t.test('inner', () => {}); });";
        let project = Project::new(&[("package.json", r#"{"devDependencies": {"tsx": "4", "vitest": "5"}}"#)]);
        let cases = project.discover("a.ts", text);
        assert_eq!(names(&cases), [("outer", 2), ("outer > inner", 2)]);
        let expected = ["node", "--import", "tsx", "--test", "--test-name-pattern", "^outer inner$", "a.ts"];
        assert_eq!(cases[1].command, expected);
        assert_eq!(project.discover("a.mjs", text)[0].command[1], "--test");
    }

    #[test]
    fn other_files_have_no_test() {
        let project = Project::new(&[JEST]);
        assert!(project.discover("src/a.js", "test('x', () => {})").is_empty());
        assert!(
            project
                .discover("e2e/a.spec.js", "import { test } from '@playwright/test'; test('x', () => {})")
                .is_empty()
        );
        assert!(project.discover("a.test.js", "/x/.test('y'); other.it('z', () => {}); it()").is_empty());
        assert!(Project::new(&[]).discover("a.test.js", "test('x', () => {})").is_empty());
    }
}
