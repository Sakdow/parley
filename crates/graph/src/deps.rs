use crate::path::{file_name, parent};
use toml::{Table, Value};

/// A package of another project that a manifest asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    pub name: String,
    /// From 1.
    pub line: u32,
    /// Only for the work on the project.
    pub development: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Manifest {
    Node,
    PyProject,
    Requirements,
    Go,
}

pub fn manifest(path: &str) -> Option<Manifest> {
    match file_name(path) {
        "package.json" => Some(Manifest::Node),
        "pyproject.toml" => Some(Manifest::PyProject),
        "go.mod" => Some(Manifest::Go),
        name if name.ends_with(".txt")
            && (name.starts_with("requirements") || parent(path).ends_with("requirements")) =>
        {
            Some(Manifest::Requirements)
        }
        _ => None,
    }
}

impl Manifest {
    /// Manifests of the same language share their names.
    pub fn is_same_language(self, other: Self) -> bool {
        let python = |manifest| matches!(manifest, Self::PyProject | Self::Requirements);
        self == other || (python(self) && python(other))
    }

    /// The name of the project of this manifest. Other projects of the repository can depend on it.
    pub fn own_name(self, text: &str) -> Option<String> {
        match self {
            Self::Node => Some(serde_json::from_str::<serde_json::Value>(text).ok()?["name"].as_str()?.into()),
            Self::PyProject => {
                let table: Table = text.parse().ok()?;
                let project = table.get("project").or_else(|| table.get("tool")?.get("poetry"))?;
                Some(python_name(project.get("name")?.as_str()?))
            }
            Self::Requirements => None,
            Self::Go => crate::go::module_path(text),
        }
    }

    pub fn dependencies(self, path: &str, text: &str) -> Vec<Dependency> {
        match self {
            Self::Node => node(text).unwrap_or_default(),
            Self::PyProject => pyproject(text).unwrap_or_default(),
            Self::Requirements => requirements(path, text),
            Self::Go => go(text),
        }
    }
}

fn node(text: &str) -> Option<Vec<Dependency>> {
    let package: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut found = Vec::new();
    for (section, development) in [
        ("dependencies", false),
        ("peerDependencies", false),
        ("optionalDependencies", false),
        ("devDependencies", true),
    ] {
        for name in package[section].as_object().into_iter().flatten().map(|(name, _)| name) {
            let line = line_after(text, &format!("\"{section}\""), &format!("\"{name}\""));
            found.push(Dependency { name: name.clone(), line, development });
        }
    }
    // The order of the keys of a JSON object depends on the features of serde_json in the build.
    found.sort_by_key(|dependency| (dependency.development, dependency.line));
    Some(found)
}

fn pyproject(text: &str) -> Option<Vec<Dependency>> {
    let table: Table = text.parse().ok()?;
    let mut found = Vec::new();
    let mut list = |section: &str, value: Option<&Value>, development: bool| {
        for wanted in value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            let line = line_after(text, section, wanted);
            found.push(Dependency { name: python_name(wanted), line, development });
        }
    };
    let project = table.get("project");
    list("dependencies", project.and_then(|project| project.get("dependencies")), false);
    for (group, value) in entries(project.and_then(|project| project.get("optional-dependencies"))) {
        list(group, Some(value), is_development(group));
    }
    for (group, value) in entries(table.get("dependency-groups")) {
        list(group, Some(value), true);
    }

    let poetry = table.get("tool").and_then(|tool| tool.get("poetry"));
    let mut keys = |section: &str, value: Option<&Value>, development: bool| {
        for (name, _) in entries(value).filter(|(name, _)| *name != "python") {
            let line =
                line_after(text, section, &format!("\n{name}")).max(line_after(text, section, &format!("\n\"{name}")));
            found.push(Dependency { name: python_name(name), line, development });
        }
    };
    keys("[tool.poetry.dependencies]", poetry.and_then(|poetry| poetry.get("dependencies")), false);
    keys("[tool.poetry.dev-dependencies]", poetry.and_then(|poetry| poetry.get("dev-dependencies")), true);
    for (group, value) in entries(poetry.and_then(|poetry| poetry.get("group"))) {
        let section = format!("[tool.poetry.group.{group}.dependencies]");
        keys(&section, value.get("dependencies"), true);
    }
    Some(found)
}

fn entries(value: Option<&Value>) -> impl Iterator<Item = (&str, &Value)> {
    value.and_then(Value::as_table).into_iter().flatten().map(|(name, value)| (name.as_str(), value))
}

fn is_development(group: &str) -> bool {
    ["dev", "test", "lint", "doc", "type"].iter().any(|word| group.to_ascii_lowercase().contains(word))
}

fn requirements(path: &str, text: &str) -> Vec<Dependency> {
    let development = is_development(file_name(path));
    text.lines()
        .enumerate()
        .filter_map(|(at, line)| {
            let wanted = line.split('#').next()?.trim();
            let is_package = wanted.starts_with(|first: char| first.is_ascii_alphanumeric()) && !wanted.contains("://");
            let is_package = is_package || wanted.contains(" @ ");
            is_package.then(|| Dependency { name: python_name(wanted), line: at as u32 + 1, development })
        })
        .collect()
}

