use std::path::Path;

/// A language that a language server of the app reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Language {
    /// Also JavaScript and Vue.
    TypeScript,
    Python,
    Go,
    Rust,
}

impl Language {
    pub const ALL: [Self; 4] = [Self::TypeScript, Self::Python, Self::Go, Self::Rust];

    pub fn of(path: &str) -> Option<Self> {
        match id(path)? {
            "python" => Some(Self::Python),
            "go" | "go.mod" | "go.work" => Some(Self::Go),
            "rust" => Some(Self::Rust),
            _ => Some(Self::TypeScript),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::TypeScript => "TypeScript",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::Rust => "Rust",
        }
    }
}

/// The identifier of the language in the language server protocol.
pub(crate) fn id(path: &str) -> Option<&'static str> {
    let path = Path::new(path);
    match path.file_name()?.to_str()? {
        "go.mod" => return Some("go.mod"),
        "go.work" => return Some("go.work"),
        _ => {}
    }
    Some(match path.extension()?.to_str()? {
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "typescriptreact",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "javascriptreact",
        "vue" => "vue",
        "py" | "pyi" => "python",
        "go" => "go",
        "rs" => "rust",
        _ => return None,
    })
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn finds_the_language_of_a_path() {
        assert_eq!(Language::of("src/App.vue"), Some(Language::TypeScript));
        assert_eq!(Language::of("a/b.cjs"), Some(Language::TypeScript));
        assert_eq!(Language::of("a.pyi"), Some(Language::Python));
        assert_eq!(Language::of("sub/go.mod"), Some(Language::Go));
        assert_eq!(Language::of("README.md"), None);
        assert_eq!(Language::of("Makefile"), None);
        assert_eq!(id("a.tsx"), Some("typescriptreact"));
    }
}
