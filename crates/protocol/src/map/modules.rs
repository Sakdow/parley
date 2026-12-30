//! Which modules the map shows. A large pull request has hundreds of them, and a drawing of all would say nothing.

use super::{MapLevel, MapPart, PartKind};
use crate::{Anchor, ArchMap, Change3, Link, Module};
use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

/// The changed modules that the drawing can hold.
const MOST: usize = 24;
/// Modules without a change only give a context. They come while the drawing stays smaller than this.
const WITH_CONTEXT: usize = 16;
const MOST_REPOS: usize = 4;
const TESTS: &str = "@tests";
const REPO: &str = "repo:";
/// The files at the root of the repository.
const ROOT: &str = ".";

/// The module of all the tests or of all the documents.
pub fn is_group(id: &str) -> bool {
    id.starts_with('@')
}

/// The module that holds a file: the file itself, its name without extension, or one of its folders.
pub fn module_of(modules: &[Module], path: &str) -> Option<usize> {
    let name = |one: &Module| one.id == path || one.id == without_extension(path);
    let folder = |one: &Module| match one.id.as_str() {
        ROOT => !path.contains('/'),
        id => path.strip_prefix(id).is_some_and(|rest| rest.starts_with('/')),
    };
    let longest = || {
        let folders = modules.iter().enumerate().filter(|(_, one)| folder(one));
        folders.max_by_key(|(_, one)| one.id.len()).map(|(index, _)| index)
    };
    modules.iter().position(name).or_else(longest)
}

fn without_extension(path: &str) -> &str {
    match path.rsplit_once('.') {
        Some((name, extension)) if !name.is_empty() && !extension.contains('/') => name,
        _ => path,
    }
}

fn churn(module: &Module) -> u64 {
    match module.change {
        Change3::Same => 0,
        _ => 1 + u64::from(module.added) + u64::from(module.removed),
    }
}

impl ArchMap {
    pub(super) fn modules_level(&self, ignored: &[String]) -> MapLevel {
        let index: HashMap<&str, usize> =
            self.modules.iter().enumerate().map(|(at, one)| (one.id.as_str(), at)).collect();
        let reads = self.reads(ignored, |at| module_of(&self.modules, &at.path).map(|at| self.modules[at].id.clone()));
        let ends = |link: &Link| Some((*index.get(&*link.from)?, *index.get(&*link.to)?));

        let mut score: Vec<u64> = self.modules.iter().map(|one| churn(one).min(99_999)).collect();
        for (from, to) in self.links.iter().filter(|link| link.change != Change3::Same).filter_map(ends) {
            score[from] += 100_000;
            score[to] += 100_000;
        }
        let read = reads.iter().flat_map(|(_, modules)| modules).filter_map(|id| index.get(id.as_str()));
        read.for_each(|module| score[*module] += 1_000_000);

        let touched = (0..self.modules.len()).filter(|at| score[*at] > 0 && !is_group(&self.modules[*at].id));
        let mut shown: Vec<usize> = touched.collect();
        shown.sort_by(|a, b| score[*b].cmp(&score[*a]).then_with(|| self.modules[*a].id.cmp(&self.modules[*b].id)));
        let more = shown.split_off(shown.len().min(MOST)).len() as u32;
        let links: Vec<_> = self.links.iter().filter_map(ends).collect();
        shown.extend(context(&links, &shown, WITH_CONTEXT.saturating_sub(shown.len())));
        shown.sort_by(|a, b| self.modules[*a].id.cmp(&self.modules[*b].id));

        let ids: HashSet<&str> = shown.iter().map(|at| self.modules[*at].id.as_str()).collect();
        let has = |link: &&Link| link.from != link.to && ids.contains(&*link.from) && ids.contains(&*link.to);
        let mut links: Vec<Link> = self.links.iter().filter(has).cloned().collect();
        self.mark_changed(&mut links);
        let mut parts: Vec<_> = shown.iter().map(|at| self.module_part(*at)).collect();
        if let Some(tests) = self.modules.iter().position(|one| one.id == TESTS && one.change != Change3::Same) {
            parts.push(MapPart { name: "Tests".into(), kind: PartKind::Test, ..self.module_part(tests) });
            let tested: HashSet<&str> = self.tested().into_iter().filter(|id| ids.contains(id)).collect();
            let link = |to: &str| Link { from: TESTS.into(), to: to.into(), change: Change3::Same, line: None };
            let mut found: Vec<_> = tested.into_iter().map(link).collect();
            found.sort_by(|a, b| a.to.cmp(&b.to));
            links.extend(found);
        }
        let mut level = MapLevel { parts, links, more };
        add_readers(&mut level, reads);
        level
    }

