use crate::path::{extension, file_name, join, parent};
use crate::source::Source;
use std::collections::HashSet;

/// The module of a Go file is its package, so its folder.
pub fn unit(path: &str) -> &str {
    match parent(path) {
        "" => ".",
        folder => folder,
    }
}

/// Finds the folder behind an import of Go.
#[derive(Default)]
pub struct Resolver {
    /// Module path and folder, from the longest path.
    modules: Vec<(String, String)>,
    packages: HashSet<String>,
}

impl Resolver {
    pub fn new(source: &dyn Source, all: &[String], sources: &HashSet<String>) -> Self {
        let mut modules: Vec<(String, String)> = all
            .iter()
            .filter(|path| file_name(path) == "go.mod")
            .filter_map(|path| Some((module_path(&source.read(path)?)?, parent(path).to_string())))
            .collect();
        modules.sort_by_key(|(module, _)| std::cmp::Reverse(module.len()));
        let packages = sources.iter().filter(|path| extension(path) == "go").map(|path| unit(path).to_string());
        Self { modules, packages: packages.collect() }
    }

    pub fn resolve(&self, spec: &str) -> Option<String> {
        self.modules.iter().find_map(|(module, folder)| {
            let rest = spec.strip_prefix(module.as_str())?;
            if !rest.is_empty() && !rest.starts_with('/') {
                return None;
            }
            let path = join(folder, rest)?;
            let path = if path.is_empty() { ".".to_string() } else { path };
            self.packages.contains(&path).then_some(path)
        })
    }

    pub fn has_package(&self, package: &str) -> bool {
        self.packages.contains(package)
    }

    /// The import path of a package of this repository.
    pub fn import_path(&self, package: &str) -> Option<String> {
        self.modules.iter().filter(|(_, folder)| folder.is_empty() || package.starts_with(folder.as_str())).find_map(
            |(module, folder)| {
                let rest = package.strip_prefix(folder.as_str())?.trim_start_matches('/');
                Some(if rest.is_empty() || rest == "." { module.clone() } else { format!("{module}/{rest}") })
            },
        )
    }
}

pub fn module_path(text: &str) -> Option<String> {
    let line = text.lines().find_map(|line| line.trim().strip_prefix("module "))?;
    let path = line.split("//").next()?.trim().trim_matches('"');
    (!path.is_empty()).then(|| path.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::Memory;

    fn resolver(files: &[(&str, &str)]) -> Resolver {
        let source = Memory::new(files.iter().copied());
        let paths = source.files();
        Resolver::new(&source, &paths, &paths.iter().cloned().collect())
    }

    #[test]
    fn a_package_is_a_folder_under_the_module_path() {
        let resolver = resolver(&[
            ("go.mod", "// Package file\nmodule example.test/app // main\n\ngo 1.22\n"),
            ("main.go", "package main"),
            ("internal/store/pg.go", "package store"),
        ]);
        assert_eq!(resolver.resolve("example.test/app/internal/store").as_deref(), Some("internal/store"));
        assert_eq!(resolver.resolve("example.test/app").as_deref(), Some("."));
        assert_eq!(resolver.resolve("example.test/app/missing"), None);
        assert_eq!(resolver.resolve("example.test/application"), None);
        assert_eq!(resolver.resolve("fmt"), None);
        assert_eq!(resolver.import_path("internal/store").as_deref(), Some("example.test/app/internal/store"));
        assert_eq!(resolver.import_path(".").as_deref(), Some("example.test/app"));
    }

    #[test]
    fn the_longest_module_path_wins() {
        let resolver = resolver(&[
            ("go.mod", "module example.test/app\n"),
            ("tools/go.mod", "module example.test/app/tools\n"),
            ("tools/gen/a.go", "package gen"),
        ]);
        assert_eq!(resolver.resolve("example.test/app/tools/gen").as_deref(), Some("tools/gen"));
        assert_eq!(resolver.import_path("tools/gen").as_deref(), Some("example.test/app/tools/gen"));
    }
}
