//! Which modules the map shows. A large pull request has hundreds of them, and a drawing of all would say nothing.

use protocol::{ArchMap, Change3, Module};
use std::collections::{BTreeMap, HashMap};

/// The changed modules that the drawing can hold.
const MOST: usize = 24;
/// Modules without a change only give a context. They come while the drawing stays smaller than this.
const WITH_CONTEXT: usize = 16;
const MOST_REPOS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Same,
    Removed,
    Added,
    /// Another repository still reads a name that the pull request removes.
    StillRead,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    /// The index of a module of the map.
    Module(usize),
    Repo(String),
}

#[derive(Debug, Default)]
pub struct Chosen {
    pub nodes: Vec<Body>,
    pub links: Vec<(usize, usize, Kind)>,
    /// The touched modules that have no place, the largest change first.
    pub rest: Vec<usize>,
}

pub fn is_group(module: &Module) -> bool {
    module.id.starts_with('@')
}

/// The module that holds a file: the file itself, its name without extension, or one of its folders.
pub fn module_of(modules: &[Module], path: &str) -> Option<usize> {
    let name = |one: &Module| one.id == path || one.id == without_extension(path);
    let folder = |one: &Module| path.strip_prefix(&one.id).is_some_and(|rest| rest.starts_with('/'));
    let longest = || {
        let folders = modules.iter().enumerate().filter(|(_, one)| folder(one));
        folders.max_by_key(|(_, one)| one.id.len()).map(|(index, _)| index)
    };
    modules.iter().position(name).or_else(longest)
}

/// The file of the diff that a module stands for.
pub fn file_of<'a>(module: &str, paths: impl Iterator<Item = &'a str> + Clone) -> Option<&'a str> {
    let in_folder = |path: &&str| path.strip_prefix(module).is_some_and(|rest| rest.starts_with('/'));
    let same = |path: &&str| *path == module || without_extension(path) == module;
    paths.clone().find(same).or_else(|| paths.clone().find(in_folder))
}

fn without_extension(path: &str) -> &str {
    match path.rsplit_once('.') {
        Some((name, extension)) if !name.is_empty() && !extension.contains('/') => name,
        _ => path,
    }
}

pub fn choose(map: &ArchMap, ignored: &[String]) -> Chosen {
    let index: HashMap<&str, usize> = map.modules.iter().enumerate().map(|(at, one)| (one.id.as_str(), at)).collect();
    let links = map.links.iter().filter_map(|link| {
        let kind = match link.change {
            Change3::Added => Kind::Added,
            Change3::Removed => Kind::Removed,
            Change3::Same | Change3::Changed => Kind::Same,
        };
        Some((*index.get(link.from.as_str())?, *index.get(link.to.as_str())?, kind))
    });
    let links: Vec<_> = links.filter(|(from, to, _)| from != to).collect();
    let reads = reads(map, ignored);

    let mut score: Vec<u64> = map.modules.iter().map(|one| churn(one).min(99_999)).collect();
    for (from, to, _) in links.iter().filter(|(_, _, kind)| *kind != Kind::Same) {
        score[*from] += 100_000;
        score[*to] += 100_000;
    }
    reads.iter().flat_map(|(_, modules)| modules).for_each(|module| score[*module] += 1_000_000);

    let mut touched: Vec<usize> = (0..map.modules.len()).filter(|at| score[*at] > 0).collect();
    touched.sort_by(|a, b| score[*b].cmp(&score[*a]).then_with(|| map.modules[*a].id.cmp(&map.modules[*b].id)));
    let (mut shown, mut rest): (Vec<_>, Vec<_>) = touched.into_iter().partition(|at| !is_group(&map.modules[*at]));
    rest.splice(0..0, shown.split_off(shown.len().min(MOST)));
    rest.sort_by_key(|at| (is_group(&map.modules[*at]), std::cmp::Reverse(churn(&map.modules[*at]))));
    shown.extend(context(&links, &shown, WITH_CONTEXT.saturating_sub(shown.len())));
    shown.sort_by(|a, b| map.modules[*a].id.cmp(&map.modules[*b].id));

    let place: HashMap<usize, usize> = shown.iter().enumerate().map(|(node, module)| (*module, node)).collect();
    let mut chosen = Chosen { nodes: shown.into_iter().map(Body::Module).collect(), links: Vec::new(), rest };
    let drawn = links.iter().filter_map(|(from, to, kind)| Some((*place.get(from)?, *place.get(to)?, *kind)));
    chosen.links.extend(drawn);
    for (repo, modules) in reads.into_iter().take(MOST_REPOS) {
        let node = chosen.nodes.len();
        chosen.nodes.push(Body::Repo(repo));
        let targets = modules.iter().filter_map(|module| place.get(module));
        chosen.links.extend(targets.map(|to| (node, *to, Kind::StillRead)));
    }
    chosen
}

