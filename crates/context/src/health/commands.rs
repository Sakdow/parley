use super::paths::Paths;
use crate::tree::Tree;
use protocol::Finding;
use std::{collections::HashSet, fs, path::Path};

/// Programs that a Python environment often has without a line in `pyproject.toml`.
const PYTHON_TOOLS: &[&str] = &[
    "python",
    "python3",
    "pip",
    "pytest",
    "py.test",
    "ruff",
    "mypy",
    "black",
    "isort",
    "flake8",
    "pylint",
    "coverage",
    "pre-commit",
    "tox",
    "nox",
    "bandit",
    "pyright",
    "ipython",
    "jupyter",
    "twine",
    "build",
    "poe",
    "task",
    "invoke",
    "sphinx-build",
    "django-admin",
    "pip-audit",
    "pip-compile",
];
const INTERPRETERS: &[&str] = &[
    "python", "python3", "node", "bash", "sh", "zsh", "source", "tsx", "ts-node", "deno", "bats", "ruby", "perl", "php",
];

/// The commands that the files of the repository declare.
#[derive(Debug, Default)]
pub(super) struct Commands {
    scripts: HashSet<String>,
    /// `None` if a Makefile builds the names of its targets, so the app cannot know them.
    targets: Option<HashSet<String>>,
    patterns: Vec<(String, String)>,
    recipes: Option<HashSet<String>>,
    python: Option<HashSet<String>>,
}

impl Commands {
    pub fn read(root: &Path, tree: &Tree) -> Self {
        let mut commands = Self { targets: Some(HashSet::new()), recipes: Some(HashSet::new()), ..Self::default() };
        for file in &tree.files {
            let name = file.rsplit('/').next().unwrap_or(file);
            let load = || fs::read_to_string(root.join(file)).unwrap_or_default();
            match name {
                "package.json" => commands.package(&load()),
                "Makefile" | "makefile" | "GNUmakefile" => commands.makefile(&load()),
                "justfile" | "Justfile" | ".justfile" => commands.justfile(&load()),
                "pyproject.toml" => commands.pyproject(&load()),
                name if name.ends_with(".mk") => commands.makefile(&load()),
                _ => {}
            }
        }
        commands
    }

    /// The commands of a text that do not exist.
    /// `page` is the complete rule. It can contain the command that builds a program.
    pub fn check(&self, text: &str, page: &str, bases: &[&str], paths: &Paths) -> Vec<Finding> {
        let text = text.trim().trim_start_matches("$ ").trim_start_matches("> ");
        if text.starts_with('#') {
            return Vec::new();
        }
        let text = text.split(" #").next().unwrap_or(text);
        text.split(['|', ';', '&'])
            .filter_map(|part| {
                let words: Vec<&str> = part.split_whitespace().skip_while(|word| is_prefix(word)).collect();
                self.one(&words, bases, paths)
            })
            .filter(|finding| !matches!(finding, Finding::MissingCommand { name } if is_built(name, page)))
            .collect()
    }

