//! What the palette finds without the engine.

use crate::{
    client::Ask as _,
    go::{self, OpenReviews, OpenSettings, Overlay, PaletteMode, Section, Target},
    keys,
    overlays::{
        Scope,
        lookup::{marks, rank},
    },
    words,
};
use protocol::{Hit, PullState, ThreadKind, replica::Replica};
use std::{ops::Range, rc::Rc};
use ui::prelude::*;

pub enum Entry {
    Title(SharedString),
    Row(Box<Row>),
    /// A file of a search in the text, above its lines.
    File {
        icon: FileIcon,
        name: SharedString,
        folder: SharedString,
        count: usize,
    },
    Line {
        at: usize,
        number: u32,
        text: SharedString,
        marks: Vec<Range<usize>>,
    },
}

/// What a row starts with.
#[derive(Clone)]
pub enum Start {
    Icon(Icon),
    File(FileIcon),
    /// The sign of a workspace.
    Sign(Sign),
}

#[derive(Clone)]
pub struct Row {
    /// The same row keeps the selection when the results change.
    pub key: SharedString,
    pub start: Start,
    pub label: SharedString,
    pub marks: Vec<Range<usize>>,
    pub detail: SharedString,
    pub note: SharedString,
    pub keys: Option<SharedString>,
    pub act: Act,
}

#[derive(Clone)]
pub enum Act {
    Go(Target),
    Open(Overlay),
    Do(Rc<dyn Action>),
    /// Continues in another mode with the same text.
    Switch(PaletteMode),
    Theme,
    Visit(String),
}

impl Row {
    pub fn new(key: impl Into<SharedString>, icon: Icon, label: impl Into<SharedString>, act: Act) -> Self {
        Self {
            key: key.into(),
            start: Start::Icon(icon),
            label: label.into(),
            marks: Vec::new(),
            detail: SharedString::default(),
            note: SharedString::default(),
            keys: None,
            act,
        }
    }

    fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = note.into();
        self
    }

    fn key<A: Action>(mut self, cx: &App) -> Self {
        self.keys = Some(keys::of::<A>(cx));
        self
    }
}

/// The rows that match, the best first. The order of the input separates two equal ones.
fn best(rows: Vec<Row>, query: &str, most: usize) -> Vec<Row> {
    let mut ranked: Vec<_> = rows.into_iter().filter_map(|row| Some((rank(&row.label, query)?, row))).collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().take(most).map(|(_, row)| Row { marks: marks(&row.label, query), ..row }).collect()
}

pub fn threads(scope: &Scope, query: &str, most: usize, cx: &App) -> Vec<Row> {
    let replica = cx.replica();
    let here = |workspace| scope.workspace.as_ref().is_none_or(|scope| scope == workspace);
    let mut threads: Vec<_> = replica
        .threads
        .values()
        .filter(|thread| thread.kind != ThreadKind::Maintain && !thread.archived && here(&thread.workspace))
        .collect();
    threads.sort_by_key(|thread| std::cmp::Reverse(thread.updated_at));
    let rows = threads.into_iter().map(|thread| {
        let (label, act) = match &thread.kind {
            ThreadKind::Review { pull } => {
                let number = replica.pulls.get(pull).map_or(0, |pull| pull.number);
                (format!("PR #{number}, {}", thread.title), Act::Go(Target::Review(pull.clone())))
            }
            _ => (thread.title.clone(), Act::Go(Target::Thread(thread.id.clone()))),
        };
        Row::new(format!("thread {}", thread.id), Icon::Message, label, act).note(words::ago(
            cx.now(),
            thread.updated_at,
            cx.zone(),
        ))
    });
    best(rows.collect(), query, most)
}

pub fn pulls(replica: &Replica, query: &str, most: usize) -> Vec<Row> {
    let mut pulls: Vec<_> = replica.pulls.values().filter(|pull| pull.state == PullState::Open).collect();
    pulls.sort_by_key(|pull| std::cmp::Reverse(pull.updated_at));
    let rows = pulls.into_iter().map(|pull| {
        let label = format!("#{} {}", pull.number, pull.title);
        let act = Act::Go(Target::Review(pull.id.clone()));
        Row::new(format!("pull {}", pull.id), Icon::Pull, label, act).note(pull.slug.clone())
    });
    best(rows.collect(), query, most)
}

/// The first four show before the user types.
pub const FIRST_ACTIONS: usize = 4;

