//! What the palette finds without the engine.

use crate::{
    client::Ask as _,
    go::{self, OpenSettings, Overlay, PaletteMode, Section, Target},
    keys,
    overlays::{
        Scope,
        lookup::{marks, rank},
    },
    questions::say as question,
    reviews::say::repo_name,
    sidebar::waits_for,
    tickets::act::icon_of,
    todo, words,
};
use protocol::{
    BoardRow, Decision, Hit, Pull, PullState, RowOf, Stand, Thread, ThreadKind, Ticket,
    replica::{Replica, ThreadGroup},
};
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
    Pull(PullState),
    /// The type of a ticket, in the color of its project.
    Ticket(Icon, SharedString),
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
    /// The search reads them too, such as the key of a ticket.
    pub words: String,
    /// It waits for the user.
    pub waits: bool,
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
            words: String::new(),
            waits: false,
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

/// A row that matches only by its other words comes after those that match by their name.
const BY_WORDS: usize = 100;

/// The rows that match, the best first. The order of the input separates two equal ones.
fn best(rows: Vec<Row>, query: &str, most: usize) -> Vec<Row> {
    let cost = |row: &Row| {
        rank(&row.label, query).or_else(|| Some(BY_WORDS + rank(&format!("{} {}", row.label, row.words), query)?))
    };
    let mut ranked: Vec<_> = rows.into_iter().filter_map(|row| Some((cost(&row)?, row))).collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().take(most).map(|(_, row)| Row { marks: marks(&row.label, query), ..row }).collect()
}

fn thread_row(thread: &Thread, cx: &App) -> Row {
    let act = Act::Go(Target::Thread(thread.id.clone()));
    let note = words::ago(cx.now(), thread.updated_at, cx.zone());
    Row::new(format!("thread {}", thread.id), Icon::Message, words::thread_title(thread), act).note(note)
}

fn pull_row(pull: &Pull) -> Row {
    let act = Act::Go(Target::Review(pull.id.clone()));
    let note = format!("{} #{}", repo_name(&pull.slug), pull.number);
    let words = format!("#{} {} {}", pull.number, pull.author, pull.slug);
    let row = Row::new(format!("pull {}", pull.id), Icon::Pull, pull.title.clone(), act).note(note);
    Row { words, start: Start::Pull(pull.state), ..row }
}

fn ticket_row(ticket: &Ticket) -> Row {
    let act = Act::Go(Target::Ticket(ticket.id.clone()));
    let start = Start::Ticket(icon_of(&ticket.kind), ticket.project().to_string().into());
    let row = Row::new(format!("ticket {}", ticket.id), Icon::Ticket, ticket.title.clone(), act);
    Row { start, words: ticket.key.clone(), ..row.note(ticket.key.clone()) }
}

fn board(scope: &Scope, cx: &App) -> Vec<BoardRow> {
    scope.workspace.as_ref().map(|workspace| cx.replica().board(workspace)).unwrap_or_default()
}

/// What waits for the user, in the order of the page Work.
pub fn yours(scope: &Scope, most: usize, cx: &App) -> Vec<Row> {
    let replica = cx.replica();
    let rows = board(scope, cx).into_iter().filter(|row| row.stand == Stand::Yours);
    let rows = rows.filter_map(|row| {
        Some(match row.of {
            RowOf::Review(pull) => pull_row(replica.pulls.get(&pull)?),
            RowOf::Thread(thread) => {
                let thread = replica.threads.get(&thread)?;
                thread_row(thread, cx).note(waits_for(thread, replica))
            }
            RowOf::Ticket(ticket) => {
                let row = ticket_row(replica.tickets.get(&ticket)?);
                let work = replica.work_on(&ticket).and_then(|work| replica.threads.get(&work.thread));
                let waits = work.filter(|thread| replica.group_of(thread) == ThreadGroup::Yours);
                match waits {
                    Some(thread) => row.note(waits_for(thread, replica)),
                    None => row,
                }
            }
        })
    });
    rows.take(most).map(|row| Row { waits: true, ..row }).collect()
}

/// The tickets that Claude works on, or those that wait for a start.
pub fn tickets(scope: &Scope, query: &str, started: bool, most: usize, cx: &App) -> Vec<Row> {
    let replica = cx.replica();
    let here = |ticket: &&Ticket| match replica.work_on(&ticket.id) {
        Some(work) => started && scope.workspace.as_ref().is_none_or(|here| here == &work.workspace),
        None => !started,
    };
    let mut found: Vec<_> = replica.tickets.values().filter(here).collect();
    found.sort_by_key(|ticket| std::cmp::Reverse(ticket.updated_at));
    best(found.into_iter().map(ticket_row).collect(), query, most)
}

