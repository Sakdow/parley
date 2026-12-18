//! The adapter of each language: where it is, how it starts, and what it must run.

use super::Target;
use crate::{
    Install, Language, Root, Toolbox,
    project::{Package, folder_with},
};
use anyhow::{Result, bail};
use protocol::TestCase;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adapter {
    Go,
    Python,
    /// Also TypeScript.
    JavaScript,
}

impl Adapter {
    pub fn of(path: &str) -> Option<Self> {
        match Language::of(path)? {
            Language::Go => Some(Self::Go),
            Language::Python => Some(Self::Python),
            Language::TypeScript => Some(Self::JavaScript),
            Language::Rust => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Go => "go",
            Self::Python => "python",
            Self::JavaScript => "pwa-node",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Transport {
    Stdio,
    /// The adapter prints the port where it listens.
    Port,
}

#[derive(Debug)]
pub(super) struct Plan {
    pub program: PathBuf,
    pub arguments: Vec<String>,
    pub folder: PathBuf,
    pub variables: Vec<(&'static str, PathBuf)>,
    pub transport: Transport,
    /// The name of the adapter in `initialize`.
    pub adapter: &'static str,
    pub launch: Value,
}

const JS_DEBUG: &str = "js-debug/src/dapDebugServer.js";
const JS_DEBUG_VERSION: &str = "v1.151.0";

/// How to install the adapter for a file, or `None` if it is there or if the app has no adapter for the file.
pub async fn missing(tools: &Toolbox, root: &Root, path: &str) -> Option<Install> {
    let private = tools.private().to_string_lossy();
    match Adapter::of(path)? {
        Adapter::Go => tools.installed("dlv").is_none().then(|| {
            let folder = format!("GOBIN={private}/bin");
            let package = "github.com/go-delve/delve/cmd/dlv@latest";
            Install::new("dlv", 25, true, &["env", &folder, "go", "install", package])
        }),
        Adapter::Python => debugpy(tools, root, path).await.is_none().then(|| {
            let folder = format!("{private}/debugpy");
            let pip =
                ["python3", "-m", "pip", "install", "--disable-pip-version-check", "--upgrade", "--target", &folder];
            Install::new("debugpy", 25, true, &[&pip[..], &["debugpy"]].concat())
        }),
        Adapter::JavaScript => (!tools.private().join(JS_DEBUG).exists()).then(|| {
            let address = "https://github.com/microsoft/vscode-js-debug/releases/download";
            let script = format!(
                "curl -fsSL {address}/{JS_DEBUG_VERSION}/js-debug-dap-{JS_DEBUG_VERSION}.tar.gz | tar -xz -C \"$0\""
            );
            Install::new("js-debug", 5, true, &["sh", "-c", &script, &private])
        }),
    }
}

/// The Python program, and the folder of debugpy if it is not in the environment of the project.
async fn debugpy(tools: &Toolbox, root: &Root, path: &str) -> Option<(PathBuf, Option<PathBuf>)> {
    let environment = tools.python(&root.folder_of(path), root.path()).await;
    let own = tools.private().join("debugpy");
    let own = own.join("debugpy/adapter").exists().then_some(own);
    match environment {
        Some(python) if has_debugpy(&python) => Some((python, None)),
        Some(python) => Some((python, Some(own?))),
        None => Some((tools.on_path("python3")?, Some(own?))),
    }
}

fn has_debugpy(python: &Path) -> bool {
    let Some(libraries) = python.parent().and_then(Path::parent).map(|home| home.join("lib")) else { return false };
    let versions = std::fs::read_dir(libraries).into_iter().flatten().flatten();
    versions.into_iter().any(|version| version.path().join("site-packages/debugpy/adapter").exists())
}

pub(super) async fn plan(tools: &Toolbox, root: &Root, target: &Target) -> Result<Plan> {
    let path = match target {
        Target::Program(path) => path,
        Target::Test(case) => &case.path,
    };
    let Some(adapter) = Adapter::of(path) else { bail!("The app has no debugger for `{path}`.") };
    if let Some(install) = missing(tools, root, path).await {
        bail!("{} is not installed. Install it with `{}`.", install.tool, install.command.join(" "));
    }
    let file = root.absolute(path);
    let folder = root.folder_of(path);
    let mut plan = match adapter {
        Adapter::Go => go(tools, target, &folder),
        Adapter::Python => {
            let Some((python, own)) = debugpy(tools, root, path).await else { bail!("Python is not installed.") };
            python_plan(&python, own, target, &file, root)
        }
        Adapter::JavaScript => javascript(tools, target, &file, root),
    }?;
    plan.adapter = adapter.name();
    Ok(plan)
}

fn go(tools: &Toolbox, target: &Target, folder: &Path) -> Result<Plan> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let name = format!("debug/{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let mut launch = json!({
        "request": "launch",
        "mode": "debug",
        "program": folder,
        "cwd": folder,
        // The program goes out of the repository, so `git status` never shows it.
        "output": tools.private().join(name),
        "outputMode": "remote",
        "stopOnEntry": false,
    });
    if let Target::Test(case) = target {
        launch["mode"] = json!("test");
        launch["args"] = json!(["-test.count=1", "-test.run", after(case, "-run").unwrap_or(".")]);
        if let Some(tags) = case.command.iter().find(|part| part.starts_with("-tags=")) {
            launch["buildFlags"] = json!(tags);
        }
    }
    std::fs::create_dir_all(tools.private().join("debug"))?;
    let Some(program) = tools.installed("dlv") else { bail!("dlv is not installed.") };
    Ok(Plan {
        program,
        arguments: vec!["dap".into(), "--listen=127.0.0.1:0".into()],
        folder: folder.to_path_buf(),
        variables: Vec::new(),
        transport: Transport::Port,
        adapter: "",
        launch,
    })
}

fn python_plan(python: &Path, own: Option<PathBuf>, target: &Target, file: &Path, root: &Root) -> Result<Plan> {
    let mut launch = json!({
        "type": "python",
        "request": "launch",
        "python": [python],
        "console": "internalConsole",
        "redirectOutput": true,
        "justMyCode": true,
        "cwd": root.path(),
        "program": file,
    });
    if let Target::Test(case) = target {
        let start = case.command.iter().position(|part| part == "pytest").map_or(0, |index| index + 1);
        launch["program"].take();
        if let Some(launch) = launch.as_object_mut() {
            launch.remove("program");
        }
        launch["module"] = json!("pytest");
        launch["args"] = json!(case.command[start..]);
        launch["cwd"] = json!(case.cwd);
    }
    Ok(Plan {
        program: python.to_path_buf(),
        arguments: vec!["-m".into(), "debugpy.adapter".into()],
        folder: root.path().to_path_buf(),
        variables: own.into_iter().map(|folder| ("PYTHONPATH", folder)).collect(),
        transport: Transport::Stdio,
        adapter: "",
        launch,
    })
}

fn javascript(tools: &Toolbox, target: &Target, file: &Path, root: &Root) -> Result<Plan> {
    let folder = file.parent().unwrap_or(root.path());
    let home = folder_with(&["package.json"], folder, root.path()).unwrap_or_else(|| root.path().to_path_buf());
    let mut launch = json!({
        "type": "pwa-node",
        "request": "launch",
        "name": "debug",
        "cwd": home,
        "console": "internalConsole",
        "outputCapture": "std",
        "sourceMaps": true,
        "skipFiles": ["<node_internals>/**"],
        "__workspaceFolder": root.path(),
    });
    match target {
        Target::Program(_) => {
            launch["program"] = json!(file);
            let typescript =
                file.extension().is_some_and(|extension| extension != "js" && extension != "mjs" && extension != "cjs");
            if typescript && Package::around(folder, root.path()).iter().any(|package| package.depends_on("tsx")) {
                launch["runtimeArgs"] = json!(["--import", "tsx"]);
            }
        }
        Target::Test(case) => javascript_test(case, &mut launch),
    }
    let Some(node) = tools.on_path("node") else { bail!("Node.js is not installed. Install it to debug JavaScript.") };
    Ok(Plan {
        program: node,
        arguments: vec![tools.private().join(JS_DEBUG).to_string_lossy().into_owned(), "0".into(), "127.0.0.1".into()],
        folder: home,
        variables: Vec::new(),
        transport: Transport::Port,
        adapter: "",
        launch,
    })
}

fn javascript_test(case: &TestCase, launch: &mut Value) {
    launch["cwd"] = json!(case.cwd);
    let Some((program, arguments)) = case.command.split_first() else { return };
    if program == "node" {
        // Without `--test` the file runs in the first process, so its breakpoints are there from the start.
        launch["runtimeArgs"] = json!(arguments.iter().filter(|part| *part != "--test").collect::<Vec<_>>());
        return;
    }
    let path = Path::new(&case.cwd).join(program);
    launch["program"] = json!(path.canonicalize().unwrap_or(path));
    // A stop at a breakpoint is longer than the time limit of a test.
    let more: &[&str] = if program.ends_with("jest") {
        &["--runInBand", "--testTimeout=2147483647"]
    } else {
        &["--no-file-parallelism", "--testTimeout=0", "--hookTimeout=0"]
    };
    launch["args"] = json!(arguments.iter().map(String::as_str).chain(more.iter().copied()).collect::<Vec<_>>());
}

fn after<'a>(case: &'a TestCase, option: &str) -> Option<&'a str> {
    let index = case.command.iter().position(|part| part == option)?;
    case.command.get(index + 1).map(String::as_str)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::toolbox::write_program;
    use protocol::RepoId;

