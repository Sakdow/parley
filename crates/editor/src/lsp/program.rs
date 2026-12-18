//! Which server reads a language, where it is, and how to configure it.

use crate::{
    Install, Language, Root, Toolbox,
    project::{self, Package, Python},
    root::{folders_up, uri},
    toolbox::is_program,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// One server process per root and per kind. Python has two: one for the types, one for the lint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    TypeScript,
    Python,
    Ruff,
    Go,
    Rust,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::TypeScript => "TypeScript",
            Self::Python => "Python",
            Self::Ruff => "Ruff",
            Self::Go => "Go",
            Self::Rust => "Rust",
        }
    }

    pub fn language(self) -> Language {
        match self {
            Self::TypeScript => Language::TypeScript,
            Self::Python | Self::Ruff => Language::Python,
            Self::Go => Language::Go,
            Self::Rust => Language::Rust,
        }
    }

    /// A change of this file on the disk interests the server.
    pub(super) fn watches(self, path: &Path) -> bool {
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
        match self {
            Self::TypeScript => {
                matches!(extension, "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" | "vue" | "json")
            }
            Self::Python | Self::Ruff => matches!(extension, "py" | "pyi" | "toml") || name == "pyrightconfig.json",
            Self::Go => extension == "go" || matches!(name, "go.mod" | "go.sum" | "go.work" | "go.work.sum"),
            Self::Rust => matches!(extension, "rs" | "toml") || name == "Cargo.lock",
        }
    }
}

