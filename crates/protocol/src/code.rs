use crate::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    pub status: FileStatus,
    pub added: u32,
    pub removed: u32,
    pub hunks: Vec<Hunk>,
    pub binary: bool,
    /// Too large to show. The counts are right and `hunks` is empty.
    pub cut: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hunk {
    pub old_start: u32,
    pub new_start: u32,
    /// The function or the class around the hunk.
    pub context: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

impl DiffLine {
    pub fn kind(&self) -> LineKind {
        match (self.old, self.new) {
            (Some(_), None) => LineKind::Removed,
            (None, Some(_)) => LineKind::Added,
            _ => LineKind::Same,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    Same,
    Added,
    Removed,
}

/// What a file is for the person who reviews it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FilePart {
    Source,
    Test,
    /// Documents, configuration, data and generated files.
    Other,
}

/// Sorts a file by its path. The rule agrees with the map of the architecture.
pub fn file_part(path: &str) -> FilePart {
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
    const OTHER_FOLDERS: &[&str] = &["node_modules", "vendor", "third_party", "dist", "generated", "__generated__"];
    const SOURCE: &[&str] = &[
        "ts", "mts", "cts", "tsx", "js", "jsx", "mjs", "cjs", "vue", "svelte", "astro", "py", "pyi", "go", "sql", "rs",
        "java", "kt", "kts", "scala", "groovy", "c", "h", "cc", "cpp", "cxx", "hpp", "hh", "cs", "php", "rb", "swift",
        "dart", "ex", "exs", "erl", "hs", "clj", "cljs", "lua", "pl", "pm", "r", "jl", "zig", "sh", "bash", "zsh",
        "ps1", "css", "scss", "less", "html", "proto", "graphql",
    ];
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let in_folder = |folders: &[&str]| lower.split('/').rev().skip(1).any(|folder| folders.contains(&folder));
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    let generated = [".min.js", ".min.css", ".pb.go", "_pb2.py", "_pb2_grpc.py", ".pb.ts", ".gen.go", ".gen.ts"];
    if !SOURCE.contains(&extension)
        || in_folder(OTHER_FOLDERS)
        || generated.iter().any(|ending| name.ends_with(ending))
        || name.contains(".generated.")
    {
        return FilePart::Other;
    }
    let is_test = name == "conftest.py"
        || (name.starts_with("test_") && name.ends_with(".py"))
        || name.ends_with("_test.py")
        || name.ends_with("_test.go")
        || [".test.", ".spec.", ".cy.", ".e2e."].iter().any(|mark| name.contains(mark));
    if is_test || in_folder(TEST_FOLDERS) { FilePart::Test } else { FilePart::Source }
}

/// The changes of a thread in one repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoChanges {
    pub repo: RepoId,
    pub branch: Option<String>,
    pub files: Vec<FileDiff>,
    /// The files of the list that a turn of the thread changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_claude: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeEntry {
    pub name: String,
    /// Relative to the repository.
    pub path: String,
    pub dir: bool,
    pub ignored: bool,
    pub rule: Option<RuleMark>,
    pub changed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleMark {
    Covered,
    /// A proposed rule or a stale line waits for the user.
    Waiting,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileText {
    pub repo: RepoId,
    pub path: String,
    pub text: String,
    pub hash: String,
    /// Lines that differ from the last commit, from 1, both ends included.
    pub changed: Vec<(u32, u32)>,
    pub binary: bool,
    /// The file is an image. An SVG has its text too.
    #[serde(default)]
    pub image: Option<ImageInfo>,
}

/// What the user reads of an image, and what the window loads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageInfo {
    pub kind: ImageKind,
    /// The image itself, or a smaller copy if it is too large for a window.
    pub shown: PathBuf,
    /// The width and the height of the image in the file, in pixels. `None` for an SVG, and for an image that the
    /// engine cannot read.
    pub size: Option<(u32, u32)>,
    /// The size of the file.
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageKind {
    Png,
    Jpeg,
    Gif,
    WebP,
    Bmp,
    Ico,
    Tiff,
    Qoi,
    Svg,
}

impl ImageKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Gif => "GIF",
            Self::WebP => "WebP",
            Self::Bmp => "BMP",
            Self::Ico => "ICO",
            Self::Tiff => "TIFF",
            Self::Qoi => "QOI",
            Self::Svg => "SVG",
        }
    }

    /// The kind that the name of a file promises.
    pub fn of_path(path: &str) -> Option<Self> {
        let (_, extension) = path.rsplit_once('.')?;
        Some(match extension.to_ascii_lowercase().as_str() {
            "png" => Self::Png,
            "jpg" | "jpeg" => Self::Jpeg,
            "gif" => Self::Gif,
            "webp" => Self::WebP,
            "bmp" => Self::Bmp,
            "ico" => Self::Ico,
            "tif" | "tiff" => Self::Tiff,
            "qoi" => Self::Qoi,
            "svg" => Self::Svg,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub repo: RepoId,
    pub path: String,
    /// From 1.
    pub line: u32,
    /// From 1, in UTF-16 units as in the language server protocol.
    pub column: u32,
    /// The text of the line.
    pub text: String,
}

/// A name that a file declares, or a title of a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Symbol {
    pub path: String,
    pub name: String,
    pub kind: SymbolKind,
    /// From 1.
    pub line: u32,
    /// 1 for a method of a class or for a title under the first one.
    pub depth: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    Function,
    Type,
    Value,
    Title,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub place: Place,
    pub end_line: u32,
    pub end_column: u32,
    pub level: Level,
    pub text: String,
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Error,
    Warning,
    Info,
    Hint,
}

/// The program that understands one language in one repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageServer {
    pub repo: RepoId,
    pub language: String,
    pub state: LanguageState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguageState {
    /// The user decides. If `private` is false, the user runs the command, because it changes more than the app.
    Missing {
        tool: String,
        command: String,
        megabytes: u32,
        private: bool,
    },
    Installing,
    Starting,
    /// It answers, but it still reads the repository.
    Loading {
        detail: String,
        percent: Option<u32>,
    },
    Ready {
        warning: Option<String>,
    },
    Stopped,
    Crashed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoverCard {
    pub signature: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Completion {
    pub label: String,
    pub detail: String,
    pub insert: String,
    pub kind: String,
}

/// A replacement in one file. Positions start at 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEdit {
    pub path: String,
    pub from: (u32, u32),
    pub to: (u32, u32),
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fix {
    pub title: String,
    pub edits: Vec<TextEdit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlameLine {
    pub line: u32,
    pub sha: String,
    pub author: String,
    pub at: Timestamp,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestCase {
    pub name: String,
    pub path: String,
    pub line: u32,
    /// The program and its arguments.
    pub command: Vec<String>,
    pub cwd: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestState {
    Running,
    Passed { ms: u64 },
    Failed { ms: u64, output: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugFrame {
    pub id: i64,
    pub name: String,
    pub path: Option<String>,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugVariable {
    pub name: String,
    pub value: String,
    pub kind: String,
    /// More than 0 if the variable has children to read.
    pub children: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugState {
    pub running: bool,
    pub stopped: Option<String>,
    pub frames: Vec<DebugFrame>,
    pub variables: Vec<DebugVariable>,
    pub output: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_gives_the_part_of_a_file() {
        for (path, part) in [
            ("pages/query.py", FilePart::Source),
            ("src/App.tsx", FilePart::Source),
            ("db/001_init.sql", FilePart::Source),
            ("tests/test_query.py", FilePart::Test),
            ("src/card.spec.ts", FilePart::Test),
            ("store/store_test.go", FilePart::Test),
            ("README.md", FilePart::Other),
            ("package.json", FilePart::Other),
            ("poetry.lock", FilePart::Other),
            ("api/user.pb.go", FilePart::Other),
            ("vendor/a.go", FilePart::Other),
        ] {
            assert_eq!(file_part(path), part, "{path}");
        }
    }
}
