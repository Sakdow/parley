use anyhow::{Context as _, Result};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub layers: BTreeMap<String, Vec<String>>,
    pub tests: Tests,
    pub size: Size,
    pub errors: Errors,
    pub history: History,
    #[serde(default, rename = "ban")]
    pub bans: Vec<Ban>,
    #[serde(default, rename = "ratchet")]
    pub ratchets: Vec<Ratchet>,
}

#[derive(Debug, Deserialize)]
pub struct Tests {
    pub can_use: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct Size {
    pub file: usize,
    pub comment: usize,
}

#[derive(Debug, Deserialize)]
pub struct Errors {
    pub needs_code: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct History {
    pub words: Vec<String>,
}

/// Code that some crates cannot contain.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ban {
    pub name: String,
    pub code: Vec<String>,
    pub why: String,
    #[serde(default)]
    pub only: Vec<String>,
    #[serde(default)]
    pub except: Vec<String>,
}

/// Code that a file of some crates can only have less of.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ratchet {
    pub name: String,
    pub code: String,
    pub only: Vec<String>,
    /// The count of each file, from the root of the repository.
    pub known: PathBuf,
    pub why: String,
}

impl Ban {
    pub fn covers(&self, package: &str) -> bool {
        let named = |list: &[String]| list.iter().any(|name| name == package);
        (self.only.is_empty() || named(&self.only)) && !named(&self.except)
    }
}

impl Config {
    pub fn read(root: &Path) -> Result<Self> {
        let path = root.join("rules.toml");
        let text = std::fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("{} is not correct", path.display()))
    }
}
