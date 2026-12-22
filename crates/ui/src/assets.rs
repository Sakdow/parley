use gpui_kit::{AssetSource, Result, SharedString};
use std::borrow::Cow;

/// The icons of the app, then those that the components of the toolkit need.
pub struct Assets;

macro_rules! icons {
    ($($variant:ident $file:literal),* $(,)?) => {
        /// All the icons have the same grid of 16 px and the same stroke.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Icon { $($variant),* }

        impl Icon {
            pub const ALL: &[Self] = &[$(Self::$variant),*];

            pub fn path(self) -> &'static str {
                match self { $(Self::$variant => concat!("app/", $file, ".svg")),* }
            }

            fn bytes(path: &str) -> Option<&'static [u8]> {
                match path {
                    $(concat!("app/", $file, ".svg") => Some(include_bytes!(concat!("../assets/icons/", $file, ".svg"))),)*
                    _ => None,
                }
            }
        }
    };
}

icons! {
    ArrowDown "arrow_down", ArrowLeft "arrow_left", ArrowRight "arrow_right", ArrowUp "arrow_up", Attach "attach", Branch "branch", Breakpoint "breakpoint", Bug "bug", Changes "changes", Check "check",
    ChevronDown "chevron_down", ChevronLeft "chevron_left", ChevronRight "chevron_right", ChevronUp "chevron_up", Clock "clock", Close "close",
    Cloud "cloud", Copy "copy", Diagram "diagram", Edit "edit", External "external", Expand "expand", Eye "eye", File "file", Folder "folder",
    Gauge "gauge", Goal "goal", Hide "hide", Layers "layers", Link "link", Lock "lock", Maximize "maximize", Message "message",
    Minimize "minimize", Minus "minus", More "more", Panel "panel", Pause "pause", Phone "phone", Play "play", Plus "plus", Pull "pull", Pulse "pulse",
    Refresh "refresh", Repo "repo", Restore "restore", Rule "rule", Search "search", Settings "settings", Setup "setup", Shrink "shrink", Shuffle "shuffle",
    Sidebar "sidebar", Skill "skill", Spinner "spinner", StepIn "step_in", StepOut "step_out", StepOver "step_over", Stop "stop",
    Team "team", Terminal "terminal", Test "test", Trash "trash", Unmaximize "unmaximize", Warning "warning", Window "window",
}

macro_rules! brand {
    ($($file:literal),* $(,)?) => {
        /// The pieces of the mark of the app. Each one is a layer that the app colors.
        fn brand(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("brand/", $file, ".svg") => Some(include_bytes!(concat!("../assets/brand/", $file, ".svg"))),)*
                _ => None,
            }
        }
    };
}

brand! {
    "you", "claude", "you_small", "claude_small", "wave_you_dot", "wave_claude_dot",
    "wave_you_1", "wave_you_2", "wave_you_3", "wave_claude_1", "wave_claude_2", "wave_claude_3",
    "wave_small_you_dot", "wave_small_claude_dot", "wave_small_you_1", "wave_small_you_2", "wave_small_claude_1",
    "wave_small_claude_2",
}

macro_rules! file_icons {
    ($($variant:ident: $($shade:ident $file:literal)+),* $(,)?) => {
        /// The kinds of files and of folders that have a drawing of their own.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum FileIcon { $($variant),* }

        impl FileIcon {
            pub const ALL: &[Self] = &[$(Self::$variant),*];

            /// One mask for each color of the drawing, the lowest first.
            pub(crate) fn layers(self) -> &'static [(Shade, &'static str)] {
                match self { $(Self::$variant => &[$((Shade::$shade, concat!("files/", $file, ".svg"))),+]),* }
            }
        }

        fn file_layer(path: &str) -> Option<&'static [u8]> {
            match path {
                $($(concat!("files/", $file, ".svg") => Some(include_bytes!(concat!("../assets/files/", $file, ".svg"))),)+)*
                _ => None,
            }
        }
    };
}

