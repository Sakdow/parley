use crate::calls::{Function, Known, Scope, targets};
use crate::changes::{Change, line_of};
use crate::code::{self, Code, Item};
use crate::import::{self, Import};
use crate::links::{Graph, Place};
use crate::part::{Lang, Part, by_name, lang, part};
use crate::path::{file_name, parent, stem};
use crate::resolver::{Resolver, unit};
use crate::source::Source;
use crate::syntax;
use protocol::{Anchor, Aside, AsideWhy, Change3, DiffSide, FileDiff, FileStatus, Link, MapLevel, MapPart, PartKind};
use rayon::prelude::*;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// The files without a change that the levels read to follow the calls.
const MAX_NEAR: usize = 80;
/// Those of them that import a changed file.
const MAX_IMPORTERS: usize = 25;
const MAX_FILES: usize = 36;
const MAX_TESTS: usize = 24;
const MAX_FUNCTIONS: usize = 40;
/// The parts without a change that show around the others.
const MAX_AROUND: usize = 12;

#[derive(Default)]
pub struct Levels {
    pub files: MapLevel,
    pub functions: MapLevel,
    pub aside: Vec<Aside>,
}

pub struct Versions<'a> {
    pub before: &'a Resolver,
    pub after: &'a Resolver,
    /// The files that the pull request does not change.
    pub source: &'a dyn Source,
    pub importers: Vec<String>,
}

/// A file without a change, with its code.
struct Near {
    path: String,
    lang: Lang,
    text: Arc<str>,
    code: Code,
    imports: Vec<Import>,
}

type Ends = (String, String);
type Pairs = BTreeMap<Ends, Place>;

/// The unchanged files that import a changed file.
pub fn importers(graph: &Graph, changes: &[Change]) -> Vec<String> {
    let changed: HashSet<&str> = changes.iter().map(|change| change.diff.path.as_str()).collect();
    let modules: HashSet<&str> = changes
        .iter()
        .flat_map(|change| [&change.before, &change.after])
        .flatten()
        .filter_map(|read| read.module())
        .collect();
    let links = graph.new.0.iter().chain(&graph.old.0);
    let found =
        links.filter(|((_, to), place)| modules.contains(to.as_str()) && !changed.contains(place.path.as_str()));
    let found: BTreeSet<&str> = found.map(|(_, place)| place.path.as_str()).collect();
    found.into_iter().map(str::to_string).collect()
}

#[tracing::instrument(skip_all, fields(changes = changes.len(), near))]
pub fn levels(changes: &[Change], diffs: &[FileDiff], versions: &Versions) -> Levels {
    let near = near(changes, versions);
    tracing::Span::current().record("near", near.len());
    let old = Scope::new(versions.before, known(changes, &near, DiffSide::Old));
    let new = Scope::new(versions.after, known(changes, &near, DiffSide::New));
    let lines = Lines::new(changes);
    let texts: HashMap<&str, &str> = near.iter().map(|one| (one.path.as_str(), &*one.text)).collect();
    let anchor = |side: DiffSide, place: &Place| match changes.iter().find(|change| change.diff.path == place.path) {
        Some(change) => change.anchor(side, place.line),
        None => {
            let text = texts.get(place.path.as_str()).map_or("", |text| line_of(text, place.line));
            Anchor { path: place.path.clone(), side, line: place.line, text: text.into() }
        }
    };

    let ((old_calls, old_files), (new_calls, new_files)) = rayon::join(|| pairs(&old, &lines), || pairs(&new, &lines));
    let functions = functions(&old, &new, &lines, join(old_calls, new_calls, &lines, anchor), anchor);
    let mut links = join(old_files, new_files, &lines, anchor);
    let is_test = |path: &str| part(path) == Part::Test;
    let named = by_test_name(changes, &links);
    links.extend(named);
    for link in &mut links {
        if is_test(&link.from) {
            link.change = Change3::Same;
        } else if link.change == Change3::Same {
            let of = |id: &str, path: &str| id.split('#').next() == Some(path);
            let inside =
                |one: &&Link| one.change != Change3::Same && of(&one.from, &link.from) && of(&one.to, &link.to);
            if let Some(inside) = functions.1.iter().find(inside) {
                (link.change, link.line) = (Change3::Changed, inside.line.clone());
            }
        }
    }
    let (files, aside) = files(changes, diffs, &near, links);
    Levels { files, functions: functions.0, aside }
}

