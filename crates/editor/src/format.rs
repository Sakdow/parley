//! Formats a text with the tool of the repository. The text goes through stdin, so the file never changes.

use crate::{
    Root, Toolbox, edits, limits,
    lsp::{Error, Servers},
    process::{self, Output},
    project::{self, Package, Python, folder_with},
};
use anyhow::{Context, Result, bail};
use protocol::TextEdit;
use serde_json::Value;
use std::{collections::BTreeMap, path::PathBuf};
use tokio::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formatted {
    pub text: String,
    /// The same change as `text`, in small edits that keep the cursor of the window. Empty if nothing changed.
    pub edits: Vec<TextEdit>,
    /// The name of the tool, to show.
    pub tool: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// Applies the fixes of ESLint first, if the repository uses it.
    pub eslint: bool,
    /// Commands of the user by extension. They come before the tools of the repository.
    pub commands: BTreeMap<String, String>,
}

/// `None` if no tool formats this file. An error if the tool is missing or if it cannot read the text.
#[tracing::instrument(skip_all, fields(bytes = text.len()))]
pub async fn format(
    servers: &Servers,
    root: &Root,
    path: &str,
    text: &str,
    options: &Options,
) -> Result<Option<Formatted>> {
    // A tool starts in this folder, and the folder of a file that is not saved yet can be missing.
    let folder = root.folder_of(path).ancestors().find(|folder| folder.is_dir()).unwrap_or(root.path()).to_path_buf();
    let file = File { tools: servers.tools(), root, path: root.absolute(path), folder };
    if let Some((new, tool)) = file.own_command(&options.commands, text).await? {
        return Ok(Some(Formatted { edits: edits::between(path, text, &new), text: new, tool }));
    }
    let fixed = if options.eslint { file.eslint(text).await? } else { None };
    let current = fixed.as_deref().unwrap_or(text);
    let formatted = match file.formatter(current).await? {
        Some(result) => Some(result),
        None => from_server(servers, root, path, current).await?,
    };
    let result = formatted.or_else(|| fixed.map(|text| (text, "ESLint")));
    Ok(result.map(|(new, tool)| Formatted { edits: edits::between(path, text, &new), text: new, tool }))
}

