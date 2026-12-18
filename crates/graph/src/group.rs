use crate::links::folder;
use crate::path::{file_name, parent, stem};
use std::collections::{BTreeSet, HashMap, HashSet};

/// The module that stands for each file on the map. With too many modules, a folder without changes becomes one module.
pub fn groups(modules: &BTreeSet<String>, changed: &HashSet<String>, max: usize) -> HashMap<String, String> {
    let open: HashSet<&str> = changed.iter().map(|module| folder(module)).collect();
    let is_small = modules.len() <= max;
    modules
        .iter()
        .map(|module| {
            let folder = folder(module);
            let stays = is_small || open.contains(folder);
            (module.clone(), if stays { module.clone() } else { folder_id(folder) })
        })
        .collect()
}

pub fn folder_id(folder: &str) -> String {
    if folder.is_empty() { ".".into() } else { folder.into() }
}

/// A short name for each module. Two modules never have the same one.
pub fn labels<'a>(ids: impl IntoIterator<Item = &'a str>) -> HashMap<&'a str, String> {
    let mut waiting: Vec<&str> = ids.into_iter().collect();
    let mut labels = HashMap::new();
    let mut parts = 1;
    while !waiting.is_empty() {
        let mut seen: HashMap<String, Vec<&str>> = HashMap::new();
        for id in waiting.drain(..) {
            seen.entry(label(id, parts)).or_default().push(id);
        }
        for (label, same) in seen {
            match same.as_slice() {
                [one] => {
                    labels.insert(*one, label);
                }
                many => {
                    for id in many {
                        // `a.ts` and `a.css` in one folder only differ by the full path.
                        if id.matches('/').count() + 1 < parts {
                            labels.insert(*id, id.to_string());
                        } else {
                            waiting.push(id);
                        }
                    }
                }
            }
        }
        parts += 1;
    }
    labels
}

fn label(id: &str, parts: usize) -> String {
    let is_file = crate::part::lang(id).is_some();
    let name = if is_file { stem(id) } else { file_name(id) };
    let is_entry = is_file && matches!(name, "index" | "__init__") && !parent(id).is_empty();
    let mut label = if is_entry { String::new() } else { name.to_string() };
    let folders = parent(id).rsplit('/').filter(|folder| !folder.is_empty());
    for folder in folders.take(parts - usize::from(!is_entry)) {
        label = if label.is_empty() { folder.into() } else { format!("{folder}/{label}") };
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|one| one.to_string()).collect()
    }

    #[test]
    fn a_small_map_keeps_each_file() {
        let modules = set(&["a/x.py", "b/y.py"]);
        let groups = groups(&modules, &HashSet::new(), 2);
        assert!(groups.iter().all(|(module, group)| module == group));
    }

    #[test]
    fn a_large_map_opens_only_the_folders_with_changes() {
        let modules = set(&["a/x.py", "a/z.py", "b/y.py", "b/w.py", "main.py", "store"]);
        let groups = groups(&modules, &HashSet::from(["a/x.py".to_string()]), 3);
        for (module, expected) in [
            ("a/x.py", "a/x.py"),
            ("a/z.py", "a/z.py"),
            ("b/y.py", "b"),
            ("b/w.py", "b"),
            ("main.py", "."),
            ("store", "store"),
        ] {
            assert_eq!(groups[module], expected, "{module}");
        }
    }

    #[test]
    fn labels_are_short_and_unique() {
        let ids = [
            "pages/query.py",
            "pages/__init__.py",
            "web/card/index.ts",
            "web/list/card.vue",
            "web/list/row.ts",
            "api/row.ts",
            "api/row.js",
            "internal/store",
            "index.ts",
            ".",
        ];
        let labels = labels(ids);
        for (id, expected) in [
            ("pages/query.py", "query"),
            ("pages/__init__.py", "pages"),
            ("web/card/index.ts", "web/card"),
            ("web/list/card.vue", "list/card"),
            ("web/list/row.ts", "list/row"),
            ("api/row.ts", "api/row.ts"),
            ("api/row.js", "api/row.js"),
            ("internal/store", "store"),
            ("index.ts", "index"),
            (".", "."),
        ] {
            assert_eq!(labels[id], expected, "{id}");
        }
    }
}
