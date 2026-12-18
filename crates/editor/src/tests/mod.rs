//! The tests of a file, and the run of one of them.
//!
//! [`discover`] reads the text with tree-sitter and gives one case per test and per group of tests. Its command runs
//! only that case, with the runner of the repository. [`run`] runs it and kills all its processes on a cancel.

mod go;
mod javascript;
mod python;
mod run;
mod rust;

pub use run::{Running, run};

use crate::Root;
use protocol::TestCase;
use std::path::Path;
use tree_sitter::{Language, Node, Parser, Tree};

/// The tests of `text`, from the top. Empty if the file has no test or if the repository has no runner for it.
#[tracing::instrument(skip_all, fields(bytes = text.len()))]
pub fn discover(root: &Root, path: &str, text: &str) -> Vec<TestCase> {
    let file = File { root, path, text };
    let mut cases = match Path::new(path).extension().and_then(|extension| extension.to_str()) {
        Some("py") => python::discover(&file),
        Some("go") => go::discover(&file),
        Some("rs") => rust::discover(&file),
        Some("ts" | "mts" | "cts" | "tsx" | "js" | "mjs" | "cjs" | "jsx") => javascript::discover(&file),
        _ => Vec::new(),
    };
    cases.sort_by_key(|case| case.line);
    cases
}

struct File<'a> {
    root: &'a Root,
    path: &'a str,
    text: &'a str,
}

impl<'a> File<'a> {
    fn parse(&self, language: impl Into<Language>) -> Option<Tree> {
        let mut parser = Parser::new();
        parser.set_language(&language.into()).ok()?;
        parser.parse(self.text, None)
    }

    fn text_of(&self, node: Node<'_>) -> &'a str {
        self.text.get(node.byte_range()).unwrap_or_default()
    }

    fn case(&self, name: String, node: Node<'_>, folder: &Path, command: Vec<String>) -> TestCase {
        TestCase {
            name,
            path: self.path.to_owned(),
            line: node.start_position().row as u32 + 1,
            command,
            cwd: folder.to_string_lossy().into_owned(),
        }
    }

    /// The path of the file from `folder`.
    fn inside(&self, folder: &Path) -> String {
        let path = self.root.absolute(self.path);
        path.strip_prefix(folder).unwrap_or(&path).to_string_lossy().into_owned()
    }
}

fn children(node: Node<'_>) -> Vec<Node<'_>> {
    node.named_children(&mut node.walk()).collect()
}

fn escape_regex(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        if r"\^$.|?*+()[]{}".contains(c) {
            result.push('\\');
        }
        result.push(c);
    }
    result
}

/// A command from its parts.
fn command<const N: usize>(parts: [&str; N]) -> Vec<String> {
    parts.map(str::to_owned).to_vec()
}

#[cfg(test)]
mod fixture {
    use super::*;
    use protocol::RepoId;

    pub struct Project {
        _folder: tempfile::TempDir,
        pub root: Root,
    }

    impl Project {
        pub fn new(files: &[(&str, &str)]) -> Self {
            let folder = tempfile::tempdir().unwrap();
            for (name, text) in files {
                let path = folder.path().join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            }
            let root = Root::new(RepoId::from("repo_1"), folder.path());
            Self { _folder: folder, root }
        }

        pub fn discover(&self, path: &str, text: &str) -> Vec<TestCase> {
            discover(&self.root, path, text)
        }

        pub fn folder(&self, name: &str) -> String {
            self.root.path().join(name).to_string_lossy().trim_end_matches('/').to_owned()
        }
    }

    pub fn names(cases: &[TestCase]) -> Vec<(&str, u32)> {
        cases.iter().map(|case| (case.name.as_str(), case.line)).collect()
    }
}