/// The color of a layer of a file icon. None of them is the signal: a file never waits for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shade {
    Soft,
    Faint,
    Blue,
    Violet,
    Rose,
    Amber,
    Sage,
    Claude,
}

file_icons! {
    Bash: Sage "bash.sage", Cargo: Rose "cargo.rose", Changelog: Sage "changelog.sage",
    Claude: Claude "claude.claude", Config: Faint "config.faint", Css: Violet "css.violet", Csv: Sage "csv.sage",
    Database: Amber "database.amber", Diff: Sage "diff.sage" Rose "diff.rose" Soft "diff.soft",
    Docker: Blue "docker.blue", Env: Amber "env.amber", File: Faint "file.faint", Folder: Faint "folder.faint",
    FolderDocs: Faint "folder_docs.faint" Blue "folder_docs.blue",
    FolderDocsOpen: Faint "folder_docs_open.faint" Blue "folder_docs_open.blue",
    FolderGithub: Faint "folder_github.faint", FolderGithubOpen: Faint "folder_github_open.faint",
    FolderNode: Faint "folder_node.faint", FolderNodeOpen: Faint "folder_node_open.faint",
    FolderOpen: Faint "folder_open.faint", FolderSrc: Faint "folder_src.faint" Sage "folder_src.sage",
    FolderSrcOpen: Faint "folder_src_open.faint" Sage "folder_src_open.sage",
    FolderTests: Faint "folder_tests.faint" Sage "folder_tests.sage",
    FolderTestsOpen: Faint "folder_tests_open.faint" Sage "folder_tests_open.sage", Font: Rose "font.rose",
    Git: Faint "git.faint", Go: Blue "go.blue", GoMod: Blue "go_mod.blue", Helm: Blue "helm.blue",
    Html: Rose "html.rose" Soft "html.soft", Image: Amber "image.amber" Sage "image.sage" Blue "image.blue",
    Javascript: Amber "javascript.amber", JavascriptReact: Amber "javascript_react.amber",
    JavascriptTest: Amber "javascript_test.amber", Json: Amber "json.amber", Key: Soft "key.soft",
    License: Soft "license.soft", Lock: Faint "lock.faint", Makefile: Amber "makefile.amber" Soft "makefile.soft",
    Markdown: Blue "markdown.blue", Mermaid: Violet "mermaid.violet", Openapi: Sage "openapi.sage",
    PackageJson: Sage "package_json.sage", Pdf: Rose "pdf.rose", Python: Blue "python.blue" Amber "python.amber",
    Readme: Sage "readme.sage", Rust: Rose "rust.rose", Sass: Rose "sass.rose", Svg: Amber "svg.amber",
    Terraform: Violet "terraform.violet", Test: Sage "test.sage", Text: Faint "text.faint", Toml: Amber "toml.amber",
    Typescript: Blue "typescript.blue",
    TypescriptConfig: Faint "typescript_config.faint" Blue "typescript_config.blue",
    TypescriptDef: Blue "typescript_def.blue", TypescriptReact: Blue "typescript_react.blue",
    TypescriptTest: Blue "typescript_test.blue", Yaml: Rose "yaml.rose", Zip: Soft "zip.soft",
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match Icon::bytes(path).or_else(|| brand(path)).or_else(|| file_layer(path)) {
            Some(bytes) => Ok(Some(Cow::Borrowed(bytes))),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}

pub const SANS: &str = "Geist";
pub const MONO: &str = "Geist Mono";

pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    macro_rules! font {
        ($($name:literal),* $(,)?) => {
            vec![$(Cow::Borrowed(include_bytes!(concat!("../assets/fonts/", $name, ".ttf")).as_slice())),*]
        };
    }
    font![
        "Geist-Regular",
        "Geist-Medium",
        "Geist-SemiBold",
        "Geist-Italic",
        "Geist-SemiBoldItalic",
        "GeistMono-Regular",
        "GeistMono-Medium",
        "GeistMono-Italic",
    ]
}