fn churn(module: &Module) -> u64 {
    match module.change {
        Change3::Same => 0,
        _ => 1 + u64::from(module.added) + u64::from(module.removed),
    }
}

/// The modules without a change that have the most links with those of the drawing.
fn context(links: &[(usize, usize, Kind)], shown: &[usize], room: usize) -> Vec<usize> {
    let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
    for (from, to, _) in links {
        match (shown.contains(from), shown.contains(to)) {
            (true, false) => *counts.entry(*to).or_default() += 1,
            (false, true) => *counts.entry(*from).or_default() += 1,
            _ => {}
        }
    }
    let mut found: Vec<_> = counts.into_iter().collect();
    found.sort_by_key(|(module, count)| (std::cmp::Reverse(*count), *module));
    found.into_iter().take(room).map(|(module, _)| module).collect()
}

/// The repositories that read a removed name, and the modules that had it. The one with the most lines comes first.
fn reads(map: &ArchMap, ignored: &[String]) -> Vec<(String, Vec<usize>)> {
    let mut repos: BTreeMap<&str, (usize, Vec<usize>)> = BTreeMap::new();
    for name in map.removed.iter().filter(|one| !one.ignored && !one.common && !ignored.contains(&one.name)) {
        let Some(module) = module_of(&map.modules, &name.anchor.path) else { continue };
        for reader in &name.readers {
            let (count, modules) = repos.entry(&reader.repo).or_default();
            *count += 1;
            if !modules.contains(&module) {
                modules.push(module);
            }
        }
    }
    let mut repos: Vec<_> = repos.into_iter().collect();
    repos.sort_by_key(|(_, (count, _))| std::cmp::Reverse(*count));
    repos.into_iter().map(|(repo, (_, modules))| (repo.to_string(), modules)).collect()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use protocol::{Anchor, DiffSide, Link, Reader, RemovedName};
    use std::prelude::v1::test;

    pub fn module(id: &str, lines: u32) -> Module {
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

    pub fn link(from: &str, to: &str, change: Change3) -> Link {
        Link { from: from.into(), to: to.into(), change, line: None }
    }

    fn ids(map: &ArchMap, chosen: &Chosen) -> Vec<String> {
        let id = |body: &Body| match body {
            Body::Module(at) => map.modules[*at].id.clone(),
            Body::Repo(name) => format!("repo {name}"),
        };
        chosen.nodes.iter().map(id).collect()
    }

    #[test]
    fn a_file_finds_its_module() {
        let modules = [module("pages/query", 1), module("web/app.ts", 1), module("web", 1), module("web/card", 1)];
        let find = |path| module_of(&modules, path);
        assert_eq!(find("pages/query.py"), Some(0));
        assert_eq!(find("web/app.ts"), Some(1));
        assert_eq!(find("web/card/index.ts"), Some(3));
        assert_eq!(find("web/other.ts"), Some(2));
        assert_eq!(find("webapp/other.ts"), None);
        let paths = ["pages/query.py", "web/card/index.ts"];
        assert_eq!(file_of("pages/query", paths.into_iter()), Some("pages/query.py"));
        assert_eq!(file_of("web/card", paths.into_iter()), Some("web/card/index.ts"));
        assert_eq!(file_of("web/ca", paths.into_iter()), None);
    }

    #[test]
    fn a_large_map_keeps_the_new_links_and_counts_the_rest() {
        let mut map =
            ArchMap { modules: (0..300).map(|n| module(&format!("m{n:03}"), n + 10)).collect(), ..Default::default() };
        map.modules.push(module("quiet", 0));
        map.modules.push(module("@tests", 900));
        map.links = vec![link("m000", "m001", Change3::Added), link("m299", "quiet", Change3::Same)];
        let chosen = choose(&map, &[]);
        let ids = ids(&map, &chosen);
        assert_eq!(chosen.nodes.len(), MOST);
        assert!(ids.contains(&"m000".into()) && ids.contains(&"m001".into()), "a small module with a new link stays");
        assert!(ids.contains(&"m299".into()));
        assert!(!ids.contains(&"quiet".into()), "no place is left for the context");
        assert_eq!(chosen.rest.len(), 300 - MOST + 1);
        assert_eq!(map.modules[chosen.rest[0]].id, "m277");
        assert_eq!(map.modules[*chosen.rest.last().unwrap()].id, "@tests");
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
        let chosen = choose(&map, &[]);
        assert_eq!(ids(&map, &chosen), ["store", "repo nodes", "repo web"]);
        assert_eq!(chosen.links, [(1, 0, Kind::StillRead), (2, 0, Kind::StillRead)]);
        assert_eq!(choose(&map, &["full_text".into()]).nodes.len(), 1, "an ignored name makes no link");
    }
}