/// The code that the changed files use, then the code that uses them.
fn near(changes: &[Change], versions: &Versions) -> Vec<Near> {
    let mut seen: HashSet<String> = changes.iter().map(|change| change.diff.path.clone()).collect();
    seen.extend(changes.iter().filter_map(|change| change.diff.old_path.clone()));
    let mut wanted = Vec::new();
    for read in changes.iter().filter(|change| change.part != Part::Test).filter_map(|change| change.after.as_ref()) {
        let Some(lang) = read.lang else { continue };
        wanted.extend(used(versions.after, &read.path, lang, &read.code));
        if lang == Lang::Go {
            wanted.extend(versions.after.files_of(unit(&read.path, lang)));
        }
    }
    wanted.retain(|path| seen.insert(path.clone()));
    wanted.truncate(MAX_NEAR - MAX_IMPORTERS);
    let importers = versions.importers.iter().filter(|path| seen.insert((*path).clone())).take(MAX_IMPORTERS);
    wanted.extend(importers.cloned());

    let mut near = read(&wanted, versions.source);
    // A file such as `index.ts` only gives the names of others.
    let mut behind: Vec<String> = near
        .iter()
        .filter(|one| one.code.items.is_empty() || matches!(stem(&one.path), "index" | "__init__"))
        .flat_map(|one| used(versions.after, &one.path, one.lang, &one.code))
        .collect();
    behind.retain(|path| seen.insert(path.clone()));
    behind.truncate(MAX_NEAR.saturating_sub(near.len()));
    near.extend(read(&behind, versions.source));
    near
}

fn read(paths: &[String], source: &dyn Source) -> Vec<Near> {
    let read = |path: &String| {
        let (lang, text) = (lang(path)?, source.read(path)?);
        let tree = syntax::parse(lang, &text)?;
        let code = code::read_tree(lang, tree.root_node(), &text);
        let imports = import::read_tree(lang, tree.root_node(), &text);
        Some(Near { path: path.clone(), lang, text, code, imports })
    };
    paths.par_iter().filter_map(read).collect()
}

/// The files behind the names that a file imports.
fn used(resolver: &Resolver, path: &str, lang: Lang, code: &Code) -> Vec<String> {
    let mut specs = HashSet::new();
    let names = code
        .names
        .iter()
        .filter(|alias| !alias.spec.is_empty() && (lang == Lang::Python || specs.insert(alias.spec.as_str())));
    names.flat_map(|alias| targets(resolver, path, lang, alias)).flat_map(|module| resolver.files_of(&module)).collect()
}

fn known<'a>(changes: &'a [Change], near: &'a [Near], side: DiffSide) -> Vec<Known<'a>> {
    let changed = changes.iter().filter_map(|change| {
        let read = change.side(side)?;
        let is_test = change.part == Part::Test;
        let (lang, imports) = (by_name(&read.path)?, &read.imports);
        Some(Known { path: &read.path, name: &change.diff.path, lang, code: &read.code, imports, is_test })
    });
    let near = near.iter().map(|one| {
        let (lang, imports) = (one.lang, &one.imports);
        Known { path: &one.path, name: &one.path, lang, code: &one.code, imports, is_test: false }
    });
    changed.chain(near).collect()
}

/// The lines that the pull request changes in each file.
struct Lines<'a> {
    added: HashMap<&'a str, BTreeMap<u32, &'a str>>,
    removed: HashMap<&'a str, BTreeMap<u32, &'a str>>,
}

impl<'a> Lines<'a> {
    fn new(changes: &'a [Change]) -> Self {
        let mut lines = Self { added: HashMap::new(), removed: HashMap::new() };
        for change in changes {
            for line in
                change.diff.hunks.iter().flat_map(|hunk| &hunk.lines).filter(|line| !line.text.trim().is_empty())
            {
                let (side, number) = match (line.old, line.new) {
                    (None, Some(number)) => (&mut lines.added, number),
                    (Some(number), None) => (&mut lines.removed, number),
                    _ => continue,
                };
                side.entry(&change.diff.path).or_default().insert(number, &line.text);
            }
        }
        lines
    }

