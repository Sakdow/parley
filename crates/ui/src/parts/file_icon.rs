//! The icon of a file or of a folder. Its name alone gives it, so a list needs nothing from the disk.

use crate::{FileIcon, Palette, Tokens as _, assets::Shade, size};
use gpui_kit::{Canvas, Hsla, SharedString, Styled as _, TransformationMatrix, canvas, px};

/// The opacity of a file that Git ignores.
const FADED: f32 = 0.55;

/// The icon in the hues of the app. It has one size, because its lines are sharp only on their grid of 16 px.
pub fn file_icon(icon: FileIcon, faded: bool) -> Canvas<()> {
    let layers = canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let opacity = if faded { FADED } else { 1. };
            for (shade, path) in icon.layers() {
                let color = shade.color(cx.colors()).opacity(opacity);
                let path = SharedString::new_static(path);
                if let Err(error) = window.paint_svg(bounds, path, None, TransformationMatrix::default(), color, cx) {
                    tracing::error!(code = "ui.file_icon", %error, "A file icon did not draw");
                }
            }
        },
    );
    layers.size(px(size::ICON)).flex_none()
}

impl Shade {
    fn color(self, c: &Palette) -> Hsla {
        match self {
            Self::Soft => c.text_soft,
            Self::Faint => c.text_faint,
            Self::Blue => c.hues.blue,
            Self::Violet => c.hues.violet,
            Self::Rose => c.hues.rose,
            Self::Amber => c.hues.amber,
            Self::Sage => c.hues.sage,
            Self::Claude => c.claude,
        }
    }
}

impl FileIcon {
    /// The icon of a file, from its name or its path. The whole name comes first, then its double extension, then its
    /// extension.
    pub fn of(path: &str) -> Self {
        let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
        let extension = || name.rsplit_once('.').and_then(|(_, extension)| of_extension(extension));
        of_name(&name).or_else(|| of_end(&name)).or_else(extension).unwrap_or(Self::File)
    }

    /// The icon of a folder, from its name.
    pub fn folder(name: &str, open: bool) -> Self {
        let (closed, opened) = match name.to_ascii_lowercase().as_str() {
            "src" | "source" => (Self::FolderSrc, Self::FolderSrcOpen),
            "test" | "tests" | "__tests__" | "spec" | "specs" | "e2e" | "testdata" | "fixtures" => {
                (Self::FolderTests, Self::FolderTestsOpen)
            }
            "doc" | "docs" | "documentation" => (Self::FolderDocs, Self::FolderDocsOpen),
            ".github" | ".gitea" | ".forgejo" => (Self::FolderGithub, Self::FolderGithubOpen),
            "node_modules" => (Self::FolderNode, Self::FolderNodeOpen),
            _ => (Self::Folder, Self::FolderOpen),
        };
        if open { opened } else { closed }
    }
}

