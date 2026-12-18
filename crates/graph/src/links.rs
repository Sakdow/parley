use crate::cache::Cache;
use crate::changes::Change;
use crate::import::{Import, Imports};
use crate::part::{Lang, lang};
use crate::path::parent;
use crate::resolver::{Resolver, unit};
use crate::source::Source;
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet};

/// The links between the modules of one version, with the place of the first import of each one.
#[derive(Debug, Default)]
pub struct Links(pub BTreeMap<(String, String), Place>);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub path: String,
    pub line: u32,
}

impl Links {
    fn add(&mut self, from: String, to: String, place: Place) {
        if from != to {
            self.0.entry((from, to)).and_modify(|first| *first = place.clone().min(first.clone())).or_insert(place);
        }
    }

    pub fn has(&self, link: &(String, String)) -> bool {
        self.0.contains_key(link)
    }
}

/// The links of both versions. It grows when the map needs to know more files.
pub struct Graph<'a> {
    source: &'a dyn Source,
    cache: &'a Cache,
    before: &'a Resolver,
    after: &'a Resolver,
    /// The old module of a renamed file gives its new module, so a rename changes no link.
    renamed: HashMap<String, String>,
    known: HashSet<String>,
    pub old: Links,
    pub new: Links,
}

impl<'a> Graph<'a> {
    /// `source` gives the files that the pull request does not change.
    pub fn new(source: &'a dyn Source, cache: &'a Cache, before: &'a Resolver, after: &'a Resolver) -> Self {
        Self {
            source,
            cache,
            before,
            after,
            renamed: HashMap::new(),
            known: HashSet::new(),
            old: Links::default(),
            new: Links::default(),
        }
    }

    pub fn add_changes(&mut self, changes: &[Change]) {
        for (old, new) in changes.iter().filter_map(|change| Some((change.before.as_ref()?, change.after.as_ref()?))) {
            if let (Some(old), Some(new)) = (old.module(), new.module())
                && old != new
                && !self.after.has_package(old)
                && !self.before.has_package(new)
            {
                self.renamed.entry(old.into()).or_insert_with(|| new.into());
            }
        }
        for change in changes {
            if let Some((read, lang)) = change.before.as_ref().and_then(|read| Some((read, read.lang?))) {
                for (from, to, mut place) in links(self.before, &read.path, lang, &read.imports) {
                    place.path.clone_from(&change.diff.path);
                    self.old.add(self.name(from), self.name(to), place);
                }
            }
            if let Some((read, lang)) = change.after.as_ref().and_then(|read| Some((read, read.lang?))) {
                links(self.after, &read.path, lang, &read.imports)
                    .into_iter()
                    .for_each(|(from, to, place)| self.new.add(from, to, place));
            }
            self.known.insert(change.diff.path.clone());
        }
    }

    /// The name on the map of a module of the old version.
    pub fn name(&self, module: String) -> String {
        self.renamed.get(&module).cloned().unwrap_or(module)
    }

    pub fn add(&mut self, files: Vec<(String, Imports)>) {
        let found: Vec<_> = files
            .par_iter()
            .filter_map(|(path, imports)| {
                let lang = lang(path)?;
                Some((links(self.before, path, lang, imports), links(self.after, path, lang, imports)))
            })
            .collect();
        for (old, new) in found {
            for (from, to, place) in old {
                self.old.add(from, self.name(to), place);
            }
            new.into_iter().for_each(|(from, to, place)| self.new.add(from, to, place));
        }
        self.known.extend(files.into_iter().map(|(path, _)| path));
    }

    /// Reads the files that the graph does not know yet. Gives back their number.
    pub fn learn<'p>(&mut self, paths: impl IntoIterator<Item = &'p str>) -> usize {
        let wanted: HashSet<&str> = paths.into_iter().filter(|path| !self.known.contains(*path)).collect();
        let files: Vec<(String, Imports)> = wanted
            .into_par_iter()
            .filter_map(|path| Some((path.to_string(), self.cache.imports(lang(path)?, &self.source.read(path)?))))
            .collect();
        let count = files.len();
        self.add(files);
        count
    }

    pub fn added(&self) -> Vec<(String, String)> {
        self.new.0.keys().filter(|link| !self.old.has(link)).cloned().collect()
    }
}

fn links(resolver: &Resolver, path: &str, lang: Lang, imports: &[Import]) -> Vec<(String, String, Place)> {
    let from = unit(path, lang);
    let place = |import: &Import| Place { path: path.into(), line: import.line };
    imports
        .iter()
        .flat_map(|import| {
            resolver.targets(path, lang, import).into_iter().map(move |to| (from.into(), to, place(import)))
        })
        .collect()
}

/// The direction of the links, as the repository used it until now.
pub struct Order<'a> {
    old: Ways<'a>,
    new: Ways<'a>,
    /// The links between the folders, before the change.
    folders: Ways<'a>,
}

impl<'a> Order<'a> {
    pub fn new(old: &'a Links, new: &'a Links) -> Self {
        Self {
            old: Ways::new(old, |module| module),
            new: Ways::new(new, |module| module),
            folders: Ways::new(old, folder),
        }
    }