pub fn actions(scope: &Scope, cx: &App) -> Vec<Row> {
    let act = |action: Box<dyn Action>| Act::Do(action.into());
    let row = |icon, label: &str, act| Row::new(format!("action {label}"), icon, label.to_string(), act);
    let mut rows = vec![row(Icon::Goal, "Start review", act(Box::new(go::LaunchReview))).key::<go::LaunchReview>(cx)];
    if scope.thread.is_some() {
        rows.push(row(Icon::Layers, "Show Claude’s context", Act::Open(Overlay::Tray)).key::<go::ToggleTray>(cx));
    }
    rows.extend([
        row(Icon::Settings, "Open settings", act(Box::new(OpenSettings))).key::<OpenSettings>(cx),
        row(Icon::Gauge, "Switch theme", Act::Theme),
        row(Icon::Plus, "New thread", act(Box::new(go::NewThread))).key::<go::NewThread>(cx),
        row(Icon::File, "Go to file", Act::Switch(PaletteMode::Files)).key::<go::FindFile>(cx),
        row(Icon::Search, "Search in files", Act::Switch(PaletteMode::Text)).key::<go::FindText>(cx),
        row(Icon::Pull, "Open reviews", act(Box::new(OpenReviews))).key::<OpenReviews>(cx),
        row(Icon::Clock, "Next question", act(Box::new(go::NextDecision))).key::<go::NextDecision>(cx),
        row(Icon::Eye, "Change detail level", act(Box::new(go::NextDetail))).key::<go::NextDetail>(cx),
        row(Icon::Gauge, "View Claude Code limits", Act::Open(Overlay::Limits)),
        row(Icon::Sidebar, "Toggle threads", act(Box::new(go::ToggleSidebar))).key::<go::ToggleSidebar>(cx),
        row(Icon::Panel, "Toggle panel", act(Box::new(go::TogglePanel))).key::<go::TogglePanel>(cx),
        row(Icon::Window, "New window", act(Box::new(go::NewWindow))).key::<go::NewWindow>(cx),
        row(Icon::Bug, "View app errors", Act::Go(Target::Faults(None))),
        row(Icon::Setup, "Resume setup", Act::Go(Target::Setup)),
    ]);
    let thread = scope.thread.as_ref().and_then(|thread| cx.replica().threads.get(thread));
    if thread.is_some_and(|thread| thread.kind == ThreadKind::Work) {
        rows.push(row(Icon::Check, "Ship this thread", Act::Open(Overlay::Deliver)));
    }
    let sections = [
        ("Settings, notifications", Section::Notifications),
        ("Settings, reviews and forge access", Section::Reviews),
        ("Settings, Claude", Section::Claude),
        ("Settings, workspaces and repos", Section::Workspaces),
        ("Settings, appearance", Section::Appearance),
        ("Settings, shortcuts", Section::Keys),
        ("Settings, app errors", Section::Maintainer),
        ("Settings, engine", Section::Engine),
        ("Settings, app memory", Section::Memory),
    ];
    rows.extend(sections.map(|(label, section)| row(Icon::Settings, label, Act::Go(Target::Settings(section)))));
    let about = format!("About {}", Edition::of(cx).product());
    rows.push(row(Icon::Settings, &about, Act::Go(Target::Settings(Section::About))));
    let others = cx.replica().workspaces.values().filter(|workspace| Some(&workspace.id) != scope.workspace.as_ref());
    rows.extend(others.map(|workspace| Row {
        start: Start::Sign(crate::sign::of(workspace)),
        ..row(
            Icon::Layers,
            &format!("Switch to workspace {}", workspace.name),
            Act::Go(Target::Workspace(Some(workspace.id.clone()))),
        )
    }));
    rows.push(row(Icon::Plus, "New workspace", Act::Go(Target::Workspace(None))));
    rows
}

pub fn matching(rows: Vec<Row>, query: &str, most: usize) -> Vec<Row> {
    best(rows, query, most)
}

/// A file with its name first. The engine gives the ranges that match in the whole path.
pub fn file(found: &protocol::FoundFile, repo: Option<&str>) -> Row {
    let (folder, name) = found.path.rsplit_once('/').unwrap_or(("", &found.path));
    let start = found.path.len() - name.len();
    let inside = found.hits.iter().map(|(from, to)| (*from as usize, *to as usize)).filter(|(from, _)| *from >= start);
    let marks = inside.map(|(from, to)| from - start..to - start).filter(|range| name.get(range.clone()).is_some());
    let target = Target::File { repo: found.repo.clone(), path: found.path.clone(), line: None };
    Row {
        start: Start::File(FileIcon::of(name)),
        marks: marks.collect(),
        detail: folder.to_string().into(),
        note: repo.unwrap_or_default().to_string().into(),
        ..Row::new(format!("file {} {}", found.repo, found.path), Icon::File, name.to_string(), Act::Go(target))
    }
}

/// What a thread made. It opens on the forge if it has an address, or in its thread.
pub fn work(hit: &Hit) -> Option<Row> {
    let Hit::Work { thread, label, url } = hit else { return None };
    let (note, act) = match url {
        Some(url) => ("on the forge", Act::Visit(url.clone())),
        None => ("in its thread", Act::Go(Target::Thread(thread.clone()))),
    };
    Some(Row::new(format!("work {thread} {label}"), Icon::File, label.clone(), act).note(note))
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::FoundFile;

    #[test]
    fn the_best_match_is_the_first() {
        let row =
            |label: &str| Row::new(label.to_string(), Icon::File, label.to_string(), Act::Switch(PaletteMode::All));
        let rows = vec![row("README du node"), row("Le node"), row("Node")];
        let labels: Vec<_> = best(rows, "node", 2).into_iter().map(|row| row.label.to_string()).collect();
        assert_eq!(labels, ["Node", "README du node"]);
    }

    #[test]
    fn a_file_marks_only_its_name() {
        let found = FoundFile { repo: "r".into(), path: "search/db.test.ts".into(), hits: vec![(0, 3), (7, 9)] };
        let row = file(&found, None);
        assert_eq!((row.label.as_ref(), row.detail.as_ref()), ("db.test.ts", "search"));
        assert_eq!(row.marks, vec![0..2]);
    }
}