    /// The files or the functions, with the repositories that still read a name that they had.
    pub(super) fn with_readers<'a>(&self, level: &'a MapLevel, ignored: &[String]) -> Cow<'a, MapLevel> {
        let reads = self.reads(ignored, |anchor| level.part_at(anchor).map(|part| part.id.clone()));
        if reads.is_empty() {
            return Cow::Borrowed(level);
        }
        let mut level = level.clone();
        add_readers(&mut level, reads);
        Cow::Owned(level)
    }

    fn module_part(&self, at: usize) -> MapPart {
        let module = &self.modules[at];
        let file = self.files.part(&module.id);
        let is_test = module.id == TESTS;
        let is_in = |part: &&MapPart| {
            let is_here =
                if is_test { part.kind == PartKind::Test } else { module_of(&self.modules, &part.path) == Some(at) };
            is_here && part.spot.is_some()
        };
        let first = self.files.parts.iter().find(is_in);
        MapPart {
            id: module.id.clone(),
            name: module.label.clone(),
            path: file.or(first).map_or(&module.id, |part| &part.path).clone(),
            kind: PartKind::Code,
            change: module.change,
            added: module.added,
            removed: module.removed,
            files: module.files,
            at: None,
            before: None,
            after: None,
            spot: first.and_then(|part| part.spot.clone()),
            about: file.map(|part| part.about.clone()).unwrap_or_default(),
        }
    }

    /// A link between two modules changes when the code that goes through it does.
    fn mark_changed(&self, links: &mut [Link]) {
        for link in self.files.links.iter().filter(|link| link.change != Change3::Same) {
            let module = |path: &str| module_of(&self.modules, path).map(|at| &self.modules[at].id);
            let (Some(from), Some(to)) = (module(&link.from), module(&link.to)) else { continue };
            let same = links.iter_mut().find(|one| one.change == Change3::Same && one.from == *from && one.to == *to);
            if let Some(same) = same {
                (same.change, same.line) = (Change3::Changed, link.line.clone());
            }
        }
    }

    /// The modules that the changed tests import.
    fn tested(&self) -> HashSet<&str> {
        let is_test = |id: &str| self.files.part(id).is_some_and(|part| part.kind == PartKind::Test);
        let links = self.files.links.iter().filter(|link| is_test(&link.from) && !is_test(&link.to));
        links.filter_map(|link| module_of(&self.modules, &link.to)).map(|at| self.modules[at].id.as_str()).collect()
    }

    /// The repositories that read a removed name, and the parts that had it. The one with the most lines comes first.
    fn reads(&self, ignored: &[String], part_of: impl Fn(&Anchor) -> Option<String>) -> Vec<(String, Vec<String>)> {
        let mut repos: BTreeMap<&str, (usize, Vec<String>)> = BTreeMap::new();
        for name in self.removed.iter().filter(|one| !one.ignored && !one.common && !ignored.contains(&one.name)) {
            let Some(part) = part_of(&name.anchor) else { continue };
            for reader in &name.readers {
                let (count, parts) = repos.entry(&reader.repo).or_default();
                *count += 1;
                if !parts.contains(&part) {
                    parts.push(part.clone());
                }
            }
        }
        let mut repos: Vec<_> = repos.into_iter().collect();
        repos.sort_by_key(|(_, (count, _))| Reverse(*count));
        repos.into_iter().map(|(repo, (_, parts))| (repo.to_string(), parts)).collect()
    }
}