    fn one(&self, words: &[&str], bases: &[&str], paths: &Paths) -> Option<Finding> {
        let (program, rest) = words.split_first()?;
        let missing = |name: String| Some(Finding::MissingCommand { name });
        match *program {
            "npm" | "pnpm" | "yarn" | "bun" => {
                let script = match rest.iter().position(|word| ["run", "run-script"].contains(word)) {
                    Some(at) => rest[at + 1..].iter().find(|word| !word.starts_with('-')).copied(),
                    None => rest.first().copied().filter(|word| *word == "test" && *program != "bun"),
                }?;
                let file = *program == "bun" && script.contains(['.', '/']);
                let known = self.scripts.contains(script) || file || !is_name(script);
                if known { None } else { missing(format!("{program} run {script}")) }
            }
            "make" => {
                let targets = self.targets.as_ref()?;
                if rest.iter().any(|word| word.starts_with('-')) {
                    return None;
                }
                let gone = rest.iter().take_while(|word| is_name(word)).find(|word| {
                    let fits = |(start, end): &(String, String)| {
                        word.starts_with(start.as_str()) && word.ends_with(end.as_str())
                    };
                    !targets.contains(**word) && !self.patterns.iter().any(fits)
                })?;
                missing(format!("make {gone}"))
            }
            "just" => {
                let recipes = self.recipes.as_ref().filter(|recipes| !recipes.is_empty())?;
                let recipe = rest.first().filter(|word| is_name(word) && !recipes.contains(**word))?;
                missing(format!("just {recipe}"))
            }
            "poetry" | "uv" | "pdm" | "hatch" | "rye" => {
                let (name, arguments) = rest.strip_prefix(&["run"])?.split_first()?;
                if INTERPRETERS.contains(name) || PYTHON_TOOLS.contains(name) {
                    return self.one(&[&[*name], arguments].concat(), bases, paths);
                }
                let known = self.python.as_ref()?;
                let gone = is_name(name) && !known.contains(&plain(name));
                if gone { missing(format!("{program} run {name}")) } else { None }
            }
            program if INTERPRETERS.contains(&program) => {
                let file = rest.first().filter(|word| !word.starts_with('-'))?;
                paths.missing_argument(file, bases).map(|name| Finding::MissingFile { name })
            }
            program if program.starts_with("./") => {
                if paths.missing_program(program, bases) {
                    missing(program.to_string())
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn package(&mut self, text: &str) {
        let json: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
        self.scripts.extend(json["scripts"].as_object().into_iter().flatten().map(|(name, _)| name.clone()));
    }

    fn makefile(&mut self, text: &str) {
        let Some(targets) = &mut self.targets else { return };
        let mut dynamic = false;
        for line in text.lines() {
            let word = line.split_whitespace().next().unwrap_or_default();
            if line.starts_with(['\t', ' ', '#']) || word.is_empty() {
                continue;
            }
            if word.ends_with("include") {
                dynamic |= line.contains('$') || line.contains('*');
                continue;
            }
            let Some((names, after)) = line.split_once(':') else { continue };
            if after.starts_with('=') || after.starts_with(":=") || names.contains('=') {
                continue;
            }
            for name in names.split_whitespace() {
                match name.split_once('%') {
                    _ if name.contains('$') => dynamic = true,
                    Some((start, end)) => self.patterns.push((start.into(), end.into())),
                    None => {
                        targets.insert(name.to_string());
                    }
                }
            }
        }
        if dynamic {
            self.targets = None;
        }
    }

    fn justfile(&mut self, text: &str) {
        let Some(recipes) = &mut self.recipes else { return };
        if text.lines().any(|line| line.starts_with("import") || line.starts_with("mod ")) {
            self.recipes = None;
            return;
        }
        for line in text.lines().filter(|line| !line.starts_with([' ', '\t', '#', '['])) {
            if let Some((head, _)) = line.split_once(':').filter(|(_, after)| !after.starts_with('=')) {
                recipes.extend(head.split_whitespace().next().map(|name| name.trim_start_matches('@').to_string()));
            } else if let Some(alias) = line.strip_prefix("alias ") {
                recipes.extend(alias.split_whitespace().next().map(String::from));
            }
        }
    }

    fn pyproject(&mut self, text: &str) {
        let Ok(toml) = text.parse::<toml::Table>() else { return };
        let mut names = HashSet::new();
        collect(&toml::Value::Table(toml), "", &mut names);
        self.python.get_or_insert_default().extend(names);
    }
}

/// The scripts and the dependencies of a project, wherever its tool declares them.
fn collect(value: &toml::Value, key: &str, out: &mut HashSet<String>) {
    let lists = ["scripts", "gui-scripts", "tasks", "dependencies", "dev-dependencies", "optional-dependencies"];
    let Some(table) = value.as_table() else {
        for item in value.as_array().into_iter().flatten().filter_map(|item| item.as_str()) {
            let end = item.find(|c: char| !c.is_alphanumeric() && !"-_.".contains(c)).unwrap_or(item.len());
            out.insert(plain(&item[..end]));
        }
        return;
    };
    for (name, child) in table {
        if lists.contains(&key) {
            out.insert(plain(name));
        }
        if child.is_table() || lists.contains(&name.as_str()) || lists.contains(&key) || key == "dependency-groups" {
            collect(child, name, out);
        }
    }
}

fn plain(name: &str) -> String {
    name.to_lowercase().replace(['_', '.'], "-")
}

pub(super) fn is_shell(language: &str) -> bool {
    let language = language.split([' ', '{', ',']).next().unwrap_or_default().to_lowercase();
    ["", "sh", "bash", "shell", "zsh", "console", "terminal", "shell-session"].contains(&language.as_str())
}

/// The page contains `go build -o app`, so `./app` is the result of a command.
fn is_built(program: &str, page: &str) -> bool {
    let Some(name) = program.strip_prefix("./") else { return false };
    let bare = |word: &'_ str| word.trim_matches(['`', '"', '\'']).trim_start_matches("./").to_string();
    let words: Vec<String> = page.split_whitespace().map(bare).collect();
    words.windows(2).any(|pair| ["-o", "--output", "--out"].contains(&pair[0].as_str()) && pair[1] == name)
}

/// The name has no placeholder and no option.
fn is_name(word: &str) -> bool {
    word.starts_with(|c: char| c.is_alphanumeric())
        && word.chars().all(|c| c.is_alphanumeric() || "-_:./".contains(c))
        && !["xxx", "foo", "bar", "target", "script", "name"].contains(&word)
        && !word.ends_with(['.', ':'])
}

fn is_prefix(word: &str) -> bool {
    let assignment = word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    });
    assignment || ["sudo", "time", "exec", "env"].contains(&word)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Files;

    fn files() -> Vec<(&'static str, &'static str)> {
        vec![
            ("package.json", r#"{"scripts":{"build":"x","test:unit":"y"}}"#),
            ("web/package.json", r#"{"scripts":{"dev":"x"}}"#),
            ("Makefile", "VAR := 1\nCC = gcc\n.PHONY: lint all\nlint all: deps\n\techo a: b\ntest-%:\n\tx\nurl::\n"),
            (
                "pyproject.toml",
                "[project]\ndependencies = [\"httpx>=1\", \"Django\"]\n[project.scripts]\nserve = \"a:b\"\n[tool.poetry.group.dev.dependencies]\nalembic = \"1\"\n[dependency-groups]\ndev = [\"mkdocs\"]\n",
            ),
            ("justfile", "x := \"1\"\nalias b := build\n@build arg='1':\n  echo\nfmt:\n"),
            ("dev", ""),
            ("tools/run.py", ""),
        ]
    }

    fn missing(files: &[(&str, &str)], text: &str) -> Vec<String> {
        let dir = Files::new(files);
        let tree = Tree::read(dir.path(), "");
        let paths = Paths::new(dir.path(), &tree);
        let found = Commands::read(dir.path(), &tree).check(text, "go build -o ./app .", &["", "", ""], &paths);
        found
            .into_iter()
            .map(|finding| match finding {
                Finding::MissingCommand { name } => name,
                Finding::MissingFile { name } => format!("file {name}"),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn commands_that_do_not_exist() {
        for (text, name) in [
            ("npm run lint", "npm run lint"),
            ("$ pnpm --filter web run start -- --port 3", "pnpm run start"),
            ("npm test", "npm run test"),
            ("NODE_ENV=prod yarn run deploy # ship it", "yarn run deploy"),
            ("make build", "make build"),
            ("make lint release", "make release"),
            ("just test", "just test"),
            ("poetry run worker", "poetry run worker"),
            ("./setup --all", "./setup"),
            ("python tools/gone.py --x", "file tools/gone.py"),
            ("poetry run python tools/gone.py", "file tools/gone.py"),
            ("npm run build && make gone", "make gone"),
        ] {
            assert_eq!(missing(&files(), text), [name], "{text}");
        }
    }

    #[test]
    fn commands_that_exist_or_that_the_app_cannot_judge() {
        for text in [
            "npm run build",
            "npm run test:unit -- --watch",
            "npm run dev",
            "npm install",
            "yarn lint",
            "npm run <script>",
            "npm run",
            "bun run tools/x.ts",
            "make",
            "make lint VAR=1",
            "make all test-api url",
            "make -C other build",
            "just build 3",
            "just b",
            "just fmt",
            "poetry run serve",
            "poetry run alembic upgrade head",
            "uv run mkdocs serve",
            "uv run django",
            "poetry run pytest -x",
            "poetry install",
            "./dev check",
            "./app --port 1",
            "./target/release/tool",
            "python tools/run.py",
            "python -m thing",
            "# make gone",
            "cargo xtask gone",
        ] {
            let found = missing(&files(), text);
            assert!(found.is_empty(), "{text}: {found:?}");
        }
    }

    #[test]
    fn a_makefile_that_builds_its_targets_gives_no_alert() {
        assert!(missing(&[("Makefile", "$(NAMES): x\n")], "make gone").is_empty());
        assert!(missing(&[("Makefile", "include $(DIR)/a.mk\n")], "make gone").is_empty());
        assert_eq!(missing(&[("Makefile", "include a.mk\n"), ("a.mk", "here:\n")], "make gone here"), ["make gone"]);
        assert!(missing(&[("Makefile", "broken")], "poetry run x").is_empty());
    }

    #[test]
    fn languages_of_a_shell_block() {
        assert!(is_shell("bash") && is_shell("") && is_shell("sh title=x"));
        assert!(!is_shell("ts") && !is_shell("json"));
    }
}