fn of_name(name: &str) -> Option<FileIcon> {
    Some(match name {
        "cargo.toml" => FileIcon::Cargo,
        "package.json" => FileIcon::PackageJson,
        "tsconfig.json" | "jsconfig.json" => FileIcon::TypescriptConfig,
        "go.mod" | "go.work" => FileIcon::GoMod,
        "claude.md" | "claude.local.md" | "agents.md" => FileIcon::Claude,
        "readme" | "readme.md" | "readme.txt" => FileIcon::Readme,
        "changelog" | "changelog.md" | "changes.md" => FileIcon::Changelog,
        "license" | "license.md" | "license.txt" | "license-mit" | "license-apache" | "licence" | "copying"
        | "notice" => FileIcon::License,
        "dockerfile" | "containerfile" | ".dockerignore" | "compose.yaml" | "compose.yml" => FileIcon::Docker,
        "makefile" | "gnumakefile" | "justfile" => FileIcon::Makefile,
        "chart.yaml" | "chart.lock" | "values.yaml" | ".helmignore" | "helmfile.yaml" => FileIcon::Helm,
        "openapi.yaml" | "openapi.yml" | "openapi.json" | "swagger.yaml" | "swagger.yml" | "swagger.json" => {
            FileIcon::Openapi
        }
        "package-lock.json" | "pnpm-lock.yaml" => FileIcon::Lock,
        ".gitignore" | ".gitattributes" | ".gitmodules" | ".gitkeep" | ".mailmap" | "codeowners" => FileIcon::Git,
        ".env" | ".envrc" => FileIcon::Env,
        ".bashrc" | ".bash_profile" | ".zshrc" | ".zprofile" | ".profile" => FileIcon::Bash,
        ".editorconfig" | ".npmrc" | ".nvmrc" | ".node-version" | ".python-version" | ".prettierrc"
        | ".prettierignore" | ".eslintrc" | ".eslintignore" | ".babelrc" | ".yamllint" | "rust-toolchain" => {
            FileIcon::Config
        }
        _ if name.starts_with("dockerfile.") || name.starts_with("docker-compose.") => FileIcon::Docker,
        _ if name.starts_with(".env.") => FileIcon::Env,
        _ if name.starts_with("test_") && name.ends_with(".py") => FileIcon::Test,
        _ => return None,
    })
}

fn of_end(name: &str) -> Option<FileIcon> {
    const ENDS: [(FileIcon, &[&str]); 7] = [
        (FileIcon::TypescriptTest, &[".test.ts", ".spec.ts", ".test.tsx", ".spec.tsx", ".test.mts", ".spec.mts"]),
        (FileIcon::JavascriptTest, &[".test.js", ".spec.js", ".test.jsx", ".spec.jsx", ".test.mjs", ".spec.mjs"]),
        (FileIcon::Test, &["_test.go", "_test.py", "_test.rs", "_spec.rb"]),
        (FileIcon::TypescriptDef, &[".d.ts", ".d.mts", ".d.cts"]),
        (FileIcon::Openapi, &[".openapi.yaml", ".openapi.yml", ".openapi.json", ".swagger.yaml", ".swagger.json"]),
        (FileIcon::Env, &[".env.example", ".env.sample", ".env.local"]),
        (FileIcon::Zip, &[".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2"]),
    ];
    ENDS.iter().find(|(_, ends)| ends.iter().any(|end| name.ends_with(end))).map(|(icon, _)| *icon)
}