/// The conversations that have their own row. The one of a ticket is on its page, and the one of an open pull request too.
pub fn threads(scope: &Scope, query: &str, most: usize, cx: &App) -> Vec<Row> {
    let replica = cx.replica();
    let is_open = |pull: &protocol::PullId| replica.pulls.get(pull).is_some_and(|pull| pull.state == PullState::Open);
    let shows = |thread: &&Thread| match &thread.kind {
        ThreadKind::Maintain => false,
        ThreadKind::Review { pull } => !is_open(pull),
        ThreadKind::Work => thread.work.is_none(),
    };
    let here = |thread: &&Thread| scope.workspace.as_ref().is_none_or(|scope| scope == &thread.workspace);
    // The archived ones come only for a text, after the others.
    let is_found = |thread: &&Thread| !thread.archived || thread.kind == ThreadKind::Work && !query.is_empty();
    let mut threads: Vec<_> = replica.threads.values().filter(is_found).filter(shows).filter(here).collect();
    threads.sort_by_key(|thread| (thread.archived, std::cmp::Reverse(thread.updated_at)));
    let rows = threads.into_iter().map(|thread| match &thread.kind {
        ThreadKind::Review { pull } => {
            let number = replica.pulls.get(pull).map_or(0, |pull| pull.number);
            let label = format!("PR #{number}, {}", thread.title);
            Row { label: label.into(), act: Act::Go(Target::Review(pull.clone())), ..thread_row(thread, cx) }
        }
        _ if thread.archived => thread_row(thread, cx).note("Archived"),
        _ => thread_row(thread, cx),
    });
    best(rows.collect(), query, most)
}

pub fn pulls(replica: &Replica, query: &str, most: usize) -> Vec<Row> {
    let mut pulls: Vec<_> = replica.pulls.values().filter(|pull| pull.state == PullState::Open).collect();
    pulls.sort_by_key(|pull| std::cmp::Reverse(pull.updated_at));
    best(pulls.into_iter().map(pull_row).collect(), query, most)
}

/// The questions of Claude, those that wait first.
pub fn questions(scope: &Scope, answered: &[Decision], query: &str, most: usize, cx: &App) -> Vec<Row> {
    let replica = cx.replica();
    let is_here = |decision: &&Decision| {
        decision.question().is_some() && scope.workspace.as_ref().is_none_or(|here| here == &decision.workspace)
    };
    let of_agents: Vec<Decision> = replica.agent_questions().collect();
    let open = replica.decisions.values().filter(|one| one.is_open()).chain(&of_agents);
    let mut waits: Vec<_> = open.filter(is_here).collect();
    waits.sort_by_key(|decision| std::cmp::Reverse(decision.created_at));
    let past = answered.iter().filter(|decision| !decision.is_open());
    let rows = waits.into_iter().chain(past).map(|decision| {
        let waits = decision.is_open();
        let note = if waits { "Your turn".to_string() } else { question::answer_of(decision).0 };
        let act = Act::Go(Target::Question(Box::new(decision.clone())));
        let row = Row::new(format!("question {}", decision.id), Icon::Ask, words::question_of(decision), act);
        Row { waits, words: format!("{note} {}", question::title_of(decision, cx)), ..row.note(note) }
    });
    best(rows.collect(), query, most)
}

/// The letters of a todo that the search reads.
const TODO_LETTERS: usize = 300;

/// The todos that wait, those with the nearest day first.
pub fn todos(query: &str, most: usize, cx: &App) -> Vec<Row> {
    let today = todo::today(cx);
    let mut todos: Vec<_> = cx.replica().todos.values().filter(|todo| todo.is_open()).collect();
    todos.sort_by_key(|todo| (todo.day.is_none(), todo.day, todo.order));
    let rows = todos.into_iter().map(|one| {
        let act = Act::Go(Target::Todo(Some(one.id.clone())));
        let label: String = one.name().chars().take(TODO_LETTERS).collect();
        let note = one.day.map(|day| todo::day_name(day, today)).unwrap_or_default();
        let row = Row::new(format!("todo {}", one.id), Icon::Todo, label, act).note(note);
        Row { words: one.text.chars().take(TODO_LETTERS).collect(), waits: one.is_due(today), ..row }
    });
    best(rows.collect(), query, most)
}

