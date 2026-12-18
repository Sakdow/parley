//! The settings files of Claude Code that change what it loads, from the weakest to the strongest.

use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};

pub(crate) struct Settings(Vec<Value>);

impl Settings {
    pub fn read(home: &Path, repo: Option<&Path>) -> Self {
        let mut files = vec![home.join(".claude/settings.json")];
        if let Some(repo) = repo {
            files.push(repo.join(".claude/settings.json"));
            files.push(repo.join(".claude/settings.local.json"));
        }
        Self(files.iter().filter_map(|file| serde_json::from_slice(&fs::read(file).ok()?).ok()).collect())
    }

    /// The strongest value of each key of an object.
    pub fn map(&self, name: &str) -> BTreeMap<String, Value> {
        let objects = self.0.iter().filter_map(|file| file.get(name)?.as_object());
        objects.flatten().map(|(key, value)| (key.clone(), value.clone())).collect()
    }

    /// The items of all the files.
    pub fn list(&self, name: &str) -> Vec<String> {
        let lists = self.0.iter().filter_map(|file| file.get(name)?.as_array());
        lists.flatten().filter_map(|item| item.as_str().map(String::from)).collect()
    }

    pub fn flag(&self, name: &str) -> Option<bool> {
        self.0.iter().rev().find_map(|file| file.get(name)?.as_bool())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_file_is_the_strongest() {
        let dir = tempfile::tempdir().unwrap();
        let (home, repo) = (dir.path().join("home"), dir.path().join("repo"));
        for folder in [&home, &repo] {
            fs::create_dir_all(folder.join(".claude")).unwrap();
        }
        fs::write(home.join(".claude/settings.json"), r#"{"a":{"x":true,"y":true},"l":["1"],"f":true}"#).unwrap();
        fs::write(repo.join(".claude/settings.json"), r#"{"a":{"x":false},"l":["2"]}"#).unwrap();
        fs::write(repo.join(".claude/settings.local.json"), "not json").unwrap();
        let settings = Settings::read(&home, Some(&repo));
        assert_eq!(settings.map("a")["x"], false);
        assert_eq!(settings.map("a")["y"], true);
        assert_eq!(settings.list("l"), ["1", "2"]);
        assert_eq!((settings.flag("f"), settings.flag("g")), (Some(true), None));
        assert!(Settings::read(Path::new("/missing"), None).map("a").is_empty());
    }
}