    fn of(&self, side: DiffSide, file: &str) -> impl Iterator<Item = (u32, &'a str)> + '_ {
        let lines = if side == DiffSide::Old { &self.removed } else { &self.added };
        lines.get(file).into_iter().flatten().map(|(number, text)| (*number, *text))
    }

    fn has(&self, side: DiffSide, place: &Place) -> bool {
        let lines = if side == DiffSide::Old { &self.removed } else { &self.added };
        lines.get(place.path.as_str()).is_some_and(|lines| lines.contains_key(&place.line))
    }

    /// The first line that the pull request changes in a file.
    fn first(&self, file: &str) -> Option<Anchor> {
        let first = |side| {
            let (line, text) = self.of(side, file).next()?;
            Some(Anchor { path: file.into(), side, line, text: text.into() })
        };
        first(DiffSide::New).or_else(|| first(DiffSide::Old))
    }
}

/// `split.ts#Text.cut`
fn id_of(file: &Known, item: &Item) -> String {
    format!("{}#{}", file.name, item.label())
}

/// The calls between the functions, then the links between the files.
fn pairs(scope: &Scope, lines: &Lines) -> (Pairs, Pairs) {
    let changed = |name: &str| lines.added.contains_key(name) || lines.removed.contains_key(name);
    let add = |pairs: &mut Pairs, ends: Ends, place: Place| {
        if ends.0 != ends.1 {
            pairs.entry(ends).and_modify(|first| *first = first.clone().min(place.clone())).or_insert(place);
        }
    };
    let read: Vec<(Pairs, Pairs)> = (0..scope.files.len())
        .into_par_iter()
        .map(|at| {
            let (mut calls, mut files) = (Pairs::new(), Pairs::new());
            let file = &scope.files[at];
            for (call, (to, item)) in scope.calls(at) {
                let target = &scope.files[to];
                let place = Place { path: file.name.into(), line: call.line };
                if changed(file.name) || changed(target.name) {
                    add(&mut files, (file.name.into(), target.name.into()), place.clone());
                }
                if file.is_test {
                    continue;
                }
                let from = match file.code.at(call.line) {
                    Some(from) => id_of(file, &file.code.items[from]),
                    None => file.name.to_string(),
                };
                add(&mut calls, (from, id_of(target, &target.code.items[item])), place);
            }
            (calls, files)
        })
        .collect();
    let (mut calls, mut files) = (Pairs::new(), Pairs::new());
    for (some_calls, some_files) in read {
        calls.extend(some_calls);
        files.extend(some_files);
    }
    for file in scope.files.iter().filter(|file| file.lang != Lang::Go) {
        for (to, line) in scope.imports(file) {
            if changed(file.name) || changed(to) {
                let place = Place { path: file.name.into(), line };
                files.insert((file.name.into(), to.into()), place);
            }
        }
    }
    files.retain(|(from, to), _| from != to);
    (calls, files)
}

fn join(old: Pairs, new: Pairs, lines: &Lines, anchor: impl Fn(DiffSide, &Place) -> Anchor) -> Vec<Link> {
    let gone = old.iter().filter(|(ends, _)| !new.contains_key(*ends));
    let gone = gone.map(|(ends, place)| (ends, Change3::Removed, anchor(DiffSide::Old, place)));
    let here = new.iter().map(|(ends, place)| {
        let change = match old.contains_key(ends) {
            false => Change3::Added,
            true if lines.has(DiffSide::New, place) => Change3::Changed,
            true => Change3::Same,
        };
        (ends, change, anchor(DiffSide::New, place))
    });
    let link = |(ends, change, line): (&Ends, Change3, Anchor)| Link {
        from: ends.0.clone(),
        to: ends.1.clone(),
        change,
        line: Some(line),
    };
    here.chain(gone).map(link).collect()
}

/// A function that the pull request touches.
#[derive(Default)]
struct Touched {
    old: Option<Function>,
    new: Option<Function>,
    added: u32,
    removed: u32,
    spot: Option<Anchor>,
}

/// The level of the functions, and all the links that touch it.
fn functions(
    old: &Scope,
    new: &Scope,
    lines: &Lines,
    links: Vec<Link>,
    anchor: impl Fn(DiffSide, &Place) -> Anchor,
) -> (MapLevel, Vec<Link>) {
    let mut all: BTreeMap<String, Touched> = BTreeMap::new();
    for (scope, side) in [(new, DiffSide::New), (old, DiffSide::Old)] {
        for (at, file) in scope.files.iter().enumerate().filter(|(_, file)| !file.is_test) {
            for (place, item) in file.code.items.iter().enumerate() {
                let one = all.entry(id_of(file, item)).or_default();
                let function = if side == DiffSide::Old { &mut one.old } else { &mut one.new };
                function.get_or_insert((at, place));
            }
            for (number, text) in lines.of(side, file.name) {
                let id = match file.code.at(number) {
                    Some(place) => id_of(file, &file.code.items[place]),
                    None if file.code.is_loose(number) => file.name.to_string(),
                    None => continue,
                };
                let one = all.entry(id).or_default();
                *(if side == DiffSide::Old { &mut one.removed } else { &mut one.added }) += 1;
                one.spot.get_or_insert_with(|| Anchor {
                    path: file.name.into(),
                    side,
                    line: number,
                    text: text.into(),
                });
            }
        }
    }
    let is_touched = |id: &str| all.get(id).is_some_and(|one| one.added + one.removed > 0);
    let links: Vec<Link> = links.into_iter().filter(|link| is_touched(&link.from) || is_touched(&link.to)).collect();

    let score = |id: &str, one: &Touched| {
        let changed = links.iter().filter(|link| link.change != Change3::Same && (link.from == id || link.to == id));
        changed.count() as u32 * 1000 + (one.added + one.removed).min(999)
    };
    let mut touched: Vec<(u32, &str)> =
        all.iter().filter(|(id, _)| is_touched(id)).map(|(id, one)| (score(id, one), id.as_str())).collect();
    touched.sort_by_key(|(score, id)| (Reverse(*score), *id));
    let shown: HashSet<&str> = touched.iter().take(MAX_FUNCTIONS).map(|(_, id)| *id).collect();
    let shown = around(&links, shown, |id| id.contains('#'));
    let more = touched.iter().filter(|(_, id)| !shown.contains(id)).count() as u32;

    let describe = |id: &str| {
        let one = all.get(id)?;
        let change = match (one.old, one.new) {
            _ if one.added + one.removed == 0 => Change3::Same,
            (None, Some(_)) => Change3::Added,
            (Some(_), None) => Change3::Removed,
            _ => Change3::Changed,
        };
        let (scope, side, function) = match (one.new, one.old) {
            (Some(function), _) => (new, DiffSide::New, Some(function)),
            (None, function) => (old, DiffSide::Old, function),
        };
        let item = function.map(|(file, place)| (&scope.files[file], &scope.files[file].code.items[place]));
        let path = item.map_or(id, |(file, _)| file.name).to_string();
        let at = item.map(|(_, item)| anchor(side, &Place { path: path.clone(), line: item.line }));
        Some(MapPart {
            id: id.into(),
            name: item.map_or_else(|| file_name(id).to_string(), |(file, item)| name_of(file, item)),
            kind: PartKind::Code,
            change,
            added: one.added,
            removed: one.removed,
            files: 1,
            at,
            before: one.old.map(|function| lines_of(old, function)),
            after: one.new.map(|function| lines_of(new, function)),
            spot: one.spot.clone(),
            about: item.map(|(_, item)| item.about.clone()).unwrap_or_default(),
            path,
        })
    };
    let parts: Vec<MapPart> = shown.iter().filter_map(|id| describe(id)).collect();
    let kept = kept(&links, &parts);
    (MapLevel { parts, links: kept, more }, links)
}

fn lines_of(scope: &Scope, (file, place): Function) -> (u32, u32) {
    let item = &scope.files[file].code.items[place];
    (item.first, item.last)
}

/// A default export without a name has the one of its file.
fn name_of(file: &Known, item: &Item) -> String {
    if item.name == code::DEFAULT { file_label(file.name) } else { item.label() }
}

/// The links between the parts that show.
fn kept(links: &[Link], parts: &[MapPart]) -> Vec<Link> {
    let ids: HashSet<&str> = parts.iter().map(|part| part.id.as_str()).collect();
    links.iter().filter(|link| ids.contains(&*link.from) && ids.contains(&*link.to)).cloned().collect()
}

/// Adds the parts that have the most links with those that show.
fn around<'a>(links: &'a [Link], shown: HashSet<&'a str>, can_show: impl Fn(&str) -> bool) -> BTreeSet<&'a str> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for link in links {
        let (from, to) = (link.from.as_str(), link.to.as_str());
        match (shown.contains(from), shown.contains(to)) {
            (true, false) => *counts.entry(to).or_default() += 1,
            (false, true) => *counts.entry(from).or_default() += 1,
            _ => {}
        }
    }
    let mut found: Vec<_> = counts.into_iter().filter(|(id, _)| can_show(id)).collect();
    found.sort_by_key(|(id, count)| (Reverse(*count), *id));
    shown.into_iter().chain(found.into_iter().take(MAX_AROUND).map(|(id, _)| id)).collect()
}

