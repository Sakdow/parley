//! What the configuration files of a repository say about its tools.

use crate::root::folders_up;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The nearest folder that has one of `names`.
pub(crate) fn folder_with(names: &[&str], folder: &Path, root: &Path) -> Option<PathBuf> {
    folders_up(folder, root).into_iter().find(|folder| names.iter().any(|name| folder.join(name).exists()))
}

pub(crate) struct Package {
    pub folder: PathBuf,
    json: Value,
}

impl Package {
    /// The `package.json` files from `folder` up to `root`, the nearest first.
    pub fn around(folder: &Path, root: &Path) -> Vec<Self> {
        folders_up(folder, root)
            .into_iter()
            .filter_map(|folder| {
                let json = serde_json::from_slice(&fs::read(folder.join("package.json")).ok()?).ok()?;
                Some(Self { folder, json })
            })
            .collect()
    }

    pub fn depends_on(&self, name: &str) -> bool {
        ["dependencies", "devDependencies", "peerDependencies"].iter().any(|kind| self.json[*kind].get(name).is_some())
    }

    pub fn has(&self, key: &str) -> bool {
        self.json.get(key).is_some()
    }
}

/// The text of the configuration files of pytest, to know whether a run measures the coverage.
pub(crate) fn pytest_measures_coverage(folder: &Path) -> bool {
    ["pyproject.toml", "pytest.ini", "setup.cfg", "tox.ini"]
        .iter()
        .any(|name| fs::read_to_string(folder.join(name)).is_ok_and(|text| text.contains("--cov")))
}

/// The major version of the TypeScript that the repository installed.
pub(crate) fn typescript_version(folder: &Path, root: &Path) -> Option<u32> {
    let file = folders_up(folder, root)
        .into_iter()
        .map(|folder| folder.join("node_modules/typescript/package.json"))
        .find(|file| file.exists())?;
    let json: Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    json["version"].as_str()?.split('.').next()?.parse().ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Manager {
    Poetry,
    Uv,
    Pipenv,
}

pub(crate) struct Python {
    /// Where pytest and the tools run.
    pub folder: PathBuf,
    pub manager: Option<Manager>,
    settings: Vec<toml::Table>,
    root: PathBuf,
}

impl Python {
    pub fn around(folder: &Path, root: &Path) -> Self {
        let marks = ["pyproject.toml", "pytest.ini", "setup.cfg", "tox.ini", "setup.py", "Pipfile"];
        let home = folder_with(&marks, folder, root)
            .unwrap_or_else(|| if folder.starts_with(root) { root.to_path_buf() } else { folder.to_path_buf() });
        let settings: Vec<_> =
            folders_up(folder, root).iter().filter_map(|folder| table(&folder.join("pyproject.toml"))).collect();
        let has = |name: &str| folders_up(&home, root).iter().any(|folder| folder.join(name).exists());
        let tool = |name: &str| settings.iter().any(|table| section(table, name).is_some());
        let manager = if has("poetry.lock") || tool("poetry") {
            Some(Manager::Poetry)
        } else if has("uv.lock") || tool("uv") {
            Some(Manager::Uv)
        } else {
            has("Pipfile").then_some(Manager::Pipenv)
        };
        Self { folder: home, manager, settings, root: root.to_path_buf() }
    }

    /// The repository configures the tool, or has it in its dependencies.
    pub fn uses(&self, tool: &str) -> bool {
        let files: &[&str] = if tool == "ruff" { &["ruff.toml", ".ruff.toml"] } else { &[] };
        folder_with(files, &self.folder, &self.root).is_some()
            || self.settings.iter().any(|table| {
                section(table, tool).is_some() || depends_on(table, tool) || poetry_depends_on(table, tool)
            })
    }
}

fn depends_on(table: &toml::Table, tool: &str) -> bool {
    let project = table.get("project");
    let field = |name: &str| project.and_then(|project| project.get(name));
    let groups = [field("optional-dependencies"), table.get("dependency-groups")];
    let lists = groups.into_iter().flatten().filter_map(toml::Value::as_table).flat_map(|groups| groups.values());
    field("dependencies").into_iter().chain(lists).filter_map(toml::Value::as_array).flatten().any(|requirement| {
        let rest = requirement.as_str().and_then(|text| text.trim().strip_prefix(tool));
        rest.is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || "-_.".contains(c)))
    })
}

fn section<'a>(table: &'a toml::Table, tool: &str) -> Option<&'a toml::Value> {
    table.get("tool")?.get(tool)
}