async fn from_server(servers: &Servers, root: &Root, path: &str, text: &str) -> Result<Option<(String, &'static str)>> {
    match servers.format(root, path, text).await {
        Ok(text) => Ok(text.map(|text| (text, "the language server"))),
        Err(Error::NoLanguage(_) | Error::Missing(_) | Error::Unsupported { .. }) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

struct File<'a> {
    tools: &'a Toolbox,
    root: &'a Root,
    path: PathBuf,
    folder: PathBuf,
}

const PRETTIER_FILES: &[&str] = &[
    ".prettierrc",
    ".prettierrc.json",
    ".prettierrc.json5",
    ".prettierrc.yml",
    ".prettierrc.yaml",
    ".prettierrc.toml",
    ".prettierrc.js",
    ".prettierrc.cjs",
    ".prettierrc.mjs",
    ".prettierrc.ts",
    "prettier.config.js",
    "prettier.config.cjs",
    "prettier.config.mjs",
    "prettier.config.ts",
];
const BIOME_FILES: &[&str] = &["biome.json", "biome.jsonc", ".biome.json", ".biome.jsonc"];
const ESLINT_FILES: &[&str] = &[
    "eslint.config.js",
    "eslint.config.mjs",
    "eslint.config.cjs",
    "eslint.config.ts",
    "eslint.config.mts",
    ".eslintrc.js",
    ".eslintrc.cjs",
    ".eslintrc.json",
    ".eslintrc.yml",
    ".eslintrc.yaml",
    ".eslintrc",
];

impl File<'_> {
    async fn formatter(&self, text: &str) -> Result<Option<(String, &'static str)>> {
        let extension = self.path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
        match extension {
            "go" => self.gofmt(text).await,
            "rs" => self.rustfmt(text).await,
            "py" | "pyi" => self.python(text).await,
            "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" | "json" | "jsonc" | "css" | "graphql"
            | "gql" => match self.biome(text).await? {
                Some(result) => Ok(Some(result)),
                None => self.prettier(text).await,
            },
            "vue" | "svelte" | "astro" | "scss" | "less" | "html" | "md" | "mdx" | "yml" | "yaml" | "json5" | "hbs" => {
                self.prettier(text).await
            }
            _ => Ok(None),
        }
    }

    /// The command of the user for this extension. The shell gives the path in `$FILE`.
    async fn own_command(
        &self,
        commands: &BTreeMap<String, String>,
        text: &str,
    ) -> Result<Option<(String, &'static str)>> {
        let extension = self.path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
        let Some(line) = commands.get(extension).filter(|line| !line.trim().is_empty()) else { return Ok(None) };
        let mut command = self.tools.command("/bin/sh", &self.folder);
        command.args(["-c", line]).env("FILE", &self.path);
        self.filter("The command of the settings", command, text).await
    }

    async fn gofmt(&self, text: &str) -> Result<Option<(String, &'static str)>> {
        let Some(program) = self.tools.on_path("gofmt") else { return Ok(None) };
        self.filter("gofmt", self.tools.command(program, &self.folder), text).await
    }

    async fn rustfmt(&self, text: &str) -> Result<Option<(String, &'static str)>> {
        let Some(program) = self.tools.on_path("rustfmt") else { return Ok(None) };
        let mut command = self.tools.command(program, &self.folder);
        let edition = project::rust_edition(&self.folder, self.root.path());
        command.args(["--emit", "stdout", "--edition", edition.as_deref().unwrap_or("2021")]);
        self.filter("rustfmt", command, text).await
    }

    async fn python(&self, text: &str) -> Result<Option<(String, &'static str)>> {
        let project = Python::around(&self.folder, self.root.path());
        // A repository with both uses Ruff to lint and Black to format.
        let tool = if project.uses("black") {
            "black"
        } else if project.uses("ruff") {
            "ruff"
        } else {
            return Ok(None);
        };
        if self.tools.is_off(tool) {
            return Ok(None);
        }
        let python = self.tools.python(&self.folder, self.root.path()).await;
        let near = python.map(|python| python.with_file_name(tool)).filter(|path| crate::toolbox::is_program(path));
        let Some(program) = near.or_else(|| self.tools.installed(tool)) else {
            bail!("The repository formats with {tool}, but {tool} is not installed. Install the Python dependencies.");
        };
        let mut command = self.tools.command(program, &project.folder);
        match tool {
            "black" => command.arg("--quiet"),
            _ => command.arg("format"),
        };
        command.arg("--stdin-filename").arg(&self.path).arg("-");
        self.filter(tool, command, text).await
    }

    async fn biome(&self, text: &str) -> Result<Option<(String, &'static str)>> {
        let Some(home) = folder_with(BIOME_FILES, &self.folder, self.root.path()) else { return Ok(None) };
        if self.tools.is_off("biome") {
            return Ok(None);
        }
        let program = self.of_node("biome", "Biome")?;
        let mut command = self.tools.command(program, &home);
        command.arg("format").arg(format!("--stdin-file-path={}", self.path.display()));
        self.filter("Biome", command, text).await
    }

    async fn prettier(&self, text: &str) -> Result<Option<(String, &'static str)>> {
        let root = self.root.path();
        let packages = Package::around(&self.folder, root);
        let wanted = folder_with(PRETTIER_FILES, &self.folder, root).is_some()
            || packages.iter().any(|package| package.has("prettier") || package.depends_on("prettier"));
        if !wanted || self.tools.is_off("prettier") {
            return Ok(None);
        }
        let program = self.of_node("prettier", "Prettier")?;
        let home = folder_with(&[".prettierignore"], &self.folder, root)
            .or_else(|| folder_with(&["package.json"], &self.folder, root))
            .unwrap_or_else(|| root.to_path_buf());
        let mut command = self.tools.command(program, &home);
        command.arg("--stdin-filepath").arg(&self.path);
        let output = process::run(command, Some(text), limits::FORMAT).await?;
        if !output.ok() && output.stderr.contains("No parser could be inferred") {
            return Ok(None);
        }
        read("Prettier", text, output)
    }

    async fn eslint(&self, text: &str) -> Result<Option<String>> {
        let extension = self.path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
        if !matches!(extension, "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" | "vue" | "svelte") {
            return Ok(None);
        }
        let Some(home) = folder_with(ESLINT_FILES, &self.folder, self.root.path()) else { return Ok(None) };
        if self.tools.is_off("eslint") {
            return Ok(None);
        }
        let program = self.of_node("eslint", "ESLint")?;
        let mut command = self.tools.command(program, &home);
        command.args(["--fix-dry-run", "--format", "json", "--stdin", "--stdin-filename"]).arg(&self.path);
        let output = process::run(command, Some(text), limits::FORMAT).await?;
        // 1 means that problems stay after the fixes.
        if !matches!(output.code, Some(0 | 1)) {
            bail!("ESLint could not check the file. {}", output.complaint());
        }
        let report: Value = serde_json::from_str(output.stdout.trim()).context("The answer of ESLint is not JSON.")?;
        Ok(report[0]["output"].as_str().map(str::to_owned))
    }

    fn of_node(&self, program: &str, name: &str) -> Result<PathBuf> {
        self.tools.near(program, &self.folder, self.root.path()).with_context(|| {
            format!("The repository uses {name}, but {name} is not installed. Install the packages of the repository.")
        })
    }

    async fn filter(&self, tool: &'static str, command: Command, text: &str) -> Result<Option<(String, &'static str)>> {
        read(tool, text, process::run(command, Some(text), limits::FORMAT).await?)
    }
}

