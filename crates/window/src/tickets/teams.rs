//! The teams that the user follows: the menu that finds one by its name, and what the user does with one.

pub use super::menus::Closed;

use crate::{
    client::Ask as _,
    go::{self, Section, Target},
};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{Command, Query, Reply, TrackerBoard, TrackerSettings, TrackerTeam};
use std::time::Duration;
use ui::prelude::*;

/// The teams that the menu shows. The search finds the others.
const BOARDS: usize = 8;
/// The user still writes during this time.
const TYPING: Duration = Duration::from_millis(200);

/// Changes what the app reads in the tracker.
pub fn change(edit: impl FnOnce(&mut TrackerSettings), cx: &mut App) {
    let mut settings = cx.settings().clone();
    edit(&mut settings.tracker);
    cx.command(Command::UpdateSettings(settings.into()));
}

/// Says that the user stopped following the team of this place. The message takes it back, at the same place.
pub fn left(place: usize, known: TrackerTeam, window: &mut Window, cx: &mut App) {
    let said = format!("You stopped following {}", known.name);
    let back = go::Then::run(move |_, cx| change(|tracker| tracker.follow_team_at(place, known.clone()), cx));
    go::tell(said, Some(("Undo", back)), window, cx);
}

/// The user chose this team in the menu. The page that opened it changes the settings.
pub struct Followed(pub TrackerTeam);

/// The boards of the tracker, by their name.
pub struct TeamMenu {
    boards: Option<Result<Vec<TrackerBoard>, String>>,
    /// The side of the button where the menu opens.
    place: Place,
    /// The last line goes to the settings of the teams.
    leads: bool,
    search: Entity<InputState>,
    /// The line that the arrows chose.
    here: Option<usize>,
    _read: Task<()>,
    _typed: Subscription,
}

impl EventEmitter<Closed> for TeamMenu {}
impl EventEmitter<Followed> for TeamMenu {}

impl TeamMenu {
    pub fn new(place: Place, leads: bool, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let menu = cx.new(|cx| {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search teams"));
            let typed =
                cx.subscribe_in(&search, window, |this: &mut Self, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        this.here = None;
                        this.read(TYPING, cx);
                    }
                    InputEvent::PressEnter { .. } => this.enter(window, cx),
                    _ => {}
                });
            Self { boards: None, place, leads, search, here: None, _read: Task::ready(()), _typed: typed }
        });
        menu.update(cx, |menu, cx| {
            menu.read(Duration::ZERO, cx);
            menu.search.focus_handle(cx).focus(window, cx);
        });
        menu
    }

    /// The tracker searches the names, because it can have hundreds of boards.
    fn read(&mut self, after: Duration, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value().trim().to_string();
        self._read = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let Ok(asked) = this.update(cx, |_, cx| cx.ask(Query::Boards { text })) else { return };
            let boards = match asked.await {
                Ok(Reply::Boards(boards)) => Ok(boards),
                Ok(_) => return,
                Err(refusal) => Err(refusal.detail),
            };
            let _ = this.update(cx, |this, cx| {
                this.boards = Some(boards);
                cx.notify();
            });
        });
        cx.notify();
    }

    /// The boards that the user does not follow, without the ones of the last answer that the new words leave out.
    fn shown(&self, cx: &App) -> Vec<TrackerBoard> {
        let tracker = &cx.settings().tracker;
        if tracker.is_full() {
            return Vec::new();
        }
        let text = self.search.read(cx).value().to_lowercase();
        let has_words = |name: &str| text.split_whitespace().all(|word| name.to_lowercase().contains(word));
        let is_new = |board: &&TrackerBoard| !tracker.teams.iter().any(|team| team.id == board.id);
        let boards = self.boards.iter().flatten().flatten();
        boards.filter(is_new).filter(|board| has_words(&board.name)).take(BOARDS).cloned().collect()
    }

    fn follow(&self, board: &TrackerBoard, cx: &mut Context<Self>) {
        cx.emit(Followed(TrackerTeam { id: board.id, name: board.name.clone() }));
        cx.emit(Closed);
    }

    /// Enter takes the line of the arrows, or the first team that the words find.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let has_words = !self.search.read(cx).value().trim().is_empty();
        let Some(here) = self.here.or(has_words.then_some(0)) else { return };
        let boards = self.shown(cx);
        match boards.get(here) {
            Some(board) => self.follow(board, cx),
            None if self.leads && self.here == Some(boards.len()) => {
                cx.emit(Closed);
                window.dispatch_action(Box::new(go::Go(Target::Settings(Section::Tickets))), cx);
            }
            None => {}
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let by = match event.keystroke.key.as_str() {
            _ if event.keystroke.modifiers.modified() => return,
            "down" => 1,
            "up" => -1,
            _ => return,
        };
        let count = self.shown(cx).len() + usize::from(self.leads);
        let next = self.here.map_or(0, |here| here.saturating_add_signed(by)).min(count.saturating_sub(1));
        self.here = (count > 0).then_some(next);
        cx.stop_propagation();
        cx.notify();
    }

    fn note(&self, is_empty: bool, cx: &App) -> Option<String> {
        let has_words = !self.search.read(cx).value().trim().is_empty();
        match &self.boards {
            _ if cx.settings().tracker.is_full() => {
                Some(format!("You follow {} teams at most.", TrackerSettings::TEAMS))
            }
            None => Some("Reading Jira…".into()),
            Some(Err(why)) => Some(why.clone()),
            Some(Ok(_)) if !is_empty => None,
            Some(Ok(_)) if has_words => Some("No other team has this name.".into()),
            Some(Ok(_)) => Some("Jira has no other board.".into()),
        }
    }
}

impl Render for TeamMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let boards = self.shown(cx);
        let (note, end, here) = (self.note(boards.is_empty(), cx), boards.len(), self.here);
        let rows: Vec<_> = boards
            .into_iter()
            .enumerate()
            .map(|(index, board)| {
                let place = if board.has_sprints { board.place.clone() } else { "No sprints".into() };
                let name = board.name.clone();
                let follow = cx.listener(move |this, _: &ClickEvent, _, cx| this.follow(&board, cx));
                TeamPick::new(("board", index), name, place).selected(here == Some(index)).on_click(follow)
            })
            .collect();
        let field = Field::new(&self.search, "Search teams").icon(Icon::Search);
        let menu = pick_menu("Teams", field, rows, note, cx).capture_key_down(cx.listener(Self::key_down));
        let menu = match self.leads {
            true => {
                let open = cx.listener(|_, event: &ClickEvent, window, cx| {
                    cx.emit(Closed);
                    go::go(Target::Settings(Section::Tickets))(event, window, cx);
                });
                let settings = TeamPick::new("team-settings", "Teams and statuses", "Settings");
                menu.child(menu_end(settings.selected(here == Some(end)).on_click(open), cx))
            }
            false => menu,
        };
        let this = cx.weak_entity();
        floating(self.place, menu, move |_, cx| {
            let _ = this.update(cx, |_, cx| cx.emit(Closed));
        })
    }
}