fn add_readers(level: &mut MapLevel, reads: Vec<(String, Vec<String>)>) {
    for (repo, read) in reads.into_iter().take(MOST_REPOS) {
        let id = format!("{REPO}{repo}");
        let read: Vec<_> = read.into_iter().filter(|to| level.part(to).is_some()).collect();
        let link = |to| Link { from: id.clone(), to, change: Change3::Same, line: None };
        level.links.extend(read.into_iter().map(link));
        level.parts.push(repo_part(id, repo));
    }
}

fn repo_part(id: String, name: String) -> MapPart {
    MapPart {
        id,
        path: String::new(),
        name,
        kind: PartKind::Repo,
        change: Change3::Same,
        added: 0,
        removed: 0,
        files: 0,
        at: None,
        before: None,
        after: None,
        spot: None,
        about: String::new(),
    }
}

/// The modules without a change that have the most links with those of the drawing.
fn context(links: &[(usize, usize)], shown: &[usize], room: usize) -> Vec<usize> {
    let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
    for (from, to) in links {
        match (shown.contains(from), shown.contains(to)) {
            (true, false) => *counts.entry(*to).or_default() += 1,
            (false, true) => *counts.entry(*from).or_default() += 1,
            _ => {}
        }
    }
    let mut found: Vec<_> = counts.into_iter().collect();
    found.sort_by_key(|(module, count)| (Reverse(*count), *module));
    found.into_iter().take(room).map(|(module, _)| module).collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::part;
    use super::*;
    use crate::{Anchor, AsideWhy, DiffSide, MapDepth, Reader, RemovedName};

    fn module(id: &str, lines: u32) -> Module {
        Module {
            id: id.into(),
            label: id.into(),
            files: 1,
            lines_before: 10,
            lines_after: 10 + lines,
            added: lines,
            removed: 0,
            change: if lines == 0 { Change3::Same } else { Change3::Changed },
        }
    }

    fn link(from: &str, to: &str, change: Change3) -> Link {
        Link { from: from.into(), to: to.into(), change, line: None }
    }

    fn ids(level: &MapLevel) -> Vec<&str> {
        level.parts.iter().map(|part| part.id.as_str()).collect()
    }

    fn links(level: &MapLevel) -> Vec<String> {
        level.links.iter().map(|link| format!("{} > {} {:?}", link.from, link.to, link.change)).collect()
    }

    #[test]
    fn a_file_finds_its_module() {
        let modules = [
            module("pages/query", 1),
            module("web/app.ts", 1),
            module("web", 1),
            module("web/card", 1),
            module(".", 1),
        ];
        let find = |path| module_of(&modules, path);
        assert_eq!(find("pages/query.py"), Some(0));
        assert_eq!(find("web/app.ts"), Some(1));
        assert_eq!(find("web/card/index.ts"), Some(3));
        assert_eq!(find("web/other.ts"), Some(2));
        assert_eq!(find("webapp/other.ts"), None);
        assert_eq!(find("main.go"), Some(4));
    }

    #[test]
    fn a_large_map_keeps_the_new_links_and_counts_the_rest() {
        let mut map =
            ArchMap { modules: (0..300).map(|n| module(&format!("m{n:03}"), n + 10)).collect(), ..Default::default() };
        map.modules.push(module("quiet", 0));
        map.modules.push(module("@tests", 900));
        map.links = vec![link("m000", "m001", Change3::Added), link("m299", "quiet", Change3::Same)];
        let level = map.modules_level(&[]);
        let ids = ids(&level);
        assert_eq!(ids.len(), MOST + 1);
        assert!(ids.contains(&"m000") && ids.contains(&"m001"), "a small module with a new link stays");
        assert!(ids.contains(&"m299") && ids.contains(&"@tests"));
        assert!(!ids.contains(&"quiet"), "no place is left for the context");
        assert_eq!(level.more, 300 - MOST as u32);
    }

    #[test]
    fn a_repository_that_reads_a_removed_name_has_a_place() {
        let reader = |repo: &str| Reader { repo: repo.into(), path: "a.ts".into(), line: 1, text: "x".into() };
        let name = |name: &str, common| RemovedName {
            name: name.into(),
            anchor: Anchor { path: "store.py".into(), side: DiffSide::Old, line: 3, text: String::new() },
            readers: vec![reader("nodes"), reader("web"), reader("nodes")],
            common,
            ignored: false,
        };
        let mut map = ArchMap { modules: vec![module("store", 3), module("far", 0)], ..Default::default() };
        map.removed = vec![name("full_text", false), name("id", true)];
        let level = map.modules_level(&[]);
        assert_eq!(ids(&level), ["store", "repo:nodes", "repo:web"]);
        assert_eq!(links(&level), ["repo:nodes > store Same", "repo:web > store Same"]);
        assert_eq!(map.modules_level(&["full_text".into()]).parts.len(), 1, "an ignored name makes no link");

        map.files.parts = vec![part("store.py", Change3::Changed), part("far.py", Change3::Changed)];
        let files = map.level(MapDepth::Files, &[]);
        assert_eq!(ids(&files), ["store.py", "far.py", "repo:nodes", "repo:web"]);
        assert_eq!(links(&files), ["repo:nodes > store.py Same", "repo:web > store.py Same"]);
        assert_eq!(map.level(MapDepth::Files, &["full_text".into()]).parts.len(), 2);
        assert!(map.level(MapDepth::Functions, &[]).parts.is_empty(), "no function had the name");
    }

    #[test]
    fn the_files_say_what_changes_between_two_modules_and_what_the_tests_cover() {
        let mut map = ArchMap {
            modules: vec![module("web", 2), module("store.ts", 1), module("text.ts", 0), module("@tests", 4)],
            links: vec![link("web", "store.ts", Change3::Same), link("web", "text.ts", Change3::Same)],
            ..Default::default()
        };
        let test = MapPart { kind: PartKind::Test, ..part("web/a.test.ts", Change3::Changed) };
        map.files.parts = vec![part("web/a.ts", Change3::Changed), part("store.ts", Change3::Changed), test];
        map.files.links = vec![
            link("web/a.ts", "store.ts", Change3::Added),
            link("web/a.test.ts", "web/a.ts", Change3::Added),
            link("web/a.test.ts", "store.ts", Change3::Same),
        ];
        let level = map.level(MapDepth::Modules, &[]);
        assert_eq!(
            links(&level),
            ["web > store.ts Changed", "web > text.ts Same", "@tests > store.ts Same", "@tests > web Same"]
        );
        let comment = |path: &str| Anchor { path: path.into(), side: DiffSide::New, line: 1, text: String::new() };
        let on = |path| map.part_of(&level, MapDepth::Modules, &comment(path)).map(|part| part.id.as_str());
        assert_eq!(on("web/a.ts"), Some("web"));
        assert_eq!(on("web/a.test.ts"), Some("@tests"));
        assert_eq!(on("docs/read.md"), None);
    }

    #[test]
    fn a_changed_file_without_a_place_says_why() {
        let names: Vec<_> = (0..30).map(|n| format!("m{n:02}.ts")).collect();
        let mut map = ArchMap { modules: names.iter().map(|id| module(id, 5)).collect(), ..Default::default() };
        map.files.parts = names.iter().map(|id| part(id, Change3::Changed)).collect();
        map.aside = vec![super::super::Aside { path: "README.md".into(), why: AsideWhy::Doc }];
        let level = map.level(MapDepth::Modules, &[]);
        let aside = map.aside_of(&level, MapDepth::Modules);
        assert_eq!(aside.len(), 1 + 30 - MOST);
        assert_eq!((aside[0].why, aside[1].why), (AsideWhy::Doc, AsideWhy::Room));
        assert_eq!(map.aside_of(&map.files, MapDepth::Files).len(), 1);
    }
}
