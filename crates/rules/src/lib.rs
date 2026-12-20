//! The rules of this repository that rustfmt and clippy do not know: the borders between crates, the bans
//! of `rules.toml`, the counts that only go down, the codes of the errors, the prose of the comments and the text of
//! the interface.
//!
//! Each finding says what is wrong, then what to do, so that an agent corrects it without a question.

mod check;
mod config;
mod manifest;
mod ratchet;
mod source;

pub use config::{Ban, Config, Ratchet};
pub use source::Source;

use anyhow::{Context as _, Result};
use std::{
    collections::BTreeMap,
    fmt,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    pub path: PathBuf,
    pub line: usize,
    pub rule: String,
    pub message: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: [{}] {}", self.path.display(), self.line, self.rule, self.message)
    }
}

/// Reads the repository, or only some files. Two files with the same error code need the whole repository.
pub fn run(root: &Path, only: &[PathBuf]) -> Result<Vec<Finding>> {
    let config = Config::read(root)?;
    let mut findings = Vec::new();
    let mut sources = Vec::new();
    let mut packages = BTreeMap::new();

    for entry in std::fs::read_dir(root.join("crates"))? {
        let folder = entry?.path();
        let manifest = folder.join("Cargo.toml");
        if !manifest.exists() {
            continue;
        }
        let package = manifest::read(&manifest)?;
        manifest::check(&config, &package, relative(root, &manifest), &mut findings);
        packages.insert(folder, package.name);
    }

    for entry in ignore::WalkBuilder::new(root).hidden(false).filter_entry(|e| e.file_name() != ".git").build() {
        let path = entry?.into_path();
        let Some(kind) = path.extension().and_then(|e| e.to_str()) else { continue };
        let name = relative(root, &path);
        if !only.is_empty() && !only.contains(&path) && name != Path::new(check::PRODUCT_HOME) {
            continue;
        }
        match kind {
            "rs" => {
                let owner = packages.iter().find(|(folder, _)| path.starts_with(folder));
                let Some((_, package)) = owner else { continue };
                let text = std::fs::read_to_string(&path).with_context(|| name.display().to_string())?;
                match Source::parse(name.clone(), package.clone(), text) {
                    Ok(source) => sources.push(source),
                    Err(error) => findings.push(Finding {
                        path: name,
                        line: 1,
                        rule: "syntax".into(),
                        message: format!("{error:#}"),
                    }),
                }
            }
            "md" | "toml" | "json" | "sh" => {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                check::secrets(&name, &text, &mut findings);
                if kind == "md" {
                    check::document(&name, &text, &mut findings);
                }
            }
            _ => {}
        }
    }

    let product = check::product(&sources);
    for source in &sources {
        check::source(&config, product.as_deref(), source, &mut findings);
    }
    check::codes(&sources, &mut findings);
    for ratchet in &config.ratchets {
        let list = std::fs::read_to_string(root.join(&ratchet.known));
        let list = list.with_context(|| format!("cannot read {}", ratchet.known.display()))?;
        ratchet::check(ratchet, &list, &sources, only.is_empty(), &mut findings);
    }

    if !only.is_empty() {
        let only: Vec<PathBuf> = only.iter().map(|path| relative(root, path)).collect();
        findings.retain(|finding| only.contains(&finding.path));
    }
    findings.sort();
    findings.dedup();
    Ok(findings)
}

fn relative(root: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(root).unwrap_or(path).to_path_buf()
}