    /// `true` if the target already needs the module that now imports it, directly or not. Also `true` if only the
    /// folder of the target used the folder of the module until now.
    pub fn is_against(&self, (from, to): &(String, String)) -> bool {
        if self.old.join(to, from) || self.new.join(to, from) {
            return true;
        }
        let (from, to) = (folder(from), folder(to));
        // The files of a folder and of its children often use each other in both directions.
        !contains(from, to) && !contains(to, from) && self.folders.join(to, from) && !self.folders.join(from, to)
    }
}

/// The folder of a module. A module of Go is a folder.
pub fn folder(module: &str) -> &str {
    if lang(module).is_some() { parent(module) } else { module }
}

fn contains(folder: &str, other: &str) -> bool {
    folder.is_empty() || other.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The links with a number for each module, because a map follows them once for each new link.
struct Ways<'a> {
    ids: HashMap<&'a str, usize>,
    next: Vec<Vec<usize>>,
}

impl<'a> Ways<'a> {
    fn new(links: &'a Links, name: fn(&str) -> &str) -> Self {
        let mut ways = Self { ids: HashMap::new(), next: Vec::new() };
        for (from, to) in links.0.keys() {
            let (from, to) = (ways.id(name(from)), ways.id(name(to)));
            if from != to && !ways.next[from].contains(&to) {
                ways.next[from].push(to);
            }
        }
        ways
    }

    fn id(&mut self, name: &'a str) -> usize {
        *self.ids.entry(name).or_insert_with(|| {
            self.next.push(Vec::new());
            self.next.len() - 1
        })
    }

    /// `true` if the links lead from a module to another one, directly or not.
    fn join(&self, start: &str, end: &str) -> bool {
        let (Some(start), Some(end)) = (self.ids.get(start), self.ids.get(end)) else { return false };
        let mut seen = vec![false; self.next.len()];
        let mut waiting = vec![*start];
        while let Some(module) = waiting.pop() {
            for target in &self.next[module] {
                if target == end {
                    return true;
                }
                if !std::mem::replace(&mut seen[*target], true) {
                    waiting.push(*target);
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(list: &[(&str, &str)]) -> Links {
        let mut links = Links::default();
        for (from, to) in list {
            links.add(from.to_string(), to.to_string(), Place { path: from.to_string(), line: 1 });
        }
        links
    }

    fn is_against(old: &[(&str, &str)], new: &[(&str, &str)], from: &str, to: &str) -> bool {
        Order::new(&links(old), &links(new)).is_against(&(from.into(), to.into()))
    }

    #[test]
    fn keeps_the_first_import_and_no_link_to_itself() {
        let mut links = Links::default();
        for line in [7, 3, 5] {
            links.add("a".into(), "b".into(), Place { path: "a".into(), line });
        }
        links.add("a".into(), "a".into(), Place { path: "a".into(), line: 1 });
        assert_eq!(links.0.len(), 1);
        assert_eq!(links.0.values().next().unwrap().line, 3);
    }

    #[test]
    fn the_opposite_link_makes_a_link_go_against() {
        assert!(is_against(&[("b.py", "a.py")], &[("b.py", "a.py"), ("a.py", "b.py")], "a.py", "b.py"));
        assert!(is_against(&[("b.py", "a.py")], &[("a.py", "b.py")], "a.py", "b.py"));
        assert!(!is_against(&[("a.py", "c.py")], &[("a.py", "c.py"), ("a.py", "b.py")], "a.py", "b.py"));
    }

    #[test]
    fn a_longer_way_back_makes_a_link_go_against() {
        let old = [("ui.ts", "service.ts"), ("service.ts", "db.ts")];
        assert!(is_against(&old, &[], "db.ts", "ui.ts"));
        assert!(!is_against(&old, &[], "ui.ts", "db.ts"));
    }

    #[test]
    fn the_folders_give_the_order_of_the_layers() {
        let old = [("ui/page.ts", "service/mail.ts"), ("service/user.ts", "db/user.ts")];
        assert!(is_against(&old, &[], "db/mail.ts", "ui/form.ts"));
        assert!(!is_against(&old, &[], "ui/form.ts", "db/mail.ts"));

        let both = [("ui/page.ts", "db/user.ts"), ("db/a.ts", "ui/b.ts")];
        assert!(!is_against(&both, &[], "db/mail.ts", "ui/form.ts"));
    }

    #[test]
    fn a_folder_and_its_children_have_no_order() {
        let old = [("src/main.ts", "src/parts/app.ts")];
        assert!(!is_against(&old, &[], "src/parts/app.ts", "src/config.ts"));
        assert!(!is_against(&[("main.ts", "src/app.ts")], &[], "src/app.ts", "config.ts"));
    }

    #[test]
    fn a_folder_with_a_longer_name_is_not_a_child() {
        assert!(contains("src/ui", "src/ui/a"));
        assert!(!contains("src/ui", "src/uikit"));
    }
}
