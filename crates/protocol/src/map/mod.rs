//! The three levels of the map of a pull request, and the way through the code that leads to a comment.

mod modules;

pub use modules::{is_group, module_of};

use crate::{Anchor, ArchMap, Change3, DiffSide, Link, Point, PointKind, ReviewMessage};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// The callers that a path shows before the function of the comment.
const CALLERS: usize = 3;
/// The functions that a path shows after it.
const CALLED: usize = 2;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum MapDepth {
    #[default]
    Modules,
    Files,
    Functions,
}

/// The parts of one level and the links between them. A link goes from what reads to what it reads.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MapLevel {
    pub parts: Vec<MapPart>,
    pub links: Vec<Link>,
    /// The changed parts that have no place.
    #[serde(default)]
    pub more: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapPart {
    /// The path of a file. A function adds `#` and its name.
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: PartKind,
    pub change: Change3,
    pub added: u32,
    pub removed: u32,
    /// Number of files. More than 1 for a folder.
    pub files: u32,
    /// The line that declares a function.
    pub at: Option<Anchor>,
    /// The first and the last line of a function in each version. Both are empty for a file.
    pub before: Option<(u32, u32)>,
    pub after: Option<(u32, u32)>,
    /// The first line that the pull request changes.
    pub spot: Option<Anchor>,
    /// What the code says about itself, in one sentence.
    pub about: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartKind {
    #[default]
    Code,
    Test,
    /// Another repository, which still reads a name that the pull request removes.
    Repo,
}

/// A changed file that has no place on the map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Aside {
    pub path: String,
    pub why: AsideWhy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AsideWhy {
    Doc,
    Settings,
    Generated,
    /// The map is full.
    Room,
}

/// The way through the code that leads to a comment, from the first caller to what the code calls.
#[derive(Debug, Clone, PartialEq)]
pub struct CodePath {
    pub steps: Vec<PathStep>,
    /// The index of the step that has the comment.
    pub here: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PathStep {
    /// The id of a function.
    pub part: String,
    pub way: StepWay,
    pub at: Anchor,
}

/// The places in a level of the links and of the parts that a change is about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Touched {
    pub parts: Vec<usize>,
    pub links: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepWay {
    /// The function calls the one of the next step.
    Calls(String),
    Comment,
    /// The function of the step before calls this one.
    CalledBy(String),
}

impl MapPart {
    pub fn is_changed(&self) -> bool {
        self.change != Change3::Same
    }

    pub fn holds(&self, anchor: &Anchor) -> bool {
        let lines = if anchor.side == DiffSide::Old { self.before } else { self.after };
        let is_file = self.at.is_none();
        self.path == anchor.path
            && (is_file || lines.is_some_and(|(first, last)| (first..=last).contains(&anchor.line)))
    }

    fn length(&self) -> u32 {
        self.after.or(self.before).map_or(u32::MAX, |(first, last)| last.saturating_sub(first))
    }
}

impl MapLevel {
    pub fn part(&self, id: &str) -> Option<&MapPart> {
        self.parts.iter().find(|part| part.id == id)
    }

    /// The smallest part that holds a line.
    pub fn part_at(&self, anchor: &Anchor) -> Option<&MapPart> {
        self.parts
            .iter()
            .filter(|part| part.kind != PartKind::Repo && part.holds(anchor))
            .min_by_key(|one| one.length())
    }

    /// The parts that read this one, then those that it reads.
    pub fn neighbors(&self, id: &str) -> (Vec<&MapPart>, Vec<&MapPart>) {
        let readers = self.links.iter().filter(|link| link.to == id).filter_map(|link| self.part(&link.from));
        let read = self.links.iter().filter(|link| link.from == id).filter_map(|link| self.part(&link.to));
        (readers.collect(), read.collect())
    }

    /// `None` if the line of the comment is in no function of the level.
    pub fn path_to(&self, comment: &Anchor) -> Option<CodePath> {
        let target = self.part_at(comment).filter(|part| part.at.is_some())?;
        let line_of = |link: &Link| link.line.clone();
        let mut before = Vec::new();
        let mut seen = HashSet::from([target.id.as_str()]);
        let mut here = target;
        while before.len() < CALLERS {
            let callers = self.links.iter().filter(|link| link.to == here.id && link.change != Change3::Removed);
            let next = callers
                .filter_map(|link| Some((link, self.part(&link.from)?, line_of(link)?)))
                .filter(|(_, part, _)| !seen.contains(part.id.as_str()))
                .min_by_key(|(link, part, _)| (link.change == Change3::Same, !part.is_changed(), part.id.clone()));
            let Some((_, caller, at)) = next else { break };
            before.push(PathStep { part: caller.id.clone(), way: StepWay::Calls(here.name.clone()), at });
            seen.insert(&caller.id);
            here = caller;
        }
        before.reverse();
        let place = before.len();
        let mut steps = before;
        steps.push(PathStep { part: target.id.clone(), way: StepWay::Comment, at: comment.clone() });

        let mut called: Vec<_> = self
            .links
            .iter()
            .filter(|link| link.from == target.id && link.change != Change3::Removed)
            .filter_map(|link| Some((link, self.part(&link.to)?)))
            .filter(|(_, part)| part.at.is_some() && !seen.contains(part.id.as_str()))
            .collect();
        called.sort_by_key(|(link, part)| {
            (link.line.as_ref().map_or(u32::MAX, |at| at.line.abs_diff(comment.line)), part.id.clone())
        });
        steps.extend(called.into_iter().take(CALLED).filter_map(|(_, part)| {
            let at = part.at.clone()?;
            Some(PathStep { part: part.id.clone(), way: StepWay::CalledBy(target.name.clone()), at })
        }));
        Some(CodePath { steps, here: place })
    }

    /// The parts that `keep` refuses go away with their links.
    pub fn only(&self, keep: impl Fn(&MapPart) -> bool) -> Self {
        let parts: Vec<_> = self.parts.iter().filter(|part| keep(part)).cloned().collect();
        let ids: HashSet<&str> = parts.iter().map(|part| part.id.as_str()).collect();
        let links = self.links.iter().filter(|link| ids.contains(&*link.from) && ids.contains(&*link.to));
        Self { links: links.cloned().collect(), more: self.more, parts }
    }
}

impl CodePath {
    /// The calls from each step to the next one: the part that calls, then the part that it calls.
    pub fn calls(&self) -> impl Iterator<Item = (&str, &str)> {
        self.steps.windows(2).map(|pair| {
            let after_comment = matches!(pair[1].way, StepWay::CalledBy(_));
            let left = if after_comment { &self.steps[self.here].part } else { &pair[0].part };
            (left.as_str(), pair[1].part.as_str())
        })
    }

    /// The path goes along this link, in one direction or in the other.
    pub fn takes(&self, from: &str, to: &str) -> bool {
        self.calls().any(|call| call == (from, to))
    }

    /// The numbers of the steps on a part, from 1.
    pub fn numbers(&self, part: &str) -> Vec<usize> {
        self.steps.iter().enumerate().filter(|(_, step)| step.part == part).map(|(at, _)| at + 1).collect()
    }
}

impl ArchMap {
    /// One level, ready to draw. `ignored` has the removed names that the user does not want to see.
    pub fn level(&self, depth: MapDepth, ignored: &[String]) -> Cow<'_, MapLevel> {
        match depth {
            MapDepth::Modules => Cow::Owned(self.modules_level(ignored)),
            MapDepth::Files => self.with_readers(&self.files, ignored),
            MapDepth::Functions => self.with_readers(&self.functions, ignored),
        }
    }

    /// The part of a level where a comment is.
    pub fn part_of<'a>(&self, level: &'a MapLevel, depth: MapDepth, comment: &Anchor) -> Option<&'a MapPart> {
        match depth {
            MapDepth::Files | MapDepth::Functions => level.part_at(comment),
            MapDepth::Modules => {
                let is_test = self.files.part(&comment.path).is_some_and(|part| part.kind == PartKind::Test);
                let id = if is_test {
                    level.parts.iter().find(|part| part.kind == PartKind::Test).map(|part| part.id.as_str())
                } else {
                    module_of(&self.modules, &comment.path).map(|at| self.modules[at].id.as_str())
                };
                level.part(id?)
            }
        }
    }

    /// The changed files without a place on a level.
    pub fn aside_of(&self, level: &MapLevel, depth: MapDepth) -> Vec<Aside> {
        let mut aside = self.aside.clone();
        if depth == MapDepth::Modules {
            let is_out = |path: &str| {
                let module = module_of(&self.modules, path).map(|at| &self.modules[at].id);
                module.is_some_and(|id| level.part(id).is_none())
            };
            aside.retain(|one| one.why != AsideWhy::Room || is_out(&one.path));
            let files = self.files.parts.iter().filter(|part| part.is_changed() && part.kind == PartKind::Code);
            let out = files.filter(|part| is_out(&part.path));
            aside.extend(out.map(|part| Aside { path: part.path.clone(), why: AsideWhy::Room }));
        }
        aside
    }

    /// What a change is about on a level. Both lists are empty if its code has no place there.
    pub fn touched(&self, level: &MapLevel, depth: MapDepth, point: &Point) -> Touched {
        let place = |id: &str| level.parts.iter().position(|part| part.id == id);
        let module = |id: &str| match depth {
            MapDepth::Modules => Some(id.to_string()),
            MapDepth::Files | MapDepth::Functions => {
                let part = level.part(id).filter(|part| part.kind == PartKind::Code)?;
                module_of(&self.modules, &part.path).map(|at| self.modules[at].id.clone())
            }
        };
        let links: Vec<usize> = match &point.kind {
            PointKind::NewLink { from, to, .. } => {
                let is_here =
                    |link: &Link| module(&link.from).as_ref() == Some(from) && module(&link.to).as_ref() == Some(to);
                let found = level.links.iter().enumerate().filter(|(_, link)| is_here(link));
                let (new, others): (Vec<_>, Vec<_>) = found.partition(|(_, link)| link.change != Change3::Same);
                let kept = if new.is_empty() { others } else { new };
                kept.into_iter().map(|(at, _)| at).collect()
            }
            PointKind::StillRead { name, .. } => {
                let removed = self.removed.iter().find(|one| one.name == *name);
                let is_reader = |link: &Link| {
                    let repo = level.part(&link.from).filter(|part| part.kind == PartKind::Repo);
                    let readers = removed.map_or(&[][..], |one| &one.readers);
                    repo.is_some_and(|repo| readers.iter().any(|reader| reader.repo == repo.name))
                };
                let found = level.links.iter().enumerate().filter(|(_, link)| is_reader(link));
                found.map(|(at, _)| at).collect()
            }
            PointKind::NewDependency { .. } | PointKind::Schema => Vec::new(),
        };
        let ends = links.iter().flat_map(|at| [&level.links[*at].from, &level.links[*at].to]);
        let mut parts: Vec<usize> = ends.filter_map(|id| place(id)).collect();
        if parts.is_empty() {
            let part = point.anchor.as_ref().and_then(|anchor| self.part_of(level, depth, anchor));
            parts.extend(part.and_then(|part| place(&part.id)));
        }
        parts.sort_unstable();
        parts.dedup();
        Touched { parts, links }
    }

    /// The comments of the review on each part of a level, in the order of `messages`.
    pub fn comments_on<'m>(
        &self,
        level: &MapLevel,
        depth: MapDepth,
        messages: impl IntoIterator<Item = &'m ReviewMessage>,
    ) -> HashMap<String, Vec<&'m ReviewMessage>> {
        let mut found: HashMap<String, Vec<&ReviewMessage>> = HashMap::new();
        for message in messages {
            if let Some(part) = self.part_of(level, depth, &message.anchor) {
                found.entry(part.id.clone()).or_default().push(message);
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn part(id: &str, change: Change3) -> MapPart {
        let (path, name) = id.split_once('#').unwrap_or((id, id));
        MapPart {
            id: id.into(),
            name: name.into(),
            path: path.into(),
            kind: PartKind::Code,
            change,
            added: 1,
            removed: 0,
            files: 1,
            at: None,
            before: None,
            after: None,
            spot: None,
            about: String::new(),
        }
    }

    fn function(id: &str, change: Change3, lines: (u32, u32)) -> MapPart {
        let part = part(id, change);
        let at = line(&part.path, lines.0);
        MapPart { at: Some(at), after: Some(lines), before: (change == Change3::Same).then_some(lines), ..part }
    }

    fn line(path: &str, line: u32) -> Anchor {
        Anchor { path: path.into(), side: DiffSide::New, line, text: format!("line {line}") }
    }

    fn call(from: &str, to: &str, change: Change3, at: u32) -> Link {
        let path = from.split('#').next().unwrap_or_default();
        Link { from: from.into(), to: to.into(), change, line: Some(line(path, at)) }
    }

    fn level() -> MapLevel {
        use Change3::{Added, Changed, Removed, Same};
        MapLevel {
            parts: vec![
                function("web.ts#show", Same, (1, 9)),
                function("web.ts#route", Changed, (10, 30)),
                function("split.ts#split", Changed, (1, 40)),
                function("split.ts#inner", Added, (10, 20)),
                function("text.ts#trim", Same, (5, 8)),
                function("text.ts#join", Added, (9, 12)),
                function("text.ts#words", Added, (13, 14)),
            ],
            links: vec![
                call("web.ts#show", "split.ts#inner", Same, 3),
                call("web.ts#route", "split.ts#inner", Added, 12),
                call("web.ts#show", "web.ts#route", Same, 4),
                call("split.ts#inner", "text.ts#words", Same, 11),
                call("split.ts#inner", "text.ts#trim", Same, 15),
                call("split.ts#inner", "text.ts#join", Added, 14),
                call("split.ts#inner", "split.ts#split", Removed, 14),
            ],
            more: 0,
        }
    }

    fn said(path: &CodePath) -> Vec<String> {
        path.steps.iter().map(|step| format!("{} {:?} {}", step.part, step.way, step.at.line)).collect()
    }

    #[test]
    fn a_line_is_in_the_smallest_function_that_holds_it() {
        let level = level();
        let at = |path: &str, number| level.part_at(&line(path, number)).map(|part| part.name.as_str());
        assert_eq!(at("split.ts", 15), Some("inner"));
        assert_eq!(at("split.ts", 30), Some("split"));
        assert_eq!(at("split.ts", 41), None);
        let old = |path: &str, number| Anchor { side: DiffSide::Old, ..line(path, number) };
        assert_eq!(level.part_at(&old("split.ts", 15)), None, "the function was not there");
        assert_eq!(level.part_at(&old("text.ts", 6)).map(|part| part.name.as_str()), Some("trim"));
    }

    #[test]
    fn a_path_goes_from_the_callers_to_the_comment_then_to_what_the_code_calls() {
        let level = level();
        let path = level.path_to(&line("split.ts", 15)).expect("the line is in a function");
        assert_eq!(
            said(&path),
            [
                "web.ts#show Calls(\"route\") 4",
                "web.ts#route Calls(\"inner\") 12",
                "split.ts#inner Comment 15",
                "text.ts#trim CalledBy(\"inner\") 5",
                "text.ts#join CalledBy(\"inner\") 9",
            ]
        );
        assert_eq!(path.here, 2);
        assert!(path.takes("web.ts#route", "split.ts#inner"));
        assert!(path.takes("split.ts#inner", "text.ts#join"), "the last step starts from the comment");
        assert!(!path.takes("text.ts#trim", "text.ts#join"));
        assert_eq!(path.numbers("split.ts#inner"), [3]);
        assert_eq!(level.path_to(&line("other.ts", 1)), None);
    }

    #[test]
    fn two_functions_that_call_each_other_make_a_path_that_ends() {
        let mut level = level();
        level.links = vec![
            call("text.ts#trim", "text.ts#join", Change3::Same, 6),
            call("text.ts#join", "text.ts#trim", Change3::Same, 10),
        ];
        let path = level.path_to(&line("text.ts", 6)).expect("the line is in a function");
        assert_eq!(said(&path), ["text.ts#join Calls(\"trim\") 10", "text.ts#trim Comment 6"]);
    }

    #[test]
    fn a_change_is_about_the_links_between_its_two_modules() {
        let module = |id: &str| crate::Module {
            id: id.into(),
            label: id.into(),
            files: 1,
            lines_before: 9,
            lines_after: 9,
            added: 1,
            removed: 0,
            change: Change3::Changed,
        };
        let map = ArchMap {
            modules: vec![module("web"), module("split"), module("text")],
            functions: level(),
            ..Default::default()
        };
        let new = |from: &str, to: &str, anchor| Point {
            kind: PointKind::NewLink { from: from.into(), to: to.into(), against: false },
            subject: String::new(),
            anchor,
            risk: 0,
            message: None,
        };
        let touched = |point: &Point| map.touched(&map.functions, MapDepth::Functions, point);
        assert_eq!(touched(&new("web", "split", None)), Touched { parts: vec![1, 3], links: vec![1] });
        let other = touched(&new("text", "web", Some(line("text.ts", 6))));
        assert_eq!(other, Touched { parts: vec![4], links: vec![] }, "the function that has the line");
        assert_eq!(touched(&new("text", "web", None)), Touched::default());
    }

    #[test]
    fn a_level_without_a_part_has_no_link_to_it() {
        let level = level().only(|part| part.is_changed());
        assert_eq!(level.parts.len(), 5);
        assert_eq!(level.links.len(), 4);
        let (readers, read) = level.neighbors("split.ts#inner");
        assert_eq!(readers.iter().map(|part| part.name.as_str()).collect::<Vec<_>>(), ["route"]);
        assert_eq!(read.iter().map(|part| part.name.as_str()).collect::<Vec<_>>(), ["words", "join", "split"]);
    }
}
