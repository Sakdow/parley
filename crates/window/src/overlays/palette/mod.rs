//! One field that finds a thread, a file, a text or an action.

mod draw;
mod find;
mod grep;

use super::{Scope, lookup};
use crate::{
    client::Ask as _,
    go::{self, Go, Open, PaletteMode, Target},
    words,
};
use find::{Act, Entry, Row};
use gpui_kit::component::input::{InputEvent, InputState};
use grep::Options;
use protocol::{Command, Decision, FoundFile, Hit, Place, Query, Reply, RepoId, Settings, ThemeChoice};
use std::time::Duration;
use ui::prelude::*;

/// After this time, the palette says that the engine still searches.
const SLOW: Duration = Duration::from_millis(300);
/// The results of each kind when the palette shows all the kinds.
const EACH: usize = 5;
/// The rows of each kind before the user types.
const FIRST: usize = 9;
const RECENT: usize = 4;
const PAGE: usize = 8;
/// A search in the text starts from this many letters.
const LETTERS: usize = 2;

pub struct Palette {
    mode: PaletteMode,
    scope: Scope,
    input: Entity<InputState>,
    globs: Entity<InputState>,
    options: Options,
    entries: Vec<Entry>,
    list: ListState,
    /// An index in `entries`. Titles are never selected.
    selected: Option<usize>,
    /// The user moved the selection, so new results do not take it back to the first row.
    moved: bool,
    hits: Vec<Hit>,
    files: Vec<FoundFile>,
    places: Vec<Place>,
    /// The files that Claude changed in the thread. They show before the user types.
    changed: Vec<FoundFile>,
    /// The questions that the user answered.
    answers: Vec<Decision>,
    asked: Task<()>,
    /// The text of the results on the screen.
    answered: Option<String>,
    refused: Option<String>,
    slow: bool,
    /// The search that runs. A new one replaces it, so an old answer never arrives.
    search: Option<Task<()>>,
    _typed: [Subscription; 2],
}

impl EventEmitter<DismissEvent> for Palette {}

