use crate::{Config, Finding};
use anyhow::{Context as _, Result};
use std::path::{Path, PathBuf};

pub struct Package {
    pub name: String,
    depends: Vec<(String, usize)>,
    tests: Vec<(String, usize)>,
}

pub fn read(path: &Path) -> Result<Package> {
    let text = std::fs::read_to_string(path)?;
    parse(&text).with_context(|| format!("cannot read {}", path.display()))
}

fn parse(text: &str) -> Result<Package> {
    let table: toml::Table = text.parse()?;
    let name = table.get("package").and_then(|p| p.get("name")).and_then(|n| n.as_str());
    let section = |key: &str| -> Vec<(String, usize)> {
        let names = table.get(key).and_then(|t| t.as_table()).into_iter().flat_map(|t| t.keys());
        names.map(|name| (name.clone(), line_of(text, key, name))).collect()
    };
    Ok(Package {
        name: name.context("the package has no name")?.into(),
        depends: section("dependencies"),
        tests: section("dev-dependencies"),
    })
}

fn line_of(text: &str, section: &str, name: &str) -> usize {
    let header = format!("[{section}]");
    let mut inside = false;
    for (index, line) in text.lines().enumerate() {
        if line.starts_with('[') {
            inside = line.trim() == header;
        } else if inside && line.split(['=', '.', ' ']).next() == Some(name) {
            return index + 1;
        }
    }
    1
}

pub fn check(config: &Config, package: &Package, path: PathBuf, findings: &mut Vec<Finding>) {
    let mut add = |line, message| {
        findings.push(Finding { path: path.clone(), line, rule: "layers".into(), message });
    };
    let Some(allowed) = config.layers.get(&package.name) else {
        add(1, format!("`{}` is not in the [layers] table. Add it to rules.toml, with what it can use.", package.name));
        return;
    };
    let ours = |name: &String| config.layers.contains_key(name);
    for (name, line) in package.depends.iter().filter(|(name, _)| ours(name)) {
        if !allowed.contains(name) {
            add(
                *line,
                format!(
                    "`{}` cannot depend on `{name}`. Move the shared type to `protocol`, or the call to `engine`.",
                    package.name
                ),
            );
        }
    }
    for (name, line) in package.tests.iter().filter(|(name, _)| ours(name)) {
        if !allowed.contains(name) && !config.tests.can_use.contains(name) && *name != package.name {
            add(*line, format!("The tests of `{}` cannot depend on `{name}`.", package.name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_of_a_dependency() {
        let package = parse(
            "[package]\nname = \"a\"\n\n[dependencies]\nserde.workspace = true\ngit = { path = \"..\" }\n\n[dev-dependencies]\nstage.workspace = true\n",
        )
        .unwrap();
        assert!(package.depends.contains(&("git".into(), 6)) && package.depends.contains(&("serde".into(), 5)));
        assert_eq!(package.tests, [("stage".into(), 9)]);
    }
}
