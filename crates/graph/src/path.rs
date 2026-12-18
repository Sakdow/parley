/// The folder of a path. The root folder is the empty string.
pub fn parent(path: &str) -> &str {
    path.rfind('/').map_or("", |at| &path[..at])
}

pub fn file_name(path: &str) -> &str {
    path.rfind('/').map_or(path, |at| &path[at + 1..])
}

/// The file name without its extension. `.d.ts` is one extension.
pub fn stem(path: &str) -> &str {
    let name = file_name(path);
    let stem = name.rfind('.').filter(|at| *at > 0).map_or(name, |at| &name[..at]);
    stem.strip_suffix(".d").unwrap_or(stem)
}

pub fn extension(path: &str) -> &str {
    let name = file_name(path);
    name.rfind('.').map_or("", |at| &name[at + 1..])
}

/// Joins and removes `.` and `..`. `None` if the path leaves the repository.
pub fn join(folder: &str, rest: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in folder.split('/').chain(rest.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The folders that contain a path, from the nearest to the root.
pub fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    let mut next = Some(parent(path));
    std::iter::from_fn(move || {
        let folder = next?;
        next = (!folder.is_empty()).then(|| parent(folder));
        Some(folder)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_a_path() {
        assert_eq!(parent("a/b/c.py"), "a/b");
        assert_eq!(parent("c.py"), "");
        assert_eq!(file_name("a/b/c.py"), "c.py");
        assert_eq!(stem("a/card.view.vue"), "card.view");
        assert_eq!(stem("a/types.d.ts"), "types");
        assert_eq!(stem("a/.env"), ".env");
        assert_eq!(extension("a/card.view.vue"), "vue");
        assert_eq!(extension("a.b/Makefile"), "");
    }

    #[test]
    fn joins_relative_paths() {
        assert_eq!(join("a/b", "../c/./d").as_deref(), Some("a/c/d"));
        assert_eq!(join("", "./x").as_deref(), Some("x"));
        assert_eq!(join("a", "../../x"), None);
    }

    #[test]
    fn lists_the_ancestors_up_to_the_root() {
        assert_eq!(ancestors("a/b/c.py").collect::<Vec<_>>(), ["a/b", "a", ""]);
        assert_eq!(ancestors("c.py").collect::<Vec<_>>(), [""]);
    }
}