impl Palette {
    pub fn new(mode: PaletteMode, scope: Scope, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(draw::placeholder(mode)));
            let globs = cx.new(|cx| InputState::new(window, cx).placeholder("Files: *.ts, !dist"));
            let mut this = Self {
                _typed: [&input, &globs].map(|field| cx.subscribe_in(field, window, Self::typed)),
                mode,
                scope,
                input,
                globs,
                options: Options::default(),
                entries: Vec::new(),
                list: ListState::new(0, ListAlignment::Top, px(200.)),
                selected: None,
                moved: false,
                hits: Vec::new(),
                files: Vec::new(),
                places: Vec::new(),
                changed: Vec::new(),
                answers: Vec::new(),
                asked: Task::ready(()),
                answered: None,
                refused: None,
                slow: false,
                search: None,
            };
            this.recall(cx);
            this.look(cx);
            this
        })
    }

    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_string()
    }

    fn typed(&mut self, field: &Entity<InputState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                self.moved = false;
                self.look(cx);
            }
            InputEvent::PressEnter { .. } if *field == self.globs => self.input.focus_handle(cx).focus(window, cx),
            InputEvent::PressEnter { .. } => self.accept(window, cx),
            _ => {}
        }
    }

    /// The files of the thread, for the list before the first letter.
    fn recall(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = self.scope.thread.clone() else { return };
        let changes = cx.ask(Query::Changes { thread });
        cx.spawn(async move |this, cx| {
            let Ok(Reply::Changes(repos)) = changes.await else { return };
            let _ = this.update(cx, |this, cx| {
                let files = repos.into_iter().flat_map(|changes| {
                    let repo = changes.repo;
                    changes.files.into_iter().map(move |file| FoundFile {
                        repo: repo.clone(),
                        path: file.path,
                        hits: Vec::new(),
                    })
                });
                this.changed = files.collect();
                this.build(cx);
            });
        })
        .detach();
    }

    fn repos(&self, cx: &App) -> Vec<RepoId> {
        let replica = cx.replica();
        let workspace = self.scope.workspace.as_ref().and_then(|id| replica.workspaces.get(id));
        workspace.map(|workspace| workspace.repos.clone()).unwrap_or_default()
    }

    /// Shows what the window knows at once, then asks the engine for the rest.
    fn look(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        (self.refused, self.slow) = (None, false);
        let workspace = self.scope.workspace.clone();
        let query = match self.mode {
            PaletteMode::All => workspace.map(|workspace| Query::Search { workspace, text: text.clone() }),
            PaletteMode::Files => workspace.map(|workspace| Query::FindFile { workspace, text: text.clone() }),
            PaletteMode::Text => {
                let globs = self.globs.read(cx).value().to_string();
                grep::query(&self.input.read(cx).value(), &globs, self.options, self.repos(cx)).map(Query::Grep)
            }
        };
        // The old results stay until the new ones, but only those that still match.
        self.hits.retain(|hit| !matches!(hit, Hit::File(file) if lookup::rank(&file.path, &text).is_none()));
        self.files.retain(|file| lookup::rank(&file.path, &text).is_some());
        self.ask_questions(&text, cx);
        let Some(query) = query else {
            self.search = None;
            self.places.clear();
            self.answered = Some(text);
            return self.build(cx);
        };
        let answer = cx.ask(query);
        self.search = Some(cx.spawn(async move |this, cx| {
            let late = cx.spawn({
                let this = this.clone();
                async move |cx| {
                    cx.background_executor().timer(SLOW).await;
                    let _ = this.update(cx, |this, cx| {
                        this.slow = true;
                        cx.notify();
                    });
                }
            });
            let answer = answer.await;
            drop(late);
            let _ = this.update(cx, |this, cx| {
                (this.slow, this.answered) = (false, Some(text));
                match answer {
                    Ok(Reply::Hits(hits)) => this.hits = hits,
                    Ok(Reply::Files(files)) => this.files = files,
                    Ok(Reply::Places(places)) => this.places = places,
                    Ok(_) => {}
                    Err(refusal) => {
                        this.places.clear();
                        this.refused = Some(words::join([words::refusal(&refusal).0.to_string(), refusal.detail]));
                    }
                }
                this.build(cx);
            });
        }));
        self.build(cx);
    }

    /// The rows to draw. The selection stays on the same row if the user moved it.
    fn build(&mut self, cx: &mut Context<Self>) {
        let before = self.selected.and_then(|at| self.key(at)).filter(|_| self.moved);
        let top = self.list.logical_scroll_top();
        self.entries = match self.mode {
            PaletteMode::All => self.all(cx),
            PaletteMode::Files => self.found_files(cx),
            PaletteMode::Text => grep::entries(&self.places, &self.input.read(cx).value(), self.options),
        };
        self.list.reset(self.entries.len());
        let same = before.and_then(|key| (0..self.entries.len()).find(|at| self.key(*at).as_ref() == Some(&key)));
        if same.is_some() {
            self.list.scroll_to(top);
        }
        self.selected = same.or_else(|| self.next(None, 1));
        cx.notify();
    }

    fn all(&self, cx: &App) -> Vec<Entry> {
        let text = self.text(cx);
        let (scope, past) = (&self.scope, &self.answers);
        let sections = if text.is_empty() {
            let actions = find::actions(scope, cx).into_iter().take(find::FIRST_ACTIONS).collect();
            vec![
                ("Your turn", find::yours(scope, FIRST, cx)),
                ("Questions", find::questions(scope, past, "", FIRST, cx)),
                ("Threads", find::threads(scope, "", RECENT, cx)),
                ("Actions", actions),
            ]
        } else {
            let files = self.hits.iter().filter_map(|hit| match hit {
                Hit::File(file) => Some(find::file(file, None)),
                _ => None,
            });
            let made = self.hits.iter().filter_map(find::work).collect();
            let pages = find::matching(find::pages(cx), &text, EACH);
            let is_page = pages.iter().any(|page| page.label.to_lowercase().starts_with(&text.to_lowercase()));
            let (first, pages) = if is_page { (pages, Vec::new()) } else { (Vec::new(), pages) };
            let mut found = vec![
                ("Pages", first),
                ("Work", find::tickets(scope, &text, true, EACH, cx)),
                ("Pull requests", find::pulls(cx.replica(), &text, EACH)),
                ("Tickets", find::tickets(scope, &text, false, EACH, cx)),
                ("Threads", find::threads(scope, &text, EACH, cx)),
                ("Questions", find::questions(scope, past, &text, EACH, cx)),
                ("Todos", find::todos(&text, EACH, cx)),
                ("Pages", pages),
                ("Actions", find::matching(find::actions(scope, cx), &text, EACH)),
                ("In the threads", find::said(&self.hits, EACH)),
                ("Made with Claude", find::matching(made, &text, EACH)),
                ("Files", files.take(EACH).collect()),
            ];
            if found.iter().any(|(_, rows)| !rows.is_empty()) {
                let label = format!("Search “{text}” in files");
                let grep = Row::new("grep", Icon::Search, label, Act::Switch(PaletteMode::Text));
                found.push(("Text", vec![grep]));
            }
            found
        };
        let sections = sections.into_iter().filter(|(_, rows)| !rows.is_empty());
        sections
            .flat_map(|(title, rows)| {
                [Entry::Title(title.into())].into_iter().chain(rows.into_iter().map(|row| Entry::Row(Box::new(row))))
            })
            .collect()
    }

    /// The questions that the user answered, for this text.
    fn ask_questions(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(workspace) = self.scope.workspace.clone().filter(|_| self.mode == PaletteMode::All) else { return };
        let query = Query::Questions { workspace, thread: None, text: text.into(), before: None, limit: FIRST as u32 };
        let answer = cx.ask(query);
        self.asked = cx.spawn(async move |this, cx| {
            let Ok(Reply::Questions(page)) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.answers = page.questions;
                this.build(cx);
            });
        });
    }

    /// Nothing has what the user typed.
    fn found_nothing(&self, cx: &App) -> bool {
        let text = self.text(cx);
        let looks = match self.mode {
            PaletteMode::All => true,
            PaletteMode::Files => !text.is_empty(),
            PaletteMode::Text => text.chars().count() >= LETTERS && !self.repos(cx).is_empty(),
        };
        looks
            && self.entries.is_empty()
            && self.refused.is_none()
            && self.scope.workspace.is_some()
            && self.answered.as_ref() == Some(&text)
    }

    fn ask_claude(&self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = Go(Target::Ask(self.text(cx)));
        window.dispatch_action(Box::new(go::Close), cx);
        window.dispatch_action(Box::new(ask), cx);
    }

    fn found_files(&self, cx: &App) -> Vec<Entry> {
        let replica = cx.replica();
        let several = self.repos(cx).len() > 1;
        let row = |file: &FoundFile| {
            let repo = replica.repos.get(&file.repo).filter(|_| several).map(|repo| repo.name.as_str());
            Entry::Row(Box::new(find::file(file, repo)))
        };
        let mut entries = Vec::new();
        if self.text(cx).is_empty() && !self.changed.is_empty() {
            entries.push(Entry::Title("Changed in this thread".into()));
            entries.extend(self.changed.iter().map(row));
            entries.push(Entry::Title("All files".into()));
        }
        entries.extend(self.files.iter().map(row));
        entries
    }

    fn key(&self, at: usize) -> Option<SharedString> {
        match self.entries.get(at)? {
            Entry::Row(row) => Some(row.key.clone()),
            Entry::Line { at, .. } => {
                let place = self.places.get(*at)?;
                Some(format!("{} {} {}", place.repo, place.path, place.line).into())
            }
            _ => None,
        }
    }

    /// The next row that the user can open. It goes around at the end.
    fn next(&self, from: Option<usize>, step: isize) -> Option<usize> {
        let count = self.entries.len() as isize;
        let start = from.map_or(if step > 0 { -1 } else { count }, |at| at as isize);
        (1..=count).map(|n| (start + n * step).rem_euclid(count) as usize).find(|at| self.key(*at).is_some())
    }

    fn step(&mut self, step: isize, times: usize, cx: &mut Context<Self>) {
        let mut at = self.selected;
        for index in 0..times {
            let next = self.next(at, step);
            let around = next.zip(at).is_some_and(|(next, at)| (next > at) != (step > 0));
            if index > 0 && around {
                break;
            }
            at = next;
        }
        self.selected = at;
        self.moved = true;
        if let Some(at) = at {
            // The title of the first group shows again with its first row.
            self.list.scroll_to_reveal_item(if self.next(None, 1) == Some(at) { 0 } else { at });
        }
        cx.notify();
    }

    fn pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "down" => self.step(1, 1, cx),
            "up" => self.step(-1, 1, cx),
            "pagedown" => self.step(1, PAGE, cx),
            "pageup" => self.step(-1, PAGE, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.selected {
            Some(at) => self.open(at, window, cx),
            None if self.found_nothing(cx) => self.ask_claude(window, cx),
            None => {}
        }
    }

    fn open(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let act = match self.entries.get(at) {
            Some(Entry::Row(row)) => row.act.clone(),
            Some(Entry::Line { at, .. }) => {
                let Some(place) = self.places.get(*at) else { return };
                Act::Go(Target::File { repo: place.repo.clone(), path: place.path.clone(), line: Some(place.line) })
            }
            _ => return,
        };
        let action: Box<dyn Action> = match act {
            Act::Switch(mode) => return self.switch(mode, window, cx),
            Act::Theme => return Self::change_theme(cx),
            Act::Visit(url) => {
                cx.open_url(&url);
                return cx.emit(DismissEvent);
            }
            Act::Go(target) => Box::new(Go(target)),
            Act::Open(overlay) => Box::new(Open(overlay)),
            Act::Do(action) => action.boxed_clone(),
        };
        // The overlay closes first, so the action finds the keyboard where the user left it.
        window.dispatch_action(Box::new(go::Close), cx);
        window.dispatch_action(action, cx);
    }

    /// The palette stays open, so the user can look at the theme and take the other one back.
    fn change_theme(cx: &mut Context<Self>) {
        let settings = cx.settings().clone();
        let theme = if settings.theme == ThemeChoice::Light { ThemeChoice::Dark } else { ThemeChoice::Light };
        cx.command(Command::UpdateSettings(Settings { theme, ..settings }.into()));
    }

    fn switch(&mut self, mode: PaletteMode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        self.moved = false;
        self.input.update(cx, |input, cx| {
            input.set_placeholder(draw::placeholder(mode), window, cx);
            if mode == PaletteMode::Files {
                input.set_value("", window, cx);
            }
        });
        self.input.focus_handle(cx).focus(window, cx);
        self.look(cx);
    }

    /// The keyboard stays in the field, so the user can go on with the text.
    fn set_options(&mut self, change: impl FnOnce(&mut Options), window: &mut Window, cx: &mut Context<Self>) {
        change(&mut self.options);
        self.input.focus_handle(cx).focus(window, cx);
        self.look(cx);
    }
}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}
