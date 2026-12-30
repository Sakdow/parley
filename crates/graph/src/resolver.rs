use crate::import::Import;
use crate::part::{Lang, Part, lang, part};
use crate::source::Source;
use crate::{go, node, python};
use std::collections::{HashMap, HashSet};

/// Finds the modules behind the imports of one version of a repository.
#[derive(Default)]
pub struct Resolver {
    files: HashSet<String>,
    node: node::Resolver,
    python: python::Resolver,
    go: go::Resolver,
    exact_names: HashMap<String, Vec<String>>,
}

impl Resolver {
    #[tracing::instrument(skip_all, fields(files = all.len()))]
    pub fn new(source: &dyn Source, all: &[String]) -> Self {
        let kept: Vec<String> = all.iter().filter(|path| part(path) != Part::Skipped).cloned().collect();
        let files: HashSet<String> = kept.iter().filter(|path| lang(path).is_some()).cloned().collect();
        let node = node::Resolver::new(source, &kept);
        Self {
            exact_names: node.exact_names(&files),
            node,
            python: python::Resolver::new(&kept),
            go: go::Resolver::new(source, &kept, &files),
            files,
        }
    }

    /// The modules that an import of a file names. Empty for a package of another project.
    pub fn targets(&self, from: &str, lang: Lang, import: &Import) -> Vec<String> {
        match lang {
            Lang::Python => self.python.resolve(&self.files, from, import),
            Lang::Go => self.go.resolve(&import.spec).into_iter().collect(),
            _ => self.node.resolve(&self.files, from, &import.spec).into_iter().collect(),
        }
    }

    /// The files with code of a module.
    pub fn files_of(&self, module: &str) -> Vec<String> {
        if self.files.contains(module) {
            return vec![module.into()];
        }
        let is_here = |path: &&String| lang(path) == Some(Lang::Go) && go::unit(path) == module;
        let mut files: Vec<_> = self.files.iter().filter(is_here).cloned().collect();
        files.sort_unstable();
        files
    }

    pub fn has_package(&self, package: &str) -> bool {
        self.go.has_package(package)
    }

    /// Texts of which one is in each file that imports this file.
    pub fn marks(&self, path: &str) -> Vec<String> {
        use crate::path::{file_name, parent, stem};
        let folder = file_name(parent(path));
        match lang(path) {
            None => Vec::new(),
            Some(Lang::Go) => self.go.import_path(go::unit(path)).into_iter().collect(),
            Some(Lang::Python) if stem(path) == "__init__" => {
                ["from .", folder].into_iter().filter(|mark| !mark.is_empty()).map(str::to_string).collect()
            }
            Some(Lang::Python) => vec![stem(path).into()],
            Some(_) => {
                let mut marks = self.exact_names.get(path).cloned().unwrap_or_default();
                if stem(path) == "index" {
                    marks.extend(["'.'", "\".\"", "..'", "..\"", "./'", "./\""].map(str::to_string));
                    marks.extend((!folder.is_empty()).then(|| folder.to_string()));
                } else {
                    marks.push(stem(path).into());
                }
                marks
            }
        }
    }
}

/// The module of a file in the map.
pub fn unit(path: &str, lang: Lang) -> &str {
    if lang == Lang::Go { go::unit(path) } else { path }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import;
    use crate::source::Memory;

    /// An importer that the marks miss would be a link that the map loses.
    #[test]
    fn the_marks_of_a_file_are_in_each_file_that_imports_it() {
        let source = Memory::new([
            ("go.mod", "module example.test/app"),
            ("store/pg.go", "package store"),
            ("main.go", "package main\nimport \"example.test/app/store\""),
            ("tsconfig.json", r#"{ "compilerOptions": { "paths": { "conf": ["./web/settings.ts"] } } }"#),
            ("lib/package.json", r#"{ "name": "@team/lib" }"#),
            ("lib/src/index.ts", ""),
            ("web/settings.ts", ""),
            ("web/parts/index.ts", "import x from '../card'"),
            ("web/parts/list.ts", "import x from '.'\nimport y from '..'\n"),
            ("web/index.ts", "import x from \"./parts/\"\nimport y from 'conf'\nimport z from '@team/lib'\n"),
            ("web/card.vue", "<script>\nimport x from './parts'\n</script>"),
            ("pages/__init__.py", "from .api import x"),
            ("pages/api.py", "from . import VERSION\nfrom pages import other"),
            ("run.py", "import pages\nimport pages.api"),
        ]);
        let resolver = Resolver::new(&source, &source.files());
        let mut links = 0;
        for from in source.files() {
            let (Some(from_lang), Some(text)) = (lang(&from), source.read(&from)) else { continue };
            for import in import::read(from_lang, &text) {
                for target in resolver.targets(&from, from_lang, &import) {
                    links += 1;
                    let files = source
                        .files()
                        .into_iter()
                        .filter(|path| lang(path).is_some_and(|lang| unit(path, lang) == target));
                    for file in files {
                        let marks = resolver.marks(&file);
                        assert!(marks.iter().any(|mark| text.contains(mark)), "{from} imports {file}: {marks:?}");
                    }
                }
            }
        }
        assert_eq!(links, 13);
    }
}