fn files(changes: &[Change], diffs: &[FileDiff], near: &[Near], links: Vec<Link>) -> (MapLevel, Vec<Aside>) {
    let mut aside = Vec::new();
    let (mut code, mut tests) = (Vec::new(), Vec::new());
    for diff in diffs {
        match part(&diff.path) {
            _ if diff.binary => aside.push(Aside { path: diff.path.clone(), why: AsideWhy::Settings }),
            Part::Source(_) | Part::Sql | Part::Unread(_) => code.push(diff),
            Part::Test => tests.push(diff),
            Part::Doc => aside.push(Aside { path: diff.path.clone(), why: AsideWhy::Doc }),
            Part::Skipped => aside.push(Aside { path: diff.path.clone(), why: AsideWhy::Generated }),
            Part::Other => aside.push(Aside { path: diff.path.clone(), why: AsideWhy::Settings }),
        }
    }
    let score = |diff: &FileDiff| {
        let changed = links
            .iter()
            .filter(|link| link.change != Change3::Same && (link.from == diff.path || link.to == diff.path));
        Reverse(changed.count() as u32 * 1000 + (diff.added + diff.removed).min(999))
    };
    code.sort_by_cached_key(|diff| (score(diff), diff.path.clone()));
    tests.sort_by_cached_key(|diff| (score(diff), diff.path.clone()));
    let mut out = code.split_off(code.len().min(MAX_FILES));
    out.extend(tests.split_off(tests.len().min(MAX_TESTS)));
    let more = out.len() as u32;
    aside.extend(out.into_iter().map(|diff| Aside { path: diff.path.clone(), why: AsideWhy::Room }));

    let shown: HashSet<&str> = code.iter().map(|diff| diff.path.as_str()).collect();
    let is_near = |id: &str| near.iter().any(|one| one.path == id);
    let mut shown = around(&links, shown, is_near);
    shown.extend(tests.iter().map(|diff| diff.path.as_str()));

    let lines = Lines::new(changes);
    let describe = |path: &str| {
        let diff = diffs.iter().find(|diff| diff.path == path);
        let read = changes.iter().find(|change| change.diff.path == path);
        let read = read.and_then(|change| change.after.as_ref().or(change.before.as_ref())).map(|read| &read.code);
        let code = read.or_else(|| near.iter().find(|one| one.path == path).map(|one| &one.code));
        MapPart {
            id: path.into(),
            name: file_label(path),
            path: path.into(),
            kind: if part(path) == Part::Test { PartKind::Test } else { PartKind::Code },
            change: match diff.map(|diff| diff.status) {
                None => Change3::Same,
                Some(FileStatus::Added) => Change3::Added,
                Some(FileStatus::Deleted) => Change3::Removed,
                Some(FileStatus::Modified | FileStatus::Renamed) => Change3::Changed,
            },
            added: diff.map_or(0, |diff| diff.added),
            removed: diff.map_or(0, |diff| diff.removed),
            files: 1,
            at: None,
            before: None,
            after: None,
            spot: lines.first(path),
            about: code.map(|code| code.about.clone()).unwrap_or_default(),
        }
    };
    let parts: Vec<MapPart> = shown.iter().map(|path| describe(path)).collect();
    let links = kept(&links, &parts);
    (MapLevel { parts, links, more }, aside)
}

