use crate::import::{self, Import, Imports};
use crate::part::Lang;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// Increase it when the extraction of the imports changes. A saved cache of another format starts empty.
const FORMAT: u32 = 1;

/// The cache drops the files that nobody read since it was half full.
const MAX_FILES: usize = 30_000;

/// The imports of each file content. The key is a hash of the content, so the cache serves all commits and all
/// repositories. The engine saves it with `serde`.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(from = "Saved")]
pub struct Cache {
    format: Format,
    files: Mutex<Generations>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Format(u32);

impl Default for Format {
    fn default() -> Self {
        Self(FORMAT)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Generations {
    recent: HashMap<String, Imports>,
    old: HashMap<String, Imports>,
}

#[derive(Deserialize)]
struct Saved {
    format: Format,
    files: serde_json::Value,
}

impl From<Saved> for Cache {
    fn from(saved: Saved) -> Self {
        let files = if saved.format == Format::default() {
            serde_json::from_value(saved.files).unwrap_or_default()
        } else {
            Generations::default()
        };
        Self { format: Format::default(), files: Mutex::new(files) }
    }
}

impl Cache {
    pub fn len(&self) -> usize {
        self.with(|files| files.recent.len() + files.old.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn imports(&self, lang: Lang, text: &str) -> Imports {
        let key = key(lang, text);
        if let Some(found) = self.with(|files| files.get(&key)) {
            return found;
        }
        let imports = Arc::new(import::read(lang, text));
        self.with(|files| files.put(key, imports.clone()));
        imports
    }

    pub(crate) fn store(&self, lang: Lang, text: &str, imports: Vec<Import>) -> Imports {
        let imports = Arc::new(imports);
        self.with(|files| files.put(key(lang, text), imports.clone()));
        imports
    }

    fn with<T>(&self, act: impl FnOnce(&mut Generations) -> T) -> T {
        act(&mut self.files.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Generations {
    fn get(&mut self, key: &str) -> Option<Imports> {
        if let Some(found) = self.recent.get(key) {
            return Some(found.clone());
        }
        let (key, found) = self.old.remove_entry(key)?;
        self.put(key, found.clone());
        Some(found)
    }

    fn put(&mut self, key: String, imports: Imports) {
        if self.recent.len() >= MAX_FILES / 2 {
            self.old = std::mem::take(&mut self.recent);
        }
        self.recent.insert(key, imports);
    }
}

fn key(lang: Lang, text: &str) -> String {
    format!("{lang:?}:{}", sha1_smol::Sha1::from(text).digest())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_content_is_read_once() {
        let cache = Cache::default();
        let first = cache.imports(Lang::Python, "import a\n");
        let again = cache.imports(Lang::Python, "import a\n");
        assert!(Arc::ptr_eq(&first, &again));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn the_same_content_in_another_language_is_another_entry() {
        let cache = Cache::default();
        assert_eq!(cache.imports(Lang::Python, "import a").len(), 1);
        assert_eq!(cache.imports(Lang::TypeScript, "import a").len(), 0);
    }

    #[test]
    fn a_saved_cache_comes_back() {
        let cache = Cache::default();
        let imports = cache.imports(Lang::TypeScript, "import a from './a'\n");
        let saved = serde_json::to_string(&cache).unwrap();
        let back: Cache = serde_json::from_str(&saved).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back.imports(Lang::TypeScript, "import a from './a'\n"), imports);
        assert_eq!(back.len(), 1);
    }

    #[test]
    fn a_cache_of_another_format_starts_empty() {
        let back: Cache = serde_json::from_str(r#"{"format":0,"files":{"unknown":[1,2]}}"#).unwrap();
        assert!(back.is_empty());
    }

    #[test]
    fn the_files_in_use_stay_when_the_cache_is_full() {
        let mut files = Generations::default();
        files.put("used".into(), Imports::default());
        for index in 0..MAX_FILES * 2 {
            files.put(index.to_string(), Imports::default());
            if index % 1000 == 0 {
                assert!(files.get("used").is_some());
            }
        }
        assert!(files.recent.len() + files.old.len() <= MAX_FILES + 1);
    }
}