fn poetry_depends_on(table: &toml::Table, tool: &str) -> bool {
    let Some(poetry) = section(table, "poetry") else { return false };
    let groups =
        poetry.get("group").and_then(|groups| groups.as_table()).into_iter().flat_map(|groups| groups.values());
    [poetry].into_iter().chain(groups).any(|group| {
        ["dependencies", "dev-dependencies"]
            .iter()
            .any(|kind| group.get(kind).and_then(|kind| kind.get(tool)).is_some())
    })
}

pub(crate) fn table(file: &Path) -> Option<toml::Table> {
    fs::read_to_string(file).ok()?.parse().ok()
}

/// The folder and the manifest of the package around `folder`.
pub(crate) fn cargo_package(folder: &Path, root: &Path) -> Option<(PathBuf, toml::Table)> {
    folders_up(folder, root).into_iter().find_map(|folder| {
        let manifest = table(&folder.join("Cargo.toml")).filter(|table| table.contains_key("package"))?;
        Some((folder, manifest))
    })
}

/// The edition for `rustfmt`, from the package or from its workspace.
pub(crate) fn rust_edition(folder: &Path, root: &Path) -> Option<String> {
    let (package, manifest) = cargo_package(folder, root)?;
    let edition = manifest.get("package")?.get("edition")?;
    if let Some(edition) = edition.as_str() {
        return Some(edition.to_owned());
    }
    folders_up(&package, root).iter().find_map(|folder| {
        let manifest = table(&folder.join("Cargo.toml"))?;
        Some(manifest.get("workspace")?.get("package")?.get("edition")?.as_str()?.to_owned())
    })
}

#[cfg(test)]
mod test {
    use super::*;

    fn write(root: &Path, files: &[(&str, &str)]) {
        for (name, text) in files {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }

    #[test]
    fn finds_the_manager_of_a_python_project() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        write(
            root,
            &[
                (
                    "poetry/pyproject.toml",
                    "[tool.poetry]\nname = \"a\"\n[tool.poetry.group.dev.dependencies]\nblack = \"*\"\n",
                ),
                (
                    "uv/pyproject.toml",
                    "[project]\nname = \"a\"\n[dependency-groups]\ndev = [\"ruff>=0.5\", \"black-box\"]\n[tool.isort]\nprofile = \"black\"\n",
                ),
                ("uv/uv.lock", ""),
                ("plain/src/a.py", ""),
            ],
        );
        let poetry = Python::around(&root.join("poetry/src"), root);
        assert_eq!((poetry.manager, poetry.folder.as_path()), (Some(Manager::Poetry), root.join("poetry").as_path()));
        assert!(poetry.uses("black") && !poetry.uses("ruff"));
        let uv = Python::around(&root.join("uv"), root);
        assert_eq!(uv.manager, Some(Manager::Uv));
        assert!(uv.uses("ruff") && !uv.uses("black"));
        let plain = Python::around(&root.join("plain/src"), root);
        assert_eq!((plain.manager, plain.folder.as_path()), (None, root));
        assert!(!plain.uses("ruff"));
    }

    #[test]
    fn a_rust_edition_can_come_from_the_workspace() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        write(
            root,
            &[
                ("Cargo.toml", "[workspace]\nmembers = [\"a\"]\n[workspace.package]\nedition = \"2024\"\n"),
                ("a/Cargo.toml", "[package]\nname = \"a\"\nedition.workspace = true\n"),
                ("b/Cargo.toml", "[package]\nname = \"b\"\nedition = \"2021\"\n"),
            ],
        );
        assert_eq!(rust_edition(&root.join("a/src"), root).as_deref(), Some("2024"));
        assert_eq!(rust_edition(&root.join("b/src"), root).as_deref(), Some("2021"));
        assert_eq!(rust_edition(root, root), None);
    }

    #[test]
    fn reads_the_version_of_typescript() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), &[("node_modules/typescript/package.json", r#"{"version": "7.0.2"}"#)]);
        assert_eq!(typescript_version(&folder.path().join("src"), folder.path()), Some(7));
    }

    #[test]
    fn a_broken_package_file_is_skipped() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), &[("a/package.json", "{"), ("package.json", r#"{"devDependencies": {"jest": "30"}}"#)]);
        let packages = Package::around(&folder.path().join("a"), folder.path());
        assert!(packages.len() == 1 && packages[0].depends_on("jest"));
    }
}