/// The name of a file, or of its folder when many files have the same name.
fn file_label(path: &str) -> String {
    const COMMON: &[&str] = &["index", "route", "page", "mod", "main", "__init__", "handler", "types", "layout"];
    let name = tested(path).unwrap_or_else(|| file_name(path).to_string());
    let folder = file_name(parent(path));
    if COMMON.contains(&stem(&name)) && !folder.is_empty() { folder.into() } else { name }
}

/// `split` for `split.test.ts`, `split_test.go` and `test_split.py`
fn tested(path: &str) -> Option<String> {
    if part(path) != Part::Test {
        return None;
    }
    let name = stem(path);
    let short = [".test", ".spec", ".cy", ".e2e", "_test"].iter().find_map(|end| name.strip_suffix(end));
    Some(short.or_else(|| name.strip_prefix("test_")).unwrap_or(name).to_string())
}

/// A test without a link goes with the changed file of the same name, in the nearest folder.
fn by_test_name(changes: &[Change], links: &[Link]) -> Vec<Link> {
    let is_free =
        |change: &&Change| change.part == Part::Test && !links.iter().any(|link| link.from == change.diff.path);
    let near = |a: &str, b: &str| parent(a).split('/').zip(parent(b).split('/')).take_while(|(a, b)| a == b).count();
    let link = |test: &Change| {
        let name = tested(&test.diff.path)?;
        let same = changes.iter().filter(|change| change.part != Part::Test && stem(&change.diff.path) == name);
        let to = same.max_by_key(|change| near(&change.diff.path, &test.diff.path))?;
        Some(Link { from: test.diff.path.clone(), to: to.diff.path.clone(), change: Change3::Same, line: None })
    };
    changes.iter().filter(is_free).filter_map(link).collect()
}