fn read(tool: &'static str, before: &str, output: Output) -> Result<Option<(String, &'static str)>> {
    if !output.ok() {
        bail!("{tool} could not format the file. {}", output.complaint());
    }
    if output.stdout.is_empty() && !before.trim().is_empty() {
        bail!("{tool} gave an empty text, so the app keeps the old one.");
    }
    Ok(Some((output.stdout, tool)))
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::toolbox::write_program;
    use protocol::RepoId;

    struct Place {
        folder: tempfile::TempDir,
        root: Root,
        servers: Servers,
    }

    impl Place {
        fn new(files: &[(&str, &str)]) -> Self {
            let folder = tempfile::tempdir().unwrap();
            for (name, text) in files.iter().chain(&[("app/.keep", "")]) {
                let path = folder.path().join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            }
            let root = Root::new(RepoId::from("repo_1"), folder.path().join("app"));
            let path = format!("{}:/usr/bin:/bin", folder.path().join("bin").display());
            let servers = Servers::new(Toolbox::with_path(folder.path().join("private"), path)).0;
            Self { folder, root, servers }
        }

        fn program(&self, name: &str, script: &str) {
            write_program(&self.folder.path().join(name), script);
        }

        async fn format(&self, path: &str, text: &str, eslint: bool) -> Result<Option<Formatted>> {
            format(&self.servers, &self.root, path, text, &Options { eslint, ..Options::default() }).await
        }
    }

    #[tokio::test]
    async fn prettier_runs_only_if_the_repository_wants_it() {
        let place = Place::new(&[("app/package.json", "{}")]);
        place.program("app/node_modules/.bin/prettier", "tr a-z A-Z; echo \"$1 $2\" >&2");
        assert_eq!(place.format("src/a.css", "x\n", false).await.unwrap(), None);
        std::fs::write(place.root.path().join(".prettierrc"), "{}").unwrap();
        let result = place.format("src/a.css", "keep\n", false).await.unwrap().unwrap();
        assert_eq!((result.text.as_str(), result.tool, result.edits.len()), ("KEEP\n", "Prettier", 1));
    }

    #[tokio::test]
    async fn the_command_of_the_user_comes_first() {
        let place = Place::new(&[("app/package.json", "{}"), ("app/.prettierrc", "{}")]);
        place.program("app/node_modules/.bin/prettier", "cat");
        let commands = [("css".to_string(), "tr a-z A-Z; basename \"$FILE\"".to_string())].into();
        let options = Options { commands, ..Options::default() };
        let result = format(&place.servers, &place.root, "src/a.css", "keep\n", &options).await.unwrap().unwrap();
        assert_eq!(result.text, "KEEP\na.css\n");
        place.servers.tools().choose([("prettier".to_string(), String::new())].into());
        assert_eq!(place.format("src/a.css", "keep\n", false).await.unwrap(), None);
    }

    #[tokio::test]
    async fn biome_comes_before_prettier_for_the_languages_it_reads() {
        let place =
            Place::new(&[("app/package.json", r#"{"devDependencies": {"prettier": "3"}}"#), ("app/biome.json", "{}")]);
        place.program("app/node_modules/.bin/prettier", "cat");
        place.program("app/node_modules/.bin/biome", "cat");
        assert_eq!(place.format("a.ts", "a\n", false).await.unwrap().unwrap().tool, "Biome");
        assert_eq!(place.format("a.md", "a\n", false).await.unwrap().unwrap().tool, "Prettier");
    }

    #[tokio::test]
    async fn a_missing_tool_is_an_error() {
        let place = Place::new(&[("app/.prettierrc", "{}"), ("app/pyproject.toml", "[tool.black]\n")]);
        let error = place.format("a.md", "a\n", false).await.unwrap_err().to_string();
        assert!(error.contains("Prettier is not installed"), "{error}");
        let error = place.format("a.py", "a\n", false).await.unwrap_err().to_string();
        assert!(error.contains("black is not installed"), "{error}");
    }

    #[tokio::test]
    async fn eslint_fixes_come_before_the_format() {
        let place = Place::new(&[("app/eslint.config.js", ""), ("app/.prettierrc", "{}")]);
        place.program("app/node_modules/.bin/eslint", r#"cat >/dev/null; echo '[{"output": "fixed\\n"}]'; exit 1"#);
        place.program("app/node_modules/.bin/prettier", "sed s/$/!/");
        assert_eq!(place.format("a.js", "bad\n", true).await.unwrap().unwrap().text, "fixed!\n");
        assert_eq!(place.format("a.js", "bad\n", false).await.unwrap().unwrap().text, "bad!\n");
        place.program("app/node_modules/.bin/eslint", "cat >/dev/null; echo no config >&2; exit 2");
        assert!(place.format("a.js", "bad\n", true).await.unwrap_err().to_string().contains("no config"));
    }

    #[tokio::test]
    async fn black_formats_where_ruff_lints() {
        let place = Place::new(&[("app/pyproject.toml", "[tool.ruff]\n[tool.black]\n"), ("app/lint/ruff.toml", "")]);
        place.program("app/.venv/bin/python", "");
        place.program("app/.venv/bin/black", "cat; echo '# black'");
        place.program("bin/ruff", "cat; echo \"# $1\"");
        assert_eq!(place.format("a.py", "a\n", false).await.unwrap().unwrap().text, "a\n# black\n");
        std::fs::write(place.root.path().join("pyproject.toml"), "[tool.ruff]\n").unwrap();
        assert_eq!(place.format("a.py", "a\n", false).await.unwrap().unwrap().text, "a\n# format\n");
    }

    #[tokio::test]
    async fn an_error_of_the_tool_keeps_the_text() {
        let place = Place::new(&[]);
        place.program("bin/gofmt", "echo 'expected package' >&2; exit 2");
        let error = place.format("a.go", "x", false).await.unwrap_err().to_string();
        assert!(error.contains("gofmt") && error.contains("expected package"), "{error}");
        place.program("bin/gofmt", "cat > /dev/null");
        assert!(place.format("a.go", "x", false).await.unwrap_err().to_string().contains("empty"));
    }

    #[tokio::test]
    async fn a_file_in_a_folder_that_does_not_exist_yet_is_formatted() {
        let place = Place::new(&[]);
        place.program("bin/gofmt", "cat; pwd");
        let result = place.format("new/deep/a.go", "x\n", false).await.unwrap().unwrap();
        assert_eq!(result.text, format!("x\n{}\n", place.root.path().display()));
    }

    #[tokio::test]
    async fn a_file_that_no_tool_reads_gives_nothing() {
        let place = Place::new(&[]);
        assert_eq!(place.format("Makefile", "a:\n", true).await.unwrap(), None);
        assert_eq!(place.format("a.py", "a\n", false).await.unwrap(), None);
    }
}
