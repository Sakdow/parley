use crate::path::{extension, file_name};

/// A language whose imports the map reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    TypeScript,
    Tsx,
    JavaScript,
    Vue,
    Python,
    Go,
}

/// What a file is for the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Source(Lang),
    Sql,
    /// Source code in a language that the map cannot read.
    Unread(&'static str),
    Test,
    Doc,
    /// Generated or vendored. Nobody reviews it.
    Skipped,
    /// Configuration and data.
    Other,
}

const SKIPPED_FOLDERS: &[&str] = &[
    "node_modules",
    "bower_components",
    "vendor",
    "third_party",
    "site-packages",
    "__pycache__",
    "venv",
    ".venv",
    ".git",
    ".next",
    ".nuxt",
    ".output",
    ".yarn",
    "dist",
    "build",
    "out",
    "target",
    "coverage",
    "generated",
    "__generated__",
];

const SKIPPED_FILES: &[&str] = &[
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "poetry.lock",
    "uv.lock",
    "pipfile.lock",
    "cargo.lock",
    "composer.lock",
    "go.sum",
];

const SKIPPED_ENDINGS: &[&str] =
    &[".min.js", ".min.css", ".map", ".snap", ".pb.go", "_pb2.py", "_pb2_grpc.py", ".pb.ts", ".gen.go", ".gen.ts"];

const TEST_FOLDERS: &[&str] = &[
    "test",
    "tests",
    "__tests__",
    "mocks",
    "__mocks__",
    "__fixtures__",
    "spec",
    "specs",
    "e2e",
    "testdata",
    "fixtures",
    "cypress",
];

const DOC_FOLDERS: &[&str] = &["doc", "docs", "documentation"];

/// Sorts a file by its path, without its content.
pub fn part(path: &str) -> Part {
    let lower = path.to_ascii_lowercase();
    let name = file_name(&lower);
    let folders = || lower.split('/').rev().skip(1);

    if folders().any(|folder| SKIPPED_FOLDERS.contains(&folder))
        || SKIPPED_FILES.contains(&name)
        || SKIPPED_ENDINGS.iter().any(|ending| name.ends_with(ending))
        || name.contains(".generated.")
    {
        return Part::Skipped;
    }
    if is_doc(name) {
        return Part::Doc;
    }
    let part = by_extension(extension(name));
    if part == Part::Other {
        return if folders().any(|folder| DOC_FOLDERS.contains(&folder)) { Part::Doc } else { Part::Other };
    }
    if folders().any(|folder| TEST_FOLDERS.contains(&folder)) || is_test(name) { Part::Test } else { part }
}

fn is_doc(name: &str) -> bool {
    match extension(name) {
        "md" | "mdx" | "rst" | "adoc" => true,
        "txt" => !name.starts_with("requirements") && !name.starts_with("constraints"),
        "" => ["license", "changelog", "readme", "notice", "authors", "contributing"].contains(&name),
        _ => false,
    }
}

fn is_test(name: &str) -> bool {
    name == "conftest.py"
        || (name.starts_with("test_") && name.ends_with(".py"))
        || name.ends_with("_test.py")
        || name.ends_with("_test.go")
        || [".test.", ".spec.", ".cy.", ".e2e."].iter().any(|mark| name.contains(mark))
}