    struct Place {
        _folder: tempfile::TempDir,
        root: Root,
        tools: Toolbox,
    }

    fn place() -> Place {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(folder.path().join("app/src")).unwrap();
        let root = Root::new(RepoId::from("repo_1"), folder.path().join("app"));
        let tools = Toolbox::with_path(folder.path().join("private"), folder.path().join("bin"));
        Place { _folder: folder, root, tools }
    }

    fn case(path: &str, cwd: &Path, command: &[&str]) -> Target {
        let command = command.iter().map(|part| part.to_string()).collect();
        let cwd = cwd.to_string_lossy().into_owned();
        Target::Test(TestCase { name: "x".into(), path: path.into(), line: 1, command, cwd })
    }

    #[tokio::test]
    async fn a_missing_adapter_comes_with_its_command() {
        let Place { root, tools, .. } = &place();
        for (path, tool) in [("a.go", "dlv"), ("a.py", "debugpy"), ("a.ts", "js-debug")] {
            let install = missing(tools, root, path).await.unwrap();
            assert!(install.tool == tool && install.private);
            assert!(install.command.iter().any(|part| part.contains(&*tools.private().to_string_lossy())));
            let error = plan(tools, root, &Target::Program(path.into())).await.unwrap_err().to_string();
            assert!(error.contains("not installed"), "{error}");
        }
        assert_eq!(missing(tools, root, "a.rs").await, None);
        assert!(plan(tools, root, &Target::Program("a.rs".into())).await.is_err());
    }