impl Language {
    /// The main server first.
    pub(super) fn kinds(self) -> &'static [Kind] {
        match self {
            Self::TypeScript => &[Kind::TypeScript],
            Self::Python => &[Kind::Python, Kind::Ruff],
            Self::Go => &[Kind::Go],
            Self::Rust => &[Kind::Rust],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flavor {
    Vtsls,
    TypeScriptLanguageServer,
    /// The server inside TypeScript 7. It only answers questions about problems and never sends them alone.
    TypeScriptNative,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Program {
    pub path: PathBuf,
    pub arguments: &'static [&'static str],
    flavor: Flavor,
    /// The folder of the file that started the server.
    pub folder: PathBuf,
}

impl Program {
    pub fn pulls_problems(&self) -> bool {
        self.flavor == Flavor::TypeScriptNative
    }
}

pub(super) fn find(tools: &Toolbox, root: &Root, folder: &Path, kind: Kind) -> Option<Program> {
    let near = |name: &str| tools.near(name, folder, root.path());
    let program = |path, arguments, flavor| Program { path, arguments, flavor, folder: folder.to_path_buf() };
    let in_environment = |name: &str| {
        let python = tools.known_python(folder, root.path())?;
        Some(python.with_file_name(name)).filter(|path| is_program(path))
    };
    let stdio: &[&str] = &["--stdio"];
    match kind {
        Kind::TypeScript => {
            let wrappers = |place: &dyn Fn(&str) -> Option<PathBuf>| {
                let vtsls = place("vtsls").map(|path| program(path, stdio, Flavor::Vtsls));
                let other = || {
                    place("typescript-language-server")
                        .map(|path| program(path, stdio, Flavor::TypeScriptLanguageServer))
                };
                vtsls.or_else(other)
            };
            let native = || {
                let modern = project::typescript_version(folder, root.path()).is_some_and(|version| version >= 7);
                let path = near("tsc").filter(|_| modern && !uses_vue(root, folder))?;
                Some(program(path, &["--lsp", "--stdio"], Flavor::TypeScriptNative))
            };
            wrappers(&near)
                .or_else(native)
                .or_else(|| wrappers(&|name| tools.on_path(name)))
                .or_else(|| wrappers(&|name| tools.in_private(name)))
        }
        Kind::Python => ["basedpyright-langserver", "pyright-langserver"]
            .iter()
            .find_map(|name| near(name).or_else(|| in_environment(name)).or_else(|| tools.installed(name)))
            .map(|path| program(path, stdio, Flavor::Other)),
        Kind::Ruff => {
            if !Python::around(folder, root.path()).uses("ruff") {
                return None;
            }
            let path = in_environment("ruff").or_else(|| tools.installed("ruff"))?;
            Some(program(path, &["server"], Flavor::Other))
        }
        Kind::Go => Some(program(tools.installed("gopls")?, &[], Flavor::Other)),
        Kind::Rust => Some(program(tools.installed("rust-analyzer")?, &[], Flavor::Other)),
    }
}

fn uses_vue(root: &Root, folder: &Path) -> bool {
    Package::around(folder, root.path()).iter().any(|package| package.depends_on("vue"))
}

pub(super) fn install(tools: &Toolbox, language: Language) -> Install {
    match language {
        Language::TypeScript => {
            let packages = ["@vtsls/language-server@0.3.0", "@vue/typescript-plugin@3"];
            Install::npm(tools, "vtsls", 40, &packages)
        }
        Language::Python => Install::npm(tools, "basedpyright", 30, &["basedpyright@1"]),
        Language::Go => {
            let folder = format!("GOBIN={}", tools.private().join("bin").display());
            Install::new("gopls", 45, true, &["env", &folder, "go", "install", "golang.org/x/tools/gopls@latest"])
        }
        Language::Rust => {
            Install::new("rust-analyzer", 60, false, &["rustup", "component", "add", "rust-analyzer", "rust-src"])
        }
    }
}

/// Everything that the app can do with the answers of a server.
pub(super) fn initialize(tools: &Toolbox, root: &Root, kind: Kind, program: &Program) -> Value {
    let folder = uri(root.path());
    let mut document = json!({
        "synchronization": {"didSave": true},
        "publishDiagnostics": {"relatedInformation": false, "versionSupport": true, "dataSupport": true,
            "codeDescriptionSupport": false},
        "hover": {"contentFormat": ["markdown", "plaintext"]},
        "definition": {"linkSupport": true},
        "references": {},
        "completion": {
            "contextSupport": true,
            "completionItem": {
                "snippetSupport": false,
                "labelDetailsSupport": true,
                "deprecatedSupport": true,
                "documentationFormat": ["markdown"],
                "resolveSupport": {"properties": ["documentation", "detail", "additionalTextEdits"]},
            },
        },
        "codeAction": {
            "isPreferredSupport": true,
            "disabledSupport": true,
            "dataSupport": true,
            "resolveSupport": {"properties": ["edit"]},
            "codeActionLiteralSupport": {"codeActionKind": {"valueSet": ["", "quickfix", "source", "source.fixAll"]}},
        },
        "rename": {"prepareSupport": false},
        "formatting": {},
    });
    if program.pulls_problems() {
        document["diagnostic"] = json!({"dynamicRegistration": false, "relatedDocumentSupport": false});
    }
    json!({
        "processId": std::process::id(),
        "rootUri": folder,
        "rootPath": root.path(),
        "workspaceFolders": [{"uri": folder, "name": "repository"}],
        "initializationOptions": options(tools, root, kind, program),
        "capabilities": {
            "general": {"positionEncodings": ["utf-16", "utf-8"]},
            "window": {"workDoneProgress": true},
            "workspace": {
                "configuration": true,
                "workspaceFolders": true,
                "didChangeConfiguration": {"dynamicRegistration": false},
                "didChangeWatchedFiles": {"dynamicRegistration": true},
                "workspaceEdit": {"documentChanges": true},
                "symbol": {},
                "diagnostics": {"refreshSupport": true},
            },
            "textDocument": document,
            "experimental": {"serverStatusNotification": true},
        },
    })
}

fn options(tools: &Toolbox, root: &Root, kind: Kind, program: &Program) -> Value {
    match (kind, program.flavor) {
        (Kind::Go | Kind::Rust, _) => settings(tools, root, kind, program, None)[section(kind)].take(),
        (Kind::TypeScript, Flavor::TypeScriptLanguageServer) => {
            let mut options = json!({"plugins": vue_plugin(tools, root, program).into_iter().collect::<Vec<_>>()});
            let bundled = tools.private().join("node_modules/typescript/lib/tsserver.js");
            let usable = project::typescript_version(&program.folder, root.path()).is_some_and(|version| version < 7);
            if !usable && bundled.exists() {
                options["tsserver"] = json!({"path": bundled});
            }
            options
        }
        _ => json!({}),
    }
}

fn section(kind: Kind) -> &'static str {
    match kind {
        Kind::Go => "gopls",
        Kind::Rust => "rust-analyzer",
        Kind::TypeScript => "vtsls",
        Kind::Python => "python",
        Kind::Ruff => "ruff",
    }
}

/// The settings by section, for `workspace/configuration`.
pub(super) fn settings(tools: &Toolbox, root: &Root, kind: Kind, program: &Program, python: Option<&Path>) -> Value {
    match kind {
        Kind::Go => json!({"gopls": {"linksInHover": false, "usePlaceholders": false}}),
        Kind::Rust => {
            // A separate target folder, so a check never blocks the builds of the user and of Claude.
            let mut options = json!({"cargo": {"targetDir": true}, "check": {"workspace": true}});
            if let Some(manifest) = nested_manifest(root, &program.folder) {
                options["linkedProjects"] = json!([manifest]);
            }
            json!({"rust-analyzer": options})
        }
        Kind::TypeScript => {
            let workspace =
                project::typescript_version(&program.folder, root.path()).is_some_and(|version| version < 7);
            let preferences = json!({"updateImportsOnFileMove": {"enabled": "never"}});
            json!({
                "typescript": preferences,
                "javascript": preferences,
                "vtsls": {
                    "autoUseWorkspaceTsdk": workspace,
                    "tsserver": {"globalPlugins": vue_plugin(tools, root, program).into_iter().collect::<Vec<_>>()},
                    "experimental": {"completion": {"enableServerSideFuzzyMatch": true, "entriesLimit": 1000}},
                },
            })
        }
        Kind::Python => {
            let analysis =
                json!({"diagnosticMode": "openFilesOnly", "autoSearchPaths": true, "useLibraryCodeForTypes": true});
            let mut based = analysis.clone();
            based["typeCheckingMode"] = json!("standard");
            let mut settings = json!({"python": {"analysis": analysis}, "basedpyright": {"analysis": based}});
            if let Some(python) = python {
                settings["python"]["pythonPath"] = json!(python);
            }
            settings
        }
        Kind::Ruff => json!({}),
    }
}

/// The server looks for `Cargo.toml` only in the root and in its direct folders.
fn nested_manifest(root: &Root, folder: &Path) -> Option<PathBuf> {
    let manifests: Vec<_> =
        folders_up(folder, root.path()).into_iter().filter(|folder| folder.join("Cargo.toml").exists()).collect();
    let outermost = manifests.last()?;
    let depth = outermost.strip_prefix(root.path()).ok()?.components().count();
    (depth > 1).then(|| outermost.join("Cargo.toml"))
}

fn vue_plugin(tools: &Toolbox, root: &Root, program: &Program) -> Option<Value> {
    if !uses_vue(root, &program.folder) {
        return None;
    }
    let mut places: Vec<_> = folders_up(&program.folder, root.path());
    places.push(tools.private().to_path_buf());
    let location = places.into_iter().find(|place| place.join("node_modules/@vue/typescript-plugin").exists())?;
    Some(json!({
        "name": "@vue/typescript-plugin",
        "location": location,
        "languages": ["vue"],
        "configNamespace": "typescript",
        "enableForWorkspaceTypeScriptVersions": true,
    }))
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::toolbox::write_program;
    use protocol::RepoId;
    use std::fs;

    struct Place {
        _folder: tempfile::TempDir,
        root: Root,
        tools: Toolbox,
    }

    fn place(files: &[(&str, &str)]) -> Place {
        let folder = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = folder.path().join("app").join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        fs::create_dir_all(folder.path().join("app")).unwrap();
        let root = Root::new(RepoId::from("repo_1"), folder.path().join("app"));
        let base = root.path().parent().unwrap().to_path_buf();
        Place { _folder: folder, root, tools: Toolbox::with_path(base.join("private"), base.join("bin")) }
    }

    impl Place {
        fn program(&self, name: &str) {
            write_program(&self.root.path().parent().unwrap().join(name), "");
        }

        fn find(&self, kind: Kind) -> Option<Program> {
            find(&self.tools, &self.root, &self.root.path().join("src"), kind)
        }
    }

    #[test]
    fn the_typescript_server_of_the_repository_comes_first() {
        let place = place(&[]);
        assert_eq!(place.find(Kind::TypeScript), None);
        place.program("private/node_modules/.bin/vtsls");
        assert!(place.find(Kind::TypeScript).unwrap().path.ends_with("private/node_modules/.bin/vtsls"));
        place.program("bin/typescript-language-server");
        assert_eq!(place.find(Kind::TypeScript).unwrap().flavor, Flavor::TypeScriptLanguageServer);
        place.program("app/node_modules/.bin/vtsls");
        assert!(place.find(Kind::TypeScript).unwrap().path.ends_with("app/node_modules/.bin/vtsls"));
    }

    #[test]
    fn typescript_7_has_its_own_server_but_not_for_vue() {
        let place = place(&[("node_modules/typescript/package.json", r#"{"version": "7.0.2"}"#)]);
        place.program("app/node_modules/.bin/tsc");
        place.program("bin/vtsls");
        let program = place.find(Kind::TypeScript).unwrap();
        assert!(program.pulls_problems() && program.arguments == ["--lsp", "--stdio"]);
        fs::write(place.root.path().join("package.json"), r#"{"dependencies": {"vue": "3"}}"#).unwrap();
        let program = place.find(Kind::TypeScript).unwrap();
        assert_eq!(program.flavor, Flavor::Vtsls);
        assert_eq!(
            settings(&place.tools, &place.root, Kind::TypeScript, &program, None)["vtsls"]["autoUseWorkspaceTsdk"],
            false
        );
    }

    #[test]
    fn ruff_starts_only_in_a_repository_that_uses_it() {
        let place = place(&[]);
        place.program("bin/ruff");
        assert_eq!(place.find(Kind::Ruff), None);
        fs::write(place.root.path().join("ruff.toml"), "").unwrap();
        assert_eq!(place.find(Kind::Ruff).unwrap().arguments, ["server"]);
    }

    #[test]
    fn a_deep_rust_project_is_linked() {
        let place = place(&[("apps/desktop/native/Cargo.toml", ""), ("tool/Cargo.toml", "")]);
        let deep = place.root.path().join("apps/desktop/native/src");
        let expected = place.root.path().join("apps/desktop/native/Cargo.toml");
        assert_eq!(nested_manifest(&place.root, &deep), Some(expected));
        assert_eq!(nested_manifest(&place.root, &place.root.path().join("tool/src")), None);
    }

    #[test]
    fn the_vue_plugin_comes_with_its_folder() {
        let place = place(&[("package.json", r#"{"dependencies": {"vue": "3"}}"#)]);
        place.program("bin/vtsls");
        let program = place.find(Kind::TypeScript).unwrap();
        assert_eq!(vue_plugin(&place.tools, &place.root, &program), None);
        fs::create_dir_all(place.tools.private().join("node_modules/@vue/typescript-plugin")).unwrap();
        assert_eq!(vue_plugin(&place.tools, &place.root, &program).unwrap()["location"], json!(place.tools.private()));
    }

    #[test]
    fn only_rust_is_not_installed_by_the_app() {
        let tools = Toolbox::with_path("/private", "");
        for language in Language::ALL {
            assert_eq!(install(&tools, language).private, language != Language::Rust);
        }
    }
}