fn by_extension(extension: &str) -> Part {
    match extension {
        "ts" | "mts" | "cts" => Part::Source(Lang::TypeScript),
        "tsx" => Part::Source(Lang::Tsx),
        "js" | "jsx" | "mjs" | "cjs" => Part::Source(Lang::JavaScript),
        "vue" => Part::Source(Lang::Vue),
        "py" | "pyi" => Part::Source(Lang::Python),
        "go" => Part::Source(Lang::Go),
        "sql" => Part::Sql,
        "rs" => Part::Unread("Rust"),
        "java" => Part::Unread("Java"),
        "kt" | "kts" => Part::Unread("Kotlin"),
        "scala" => Part::Unread("Scala"),
        "groovy" => Part::Unread("Groovy"),
        "c" | "h" => Part::Unread("C"),
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => Part::Unread("C++"),
        "cs" => Part::Unread("C#"),
        "php" => Part::Unread("PHP"),
        "rb" => Part::Unread("Ruby"),
        "swift" => Part::Unread("Swift"),
        "dart" => Part::Unread("Dart"),
        "ex" | "exs" => Part::Unread("Elixir"),
        "erl" => Part::Unread("Erlang"),
        "hs" => Part::Unread("Haskell"),
        "clj" | "cljs" => Part::Unread("Clojure"),
        "lua" => Part::Unread("Lua"),
        "pl" | "pm" => Part::Unread("Perl"),
        "r" => Part::Unread("R"),
        "jl" => Part::Unread("Julia"),
        "zig" => Part::Unread("Zig"),
        "sh" | "bash" | "zsh" => Part::Unread("Shell"),
        "ps1" => Part::Unread("PowerShell"),
        "svelte" => Part::Unread("Svelte"),
        "astro" => Part::Unread("Astro"),
        _ => Part::Other,
    }
}

/// The language of a source file that the map reads.
pub fn lang(path: &str) -> Option<Lang> {
    match part(path) {
        Part::Source(lang) => Some(lang),
        _ => None,
    }
}

/// The language of a file with code that the map reads, a test too.
pub fn by_name(path: &str) -> Option<Lang> {
    match (part(path), by_extension(extension(&path.to_ascii_lowercase()))) {
        (Part::Source(_) | Part::Test, Part::Source(lang)) => Some(lang),
        _ => None,
    }
}

/// The language of a file by its extension alone, for a file that the user opens.
pub fn by_extension_of(path: &str) -> Option<Lang> {
    match by_extension(extension(&path.to_ascii_lowercase())) {
        Part::Source(lang) => Some(lang),
        _ => None,
    }
}

/// A text file that can contain the name of something from another repository.
pub fn is_searchable(path: &str) -> bool {
    const BINARY: &[&str] = &[
        "png", "jpg", "jpeg", "gif", "webp", "ico", "svg", "pdf", "woff", "woff2", "ttf", "otf", "eot", "zip", "gz",
        "tar", "tgz", "7z", "jar", "wasm", "so", "dylib", "dll", "exe", "mp3", "mp4", "mov", "webm", "db", "sqlite",
        "parquet", "pyc", "css", "scss", "less", "lock", "log", "csv",
    ];
    !matches!(part(path), Part::Skipped | Part::Doc) && !BINARY.contains(&extension(path).to_ascii_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_files_by_what_they_are() {
        for (path, expected) in [
            ("pages/query.py", Part::Source(Lang::Python)),
            ("src/App.tsx", Part::Source(Lang::Tsx)),
            ("src/card.vue", Part::Source(Lang::Vue)),
            ("cmd/main.go", Part::Source(Lang::Go)),
            ("docs/conf.py", Part::Source(Lang::Python)),
            ("db/001_init.sql", Part::Sql),
            ("src/lib.rs", Part::Unread("Rust")),
            ("tests/test_query.py", Part::Test),
            ("pages/test_query.py", Part::Test),
            ("src/card.spec.ts", Part::Test),
            ("store/store_test.go", Part::Test),
            ("README.md", Part::Doc),
            ("docs/schema.png", Part::Doc),
            ("LICENSE", Part::Doc),
            ("requirements.txt", Part::Other),
            ("package.json", Part::Other),
            ("package-lock.json", Part::Skipped),
            ("node_modules/x/index.js", Part::Skipped),
            ("api/user.pb.go", Part::Skipped),
            ("web/dist/app.js", Part::Skipped),
        ] {
            assert_eq!(part(path), expected, "{path}");
        }
    }

    #[test]
    fn a_file_named_like_a_folder_is_not_skipped() {
        assert_eq!(part("scripts/build.ts"), Part::Source(Lang::TypeScript));
        assert_eq!(part("src/latest.py"), Part::Source(Lang::Python));
    }

    #[test]
    fn documents_and_pictures_are_not_searched() {
        assert!(is_searchable("flows/main.json"));
        assert!(is_searchable("src/a.php"));
        assert!(!is_searchable("README.md"));
        assert!(!is_searchable("logo.PNG"));
        assert!(!is_searchable("vendor/a.go"));
    }
}