fn of_extension(extension: &str) -> Option<FileIcon> {
    Some(match extension {
        "rs" => FileIcon::Rust,
        "ts" | "mts" | "cts" => FileIcon::Typescript,
        "tsx" => FileIcon::TypescriptReact,
        "js" | "mjs" | "cjs" => FileIcon::Javascript,
        "jsx" => FileIcon::JavascriptReact,
        "go" => FileIcon::Go,
        "py" | "pyi" | "pyw" | "ipynb" => FileIcon::Python,
        "sql" | "sqlite" | "sqlite3" | "db" | "duckdb" | "prisma" => FileIcon::Database,
        "yaml" | "yml" => FileIcon::Yaml,
        "json" | "jsonc" | "json5" | "jsonl" | "ndjson" => FileIcon::Json,
        "toml" => FileIcon::Toml,
        "md" | "mdx" | "markdown" => FileIcon::Markdown,
        "html" | "htm" | "xhtml" | "xml" | "xsl" => FileIcon::Html,
        "css" => FileIcon::Css,
        "scss" | "sass" | "less" => FileIcon::Sass,
        "sh" | "bash" | "zsh" | "fish" | "ps1" => FileIcon::Bash,
        "bats" => FileIcon::Test,
        "dockerfile" => FileIcon::Docker,
        "tf" | "tfvars" | "tfstate" | "hcl" => FileIcon::Terraform,
        "tpl" => FileIcon::Helm,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "bmp" | "ico" | "tif" | "tiff" | "heic" | "qoi" => {
            FileIcon::Image
        }
        "svg" => FileIcon::Svg,
        "ttf" | "otf" | "woff" | "woff2" | "eot" | "ttc" => FileIcon::Font,
        "zip" | "tar" | "gz" | "tgz" | "xz" | "zst" | "bz2" | "7z" | "rar" | "jar" | "deb" | "rpm" => FileIcon::Zip,
        "lock" | "sum" => FileIcon::Lock,
        "env" => FileIcon::Env,
        "mk" => FileIcon::Makefile,
        "ini" | "cfg" | "conf" | "config" | "properties" | "service" | "desktop" => FileIcon::Config,
        "pem" | "key" | "crt" | "cer" | "pub" | "p12" | "asc" | "gpg" => FileIcon::Key,
        "csv" | "tsv" | "xls" | "xlsx" | "ods" | "parquet" => FileIcon::Csv,
        "pdf" => FileIcon::Pdf,
        "mmd" | "mermaid" => FileIcon::Mermaid,
        "diff" | "patch" => FileIcon::Diff,
        "txt" | "log" | "rst" | "adoc" | "org" => FileIcon::Text,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Assets;
    use gpui_kit::AssetSource as _;

    #[test]
    fn the_longest_part_of_the_name_gives_the_icon() {
        let icons = [
            ("Cargo.toml", FileIcon::Cargo),
            ("rustfmt.toml", FileIcon::Toml),
            ("Cargo.lock", FileIcon::Lock),
            ("pnpm-lock.yaml", FileIcon::Lock),
            ("package.json", FileIcon::PackageJson),
            ("db.test.ts", FileIcon::TypescriptTest),
            ("db.d.ts", FileIcon::TypescriptDef),
            ("db.ts", FileIcon::Typescript),
            ("store_test.go", FileIcon::Test),
            ("test_split.py", FileIcon::Test),
            ("test_data.json", FileIcon::Json),
            ("site.tar.gz", FileIcon::Zip),
            ("billing.openapi.yaml", FileIcon::Openapi),
            ("deployment.yaml", FileIcon::Yaml),
            (".env.staging", FileIcon::Env),
            ("Dockerfile.dev", FileIcon::Docker),
            ("CLAUDE.md", FileIcon::Claude),
            ("README.md", FileIcon::Readme),
            ("PHOTO.PNG", FileIcon::Image),
            ("pre-commit", FileIcon::File),
            ("notes.unknown", FileIcon::File),
            ("", FileIcon::File),
        ];
        for (name, icon) in icons {
            assert_eq!(FileIcon::of(name), icon, "{name}");
        }
    }

    #[test]
    fn the_folders_of_a_path_do_not_count() {
        assert_eq!(FileIcon::of("docs/Cargo.toml/main.rs"), FileIcon::Rust);
        assert_eq!(FileIcon::of("site.ts/notes"), FileIcon::File);
    }

    #[test]
    fn a_folder_has_a_drawing_for_open_and_for_closed() {
        assert_eq!(FileIcon::folder("src", false), FileIcon::FolderSrc);
        assert_eq!(FileIcon::folder("src", true), FileIcon::FolderSrcOpen);
        assert_eq!(FileIcon::folder("Docs", false), FileIcon::FolderDocs);
        assert_eq!(FileIcon::folder("billing", true), FileIcon::FolderOpen);
    }

    #[test]
    fn each_layer_is_a_drawing_on_the_grid_of_16_px() {
        for icon in FileIcon::ALL {
            for (_, path) in icon.layers() {
                let bytes = Assets.load(path).ok().flatten().unwrap_or_else(|| panic!("{path} has no drawing"));
                let text = String::from_utf8_lossy(&bytes);
                assert!(text.contains(r#"width="16" height="16" viewBox="0 0 16 16""#), "{path}");
            }
        }
    }
}