    #[tokio::test]
    async fn a_go_test_keeps_its_filter_and_its_tags() {
        let Place { root, tools, .. } = &place();
        write_program(&tools.private().join("bin/dlv"), "");
        let command = ["go", "test", "-count=1", "-tags=slow", "-run", "^TestA$", "./src"];
        let plan = plan(tools, root, &case("src/a_test.go", root.path(), &command)).await.unwrap();
        assert_eq!((plan.transport, plan.adapter, &plan.launch["mode"]), (Transport::Port, "go", &json!("test")));
        assert_eq!(plan.launch["args"], json!(["-test.count=1", "-test.run", "^TestA$"]));
        assert_eq!(
            (&plan.launch["buildFlags"], &plan.launch["program"]),
            (&json!("-tags=slow"), &json!(root.path().join("src")))
        );
    }

    #[tokio::test]
    async fn python_uses_its_environment_and_the_private_debugpy() {
        let Place { root, tools, .. } = &place();
        std::fs::create_dir_all(tools.private().join("debugpy/debugpy/adapter")).unwrap();
        let python = root.path().join(".venv/bin/python");
        write_program(&python, "");
        let target = case("src/test_a.py", root.path(), &["poetry", "run", "pytest", "src/test_a.py::test_a"]);
        let first = plan(tools, root, &target).await.unwrap();
        assert_eq!((&first.program, first.variables.len()), (&python, 1));
        assert_eq!(
            (&first.launch["module"], &first.launch["args"]),
            (&json!("pytest"), &json!(["src/test_a.py::test_a"]))
        );
        assert!(first.launch.get("program").is_none());
        std::fs::create_dir_all(root.path().join(".venv/lib/python3.12/site-packages/debugpy/adapter")).unwrap();
        assert!(plan(tools, root, &target).await.unwrap().variables.is_empty());
    }

    #[tokio::test]
    async fn javascript_runs_the_program_of_the_test_without_its_wrapper() {
        let Place { root, tools, .. } = &place();
        std::fs::create_dir_all(tools.private().join("js-debug/src")).unwrap();
        std::fs::write(tools.private().join(JS_DEBUG), "").unwrap();
        write_program(&tools.private().parent().unwrap().join("bin/node"), "");
        let command = ["node_modules/.bin/vitest", "run", "a.test.ts"];
        let vitest = plan(tools, root, &case("a.test.ts", root.path(), &command)).await.unwrap();
        assert_eq!(vitest.launch["program"], json!(root.path().join("node_modules/.bin/vitest")));
        assert_eq!(vitest.launch["args"][0], "run");
        let node = plan(tools, root, &case("a.js", root.path(), &["node", "--test", "a.js"])).await.unwrap();
        assert_eq!(node.launch["runtimeArgs"], json!(["a.js"]));
    }
}