fn go(text: &str) -> Vec<Dependency> {
    let mut found = Vec::new();
    let mut inside = false;
    for (at, line) in text.lines().enumerate() {
        let line = line.trim();
        let wanted = match line.strip_prefix("require") {
            Some(rest) if rest.trim_start().starts_with('(') => {
                inside = true;
                continue;
            }
            Some(rest) => rest.trim(),
            None if inside && line == ")" => {
                inside = false;
                continue;
            }
            None if inside => line,
            None => continue,
        };
        if wanted.is_empty() || wanted.starts_with("//") || wanted.ends_with("// indirect") {
            continue;
        }
        if let Some(name) = wanted.split_whitespace().next() {
            found.push(Dependency { name: name.trim_matches('"').into(), line: at as u32 + 1, development: false });
        }
    }
    found
}

/// `Some_Package[extra]>=1.0` is the package `some-package`.
fn python_name(wanted: &str) -> String {
    let end = wanted.find(|letter: char| !letter.is_ascii_alphanumeric() && !"-_.".contains(letter));
    wanted[..end.unwrap_or(wanted.len())].to_ascii_lowercase().replace(['_', '.'], "-")
}

/// The line of the first `wanted` after `section`, from 1.
fn line_after(text: &str, section: &str, wanted: &str) -> u32 {
    let start = text.find(section).map_or(0, |at| at + section.len());
    let at = text[start..].find(wanted).map_or(start, |at| start + at + wanted.len());
    text[..at].matches('\n').count() as u32 + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(path: &str, text: &str) -> Vec<(String, u32, bool)> {
        let found = manifest(path).unwrap().dependencies(path, text);
        found.into_iter().map(|one| (one.name, one.line, one.development)).collect()
    }

    fn expect(list: &[(&str, u32, bool)]) -> Vec<(String, u32, bool)> {
        list.iter().map(|(name, line, development)| (name.to_string(), *line, *development)).collect()
    }

    #[test]
    fn knows_the_manifests() {
        assert_eq!(manifest("a/package.json"), Some(Manifest::Node));
        assert_eq!(manifest("requirements-dev.txt"), Some(Manifest::Requirements));
        assert_eq!(manifest("requirements/base.txt"), Some(Manifest::Requirements));
        assert_eq!(manifest("notes.txt"), None);
        assert!(Manifest::PyProject.is_same_language(Manifest::Requirements));
        assert!(!Manifest::Go.is_same_language(Manifest::Node));
    }

    #[test]
    fn package_json() {
        let text = "{\n  \"name\": \"@team/app\",\n  \"devDependencies\": {\n    \"vite\": \"5\"\n  },\n  \"dependencies\": {\n    \"vue\": \"3\",\n    \"@scope/x\": \"1\"\n  }\n}";
        assert_eq!(read("package.json", text), expect(&[("vue", 7, false), ("@scope/x", 8, false), ("vite", 4, true)]));
        assert_eq!(Manifest::Node.own_name(text).as_deref(), Some("@team/app"));
        assert!(read("package.json", "{ broken").is_empty());
    }

    #[test]
    fn pyproject_of_the_standard() {
        let text = "[project]\nname = \"My_App\"\ndependencies = [\n  \"Some_Lib[extra]>=1\",\n  \"other\",\n]\n\n[project.optional-dependencies]\npdf = [\"reader\"]\n\n[dependency-groups]\ndev = [\"linter\"]\n";
        assert_eq!(
            read("pyproject.toml", text),
            expect(&[("some-lib", 4, false), ("other", 5, false), ("reader", 9, false), ("linter", 12, true)])
        );
        assert_eq!(Manifest::PyProject.own_name(text).as_deref(), Some("my-app"));
    }

    #[test]
    fn pyproject_of_poetry() {
        let text = "[tool.poetry]\nname = \"app\"\n\n[tool.poetry.dependencies]\npython = \"^3.12\"\nclient = \"^1\"\n\n[tool.poetry.group.dev.dependencies]\nrunner = \"^8\"\n";
        assert_eq!(read("pyproject.toml", text), expect(&[("client", 6, false), ("runner", 9, true)]));
        assert_eq!(Manifest::PyProject.own_name(text).as_deref(), Some("app"));
    }

    #[test]
    fn requirements_files() {
        let text = "# base\n-r other.txt\nclient==1.2 # why\nhttps://forge.test/x.zip\nlocal @ file:///x\n\n";
        assert_eq!(read("requirements.txt", text), expect(&[("client", 3, false), ("local", 5, false)]));
        assert!(read("requirements-dev.txt", "runner").first().unwrap().2);
    }

    #[test]
    fn go_mod() {
        let text = "module example.test/app\n\nrequire example.test/one v1.0.0\n\nrequire (\n\texample.test/two v1.0.0\n\texample.test/three v1.0.0 // indirect\n)\n";
        assert_eq!(read("go.mod", text), expect(&[("example.test/one", 3, false), ("example.test/two", 6, false)]));
    }
}