/// The first four show before the user types.
pub const FIRST_ACTIONS: usize = 4;

pub fn actions(scope: &Scope, cx: &App) -> Vec<Row> {
    let act = |action: Box<dyn Action>| Act::Do(action.into());
    let row = |icon, label: &str, act| Row::new(format!("action {label}"), icon, label.to_string(), act);
    let mut rows = vec![
        row(Icon::Plus, "Ask, or paste a ticket", act(Box::new(go::NewThread))).key::<go::NewThread>(cx),
        row(Icon::Eye, "Start review", act(Box::new(go::LaunchReview))).key::<go::LaunchReview>(cx),
    ];
    if scope.thread.is_some() {
        rows.push(row(Icon::Layers, "Show Claude’s context", Act::Open(Overlay::Tray)).key::<go::ToggleTray>(cx));
    }
    rows.extend([
        row(Icon::Settings, "Open settings", act(Box::new(OpenSettings))).key::<OpenSettings>(cx),
        row(Icon::Gauge, "Switch theme", Act::Theme),
        row(Icon::File, "Go to file", Act::Switch(PaletteMode::Files)).key::<go::FindFile>(cx),
        row(Icon::Search, "Search in files", Act::Switch(PaletteMode::Text)).key::<go::FindText>(cx),
        row(Icon::Clock, "Next question", act(Box::new(go::NextDecision))).key::<go::NextDecision>(cx),
        row(Icon::Eye, "Change detail level", act(Box::new(go::NextDetail))).key::<go::NextDetail>(cx),
        row(Icon::Gauge, "View Claude Code limits", Act::Open(Overlay::Limits)),
        row(Icon::Sidebar, "Toggle threads", act(Box::new(go::ToggleSidebar))).key::<go::ToggleSidebar>(cx),
        row(Icon::Panel, "Toggle panel", act(Box::new(go::TogglePanel))).key::<go::TogglePanel>(cx),
        row(Icon::Window, "New window", act(Box::new(go::NewWindow))).key::<go::NewWindow>(cx),
    ]);
    let thread = scope.thread.as_ref().and_then(|thread| cx.replica().threads.get(thread));
    if thread.is_some_and(Thread::has_own_row) {
        rows.push(row(Icon::Check, "Ship this thread", Act::Open(Overlay::Deliver)));
    }
    let sections = [
        ("Settings, notifications", Section::Notifications),
        ("Settings, reviews and forge access", Section::Reviews),
        ("Settings, tickets", Section::Tickets),
        ("Settings, steps and agents", Section::Steps),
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

pub fn pages(cx: &App) -> Vec<Row> {
    let row = |icon, label: &'static str, act| Row::new(format!("page {label}"), icon, label, act);
    let page = |icon, label, target| row(icon, label, Act::Go(target));
    vec![
        page(Icon::Rows, "Work", Target::Work).key::<go::OpenWork>(cx),
        page(Icon::Ticket, "Tickets", Target::Tickets).key::<go::OpenTickets>(cx),
        page(Icon::Pull, "Reviews", Target::Reviews).key::<go::OpenReviews>(cx),
        page(Icon::Ask, "Questions", Target::Questions).key::<go::OpenQuestions>(cx),
        page(Icon::Agents, "Agents", Target::Agents).key::<go::OpenAgents>(cx),
        page(Icon::Folder, "Code", Target::Files).key::<go::OpenCode>(cx),
        page(Icon::Todo, "Todo", Target::Todo(None)).key::<go::OpenTodo>(cx),
        page(Icon::Bug, "App errors", Target::Faults(None)),
        page(Icon::Setup, "Setup", Target::Settings(Section::Setup)),
    ]
}

/// The threads whose messages have the text.
pub fn said(hits: &[Hit], most: usize) -> Vec<Row> {
    let rows = hits.iter().filter_map(|hit| {
        let Hit::Thread { thread, title, excerpt } = hit else { return None };
        let act = Act::Go(Target::Thread(thread.clone()));
        let row = Row::new(format!("said {thread}"), Icon::Message, excerpt.clone(), act).note(title.clone());
        (!excerpt.is_empty()).then_some(row)
    });
    rows.take(most).collect()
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
