//! What the user wants to do: one list for all the workspaces, by day. A box at the top writes a new todo, and a todo
//! opens at its place in the list.

mod calendar;
mod draw;
mod edit;
mod say;

pub use say::{counts, day as day_name, today};

use crate::{
    client::{Ask as _, News},
    go::{self, Target, Then},
    lines::Moved,
    words,
};
use calendar::Calendar;
use edit::Edit;
use gpui_kit::component::input::{InputEvent, MoveDown, TextareaState};
use protocol::{
    Command, Day, NewTodo, ThreadId, Todo, TodoCommand, TodoGroup, TodoId, WorkspaceId, Written, replica::Touch,
    todo_groups, too_long, written,
};
use std::{collections::HashMap, time::Duration};
use ui::prelude::*;

/// A done todo stays at its place for this time, so the user sees its box fill.
const LEAVES: Duration = Duration::from_secs(2);
/// The list has drawn a new row after this time, so it knows where the row is.
const DRAWN: Duration = Duration::from_millis(50);
/// The page looks for a new day at this pace.
const MINUTE: Duration = Duration::from_secs(60);
/// The lines of the box of a new todo.
const ROWS: (usize, usize) = (1, 8);

#[derive(Debug, Clone, PartialEq)]
enum Line {
    Head,
    Group {
        group: TodoGroup,
        count: usize,
    },
    Row(Box<Shown>),
    /// The name of the done todos. Their rows come after it when the user asks for them.
    Done {
        count: usize,
    },
    Nothing,
    End,
}

/// What a row shows, ready to draw.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    id: TodoId,
    title: SharedString,
    text: SharedString,
    day: SharedString,
    due: bool,
    done: bool,
    /// The conversation of Claude about it, if the user did not delete it.
    thread: Option<ThreadId>,
}

pub struct TodoPage {
    /// Where Claude starts a conversation.
    workspace: Option<WorkspaceId>,
    write: Entity<TextareaState>,
    /// The day that the words of the new todo say.
    said: Option<Day>,
    /// The day that the user took, which wins over the words. `Some(None)` is no day.
    chosen: Option<Option<Day>>,
    calendar: Option<Calendar>,
    edit: Option<Edit>,
    /// The done todos that did not leave their place yet.
    leaving: HashMap<TodoId, Task<()>>,
    asking: Option<TodoId>,
    /// The page is on the screen.
    shown: bool,
    show_done: bool,
    picked: Option<TodoId>,
    today: Day,
    lines: Vec<Line>,
    list: ListState,
    focus: FocusHandle,
    /// The list keeps the box on the page while the user writes in it, also when it is out of view.
    head: FocusHandle,
    _heard: [Subscription; 2],
    _clock: Task<()>,
}

impl TodoPage {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let write = cx.new(|cx| {
                let hint = "New todo, for example “Order the new chairs on Monday”";
                TextareaState::new(window, cx).auto_grow(ROWS.0, ROWS.1).submit_on_enter(true).placeholder(hint)
            });
            let heard = [
                cx.subscribe_in(&cx.client(), window, |this: &mut Self, _, news: &News, window, cx| {
                    if matches!(news, News::Loaded | News::Touch(Touch::Todo | Touch::Shell)) {
                        this.lay(cx);
                        this.follow_words(window, cx);
                    }
                }),
                cx.subscribe_in(&write, window, |this: &mut Self, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { shift: false, .. } => this.add(window, cx),
                    InputEvent::Change => {
                        // “Without a date” is about the words that the box had.
                        if this.chosen == Some(None) && this.write.read(cx).value().trim().is_empty() {
                            this.chosen = None;
                        }
                        this.read_words(cx);
                    }
                    InputEvent::Focus | InputEvent::Blur => cx.notify(),
                    InputEvent::PressEnter { .. } => {}
                }),
            ];
            cx.on_release(|this, cx| this.save(cx)).detach();
            let mut this = Self {
                workspace: None,
                write,
                said: None,
                chosen: None,
                calendar: None,
                edit: None,
                leaving: HashMap::new(),
                asking: None,
                shown: false,
                show_done: false,
                picked: None,
                today: today(cx),
                lines: Vec::new(),
                list: ListState::new(0, ListAlignment::Top, px(200.)),
                focus: cx.focus_handle(),
                head: cx.focus_handle(),
                _heard: heard,
                _clock: cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(MINUTE).await;
                        if this.update(cx, Self::see_day).is_err() {
                            return;
                        }
                    }
                }),
            };
            this.lay(cx);
            this
        })
    }

    /// The page comes on the screen. The keyboard goes to the todo that opens with the page, or to the box. When the way
    /// back leads to a place far from the box, the list keeps its place and gets the keyboard.
    pub fn arrive(&mut self, workspace: Option<WorkspaceId>, window: &mut Window, cx: &mut Context<Self>) {
        (self.workspace, self.shown) = (workspace, true);
        self.see_day(cx);
        cx.defer_in(window, |this, window, cx| match &this.edit {
            Some(edit) if this.shown => edit.take_keys(window, cx),
            None if this.shown && this.list.logical_scroll_top().item_ix == 0 => {
                this.write.focus_handle(cx).focus(window, cx);
            }
            _ => {}
        });
        cx.notify();
    }

    /// The user asks for the page, not for one todo: the box is there to write.
    pub fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close(window, cx) {
            self.list.scroll_to(ListOffset::default());
            cx.notify();
        }
    }

    /// Another page takes the place of this one.
    pub fn rest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.shown) {
            self.close(window, cx);
            self.calendar = None;
        }
    }

    /// Opens one todo of the list.
    pub fn select(&mut self, id: &TodoId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(todo) = cx.replica().todos.get(id) else { return };
        self.show_done |= !todo.is_open();
        self.lay(cx);
        self.reveal(id);
        self.open(id, window, cx);
    }

    fn see_day(&mut self, cx: &mut Context<Self>) {
        let today = today(cx);
        if self.today != today {
            self.today = today;
            self.read_words(cx);
            self.lay(cx);
        }
    }

    fn read_words(&mut self, cx: &mut Context<Self>) {
        self.said = written(&self.write.read(cx).value(), self.today, None).day;
        cx.notify();
    }

    /// The day of the new todo.
    fn day(&self) -> Option<Day> {
        self.chosen.unwrap_or(self.said)
    }

    fn stays(&self, id: &TodoId) -> bool {
        self.leaving.contains_key(id) || self.edit.as_ref().is_some_and(|edit| edit.id == *id && edit.before.is_open())
    }

    fn lay(&mut self, cx: &mut Context<Self>) {
        let _span = tracing::debug_span!("todo.rows").entered();
        let replica = cx.replica();
        if let Some(gone) = self.edit.as_ref().map(|edit| edit.id.clone())
            && !replica.todos.contains_key(&gone)
        {
            self.edit = None;
            self.calendar = self.calendar.take().filter(|calendar| !calendar.is_of(&gone));
        }
        let mut waits = false;
        let mut lines = vec![Line::Head];
        for (group, todos) in todo_groups(replica.todos.values(), self.today, |id| self.stays(id)) {
            if group == TodoGroup::Done {
                lines.push(Line::Done { count: todos.len() });
                if !self.show_done {
                    continue;
                }
            } else {
                waits = true;
                lines.push(Line::Group { group, count: todos.iter().filter(|todo| todo.is_open()).count() });
            }
            lines.extend(todos.into_iter().map(|todo| Line::Row(Box::new(self.shown(todo, cx)))));
        }
        if !waits && cx.client().read(cx).is_loaded() {
            lines.insert(1, Line::Nothing);
        }
        lines.push(Line::End);
        self.set_lines(lines);
        cx.notify();
    }

    fn shown(&self, todo: &Todo, cx: &App) -> Shown {
        let (title, text) = say::short(todo);
        let day = todo.day.map(|day| match todo.is_open() || self.stays(&todo.id) {
            true => say::day(day, self.today),
            false => say::date(day, self.today),
        });
        Shown {
            id: todo.id.clone(),
            title,
            text,
            day: day.unwrap_or_default().into(),
            due: todo.is_due(self.today),
            done: !todo.is_open(),
            thread: todo.thread.clone().filter(|thread| cx.replica().threads.contains_key(thread)),
        }
    }

    /// Changes only the lines that are not the same, so the others keep their height and the page does not move.
    fn set_lines(&mut self, lines: Vec<Line>) {
        let place = self.picked.as_ref().and_then(|picked| self.rows().position(|row| row.id == *picked));
        let moved = Moved::between(&self.list, &self.lines, &lines);
        self.lines = lines;
        if let Some(moved) = moved {
            let handles: Vec<_> = moved.new.clone().map(|line| self.handle(line)).collect();
            self.list.splice_focusable(moved.old.clone(), handles);
            moved.keep_place(&self.list);
        }
        // The selection goes to the row that takes the place of the one that left.
        if let Some(place) = place
            && !self.rows().any(|row| Some(&row.id) == self.picked.as_ref())
        {
            self.picked = self.nearest(place);
        }
    }

    fn rows(&self) -> impl Iterator<Item = &Shown> {
        self.lines.iter().filter_map(|line| match line {
            Line::Row(row) => Some(&**row),
            _ => None,
        })
    }

    /// The todo at this place of the list, or the last one.
    fn nearest(&self, place: usize) -> Option<TodoId> {
        self.rows().take(place + 1).last().map(|row| row.id.clone())
    }

    fn line_of(&self, id: &TodoId) -> Option<usize> {
        self.lines.iter().position(|line| matches!(line, Line::Row(row) if row.id == *id))
    }

    /// What can have the keyboard in a line.
    fn handle(&self, line: usize) -> Option<FocusHandle> {
        match self.lines.get(line)? {
            Line::Head => Some(self.head.clone()),
            Line::Row(row) => self.edit.as_ref().filter(|edit| edit.id == row.id).map(|edit| edit.focus.clone()),
            _ => None,
        }
    }

    /// The row opened or closed, so its height and its focus are not the same.
    fn measure(&mut self, id: &TodoId) {
        let Some(line) = self.line_of(id) else { return };
        let top = self.list.logical_scroll_top();
        self.list.splice_focusable(line..line + 1, [self.handle(line)]);
        if top.item_ix == line {
            self.list.scroll_to(top);
        }
    }

    fn reveal(&self, id: &TodoId) {
        let Some(line) = self.line_of(id) else { return };
        if line <= 2 {
            // The head of the page comes back with the first row.
            self.list.scroll_to_reveal_item(0);
        } else if line > self.list.logical_scroll_top().item_ix && self.list.bounds_for_item(line).is_none() {
            // The list does not know the height of the rows before a far one, so it cannot reveal it.
            self.list.scroll_to(ListOffset { item_ix: line - 2, offset_in_item: px(0.) });
        } else {
            self.list.scroll_to_reveal_item(line);
        }
    }

    /// What opens in a line can end under the page. The page then moves to show all of it, or its start.
    fn show_whole(&self, of: Option<TodoId>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DRAWN).await;
            let _ = this.update(cx, |this, cx| {
                let line = of.map_or(Some(0), |id| this.line_of(&id));
                let Some((line, bounds)) = line.and_then(|line| Some((line, this.list.bounds_for_item(line)?))) else {
                    return;
                };
                let page = this.list.viewport_bounds();
                if bounds.size.height > page.size.height {
                    this.list.scroll_to(ListOffset { item_ix: line, offset_in_item: px(0.) });
                } else if bounds.bottom() > page.bottom() {
                    this.list.scroll_to_reveal_item(line);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.write.read(cx).value();
        let Written { title, text, day } = written(&words, self.today, self.chosen);
        if title.is_empty() && text.is_empty() {
            return;
        }
        if let Some(reason) = too_long(&title, &text) {
            return go::tell(words::sentence(&reason), None, window, cx);
        }
        let id = TodoId::new();
        let done = cx.command_result(Command::Todo(TodoCommand::Add(NewTodo { id: id.clone(), title, text, day })));
        let chosen = self.chosen.take();
        self.write.update(cx, |write, cx| write.set_value("", window, cx));
        self.said = None;
        if self.has_calendar(&None) {
            self.close_calendar(window, cx);
        }
        cx.spawn_in(window, async move |this, cx| {
            let is_done = done.await.is_ok();
            let _ = this.update_in(cx, |this, window, cx| {
                if is_done {
                    return this.added(id, window, cx);
                }
                // The words come back before the ones that the user wrote since.
                let since = this.write.read(cx).value();
                let words = if since.is_empty() { words.to_string() } else { format!("{words}\n{since}") };
                write_text(&this.write, words, window, cx);
                this.chosen = this.chosen.or(chosen);
                this.read_words(cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// The box keeps its place while the user writes one todo after the other, so a todo that lands out of view is told.
    fn added(&mut self, id: TodoId, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(DRAWN).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(line) = this.line_of(&id).filter(|_| this.shown) else { return };
                let page = this.list.viewport_bounds();
                let row = this.list.bounds_for_item(line);
                if !row.is_some_and(|row| row.top() >= page.top() && row.bottom() <= page.bottom()) {
                    let show = Then::Go(Target::Todo(Some(id)));
                    go::tell("Todo added", Some(("Show", show)), window, cx);
                }
            });
        })
        .detach();
    }

    /// Done, or to do again.
    fn tick(&mut self, id: &TodoId, window: &mut Window, cx: &mut Context<Self>) {
        let has_words = self.edit.as_ref().filter(|edit| edit.id == *id).is_none_or(|edit| edit.has_words(cx));
        if self.is_open(id) && !self.close(window, cx) || !has_words {
            return;
        }
        let Some(done) = cx.replica().todos.get(id).map(Todo::is_open) else { return };
        let command = |done: bool| Command::Todo(TodoCommand::Done { todo: id.clone(), done });
        if done {
            let gone = id.clone();
            let leaves = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LEAVES).await;
                let _ = this.update(cx, |this, cx| {
                    this.leaving.remove(&gone);
                    this.lay(cx);
                });
            });
            self.leaving.insert(id.clone(), leaves);
            let (id, undo) = (id.clone(), Then::send(command(false)));
            let answer = cx.command_result(command(true));
            cx.spawn_in(window, async move |this, cx| {
                let is_done = answer.await.is_ok();
                let _ = this.update_in(cx, |this, window, cx| {
                    if is_done {
                        return go::tell("Todo done", Some(("Undo", undo)), window, cx);
                    }
                    this.leaving.remove(&id);
                    this.lay(cx);
                });
            })
            .detach();
        } else {
            self.leaving.remove(id);
            cx.command(command(false));
        }
    }

    fn clear_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.close(window, cx) {
            return;
        }
        let done = cx.replica().todos.values().filter(|todo| !todo.is_open() && !self.stays(&todo.id));
        let done = done.cloned().collect();
        self.focus.focus(window, cx);
        self.delete(done, "Done todos deleted", window, cx);
    }

    /// Down in an empty box goes to the first todo. The box uses this key before the page hears it.
    fn leave_box(&mut self, _: &MoveDown, window: &mut Window, cx: &mut Context<Self>) {
        let is_empty = self.write.read(cx).value().is_empty();
        if is_empty && self.write.focus_handle(cx).is_focused(window) && self.rows().next().is_some() {
            self.picked = None;
            self.step(1, window, cx);
            cx.stop_propagation();
        }
    }

    fn is_writing(&self, window: &Window, cx: &App) -> bool {
        let edit = self.edit.as_ref();
        let fields = edit.map(|edit| [edit.title.area.focus_handle(cx), edit.text.area.focus_handle(cx)]);
        fields.into_iter().flatten().chain([self.write.focus_handle(cx)]).any(|field| field.is_focused(window))
    }

    /// The arrows move in the list, Enter opens a todo, Space ticks it and Delete deletes it.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if event.keystroke.modifiers.modified() {
            return;
        }
        if self.calendar_key(key, window, cx) {
            return cx.stop_propagation();
        }
        if key == "escape" && self.edit.is_some() {
            self.close(window, cx);
            return cx.stop_propagation();
        }
        if self.is_writing(window, cx) {
            return;
        }
        let on_page = self.focus.is_focused(window) || self.head.is_focused(window);
        match (key, self.picked.clone().filter(|_| on_page)) {
            ("down", _) => self.step(1, window, cx),
            ("up", _) => self.step(-1, window, cx),
            ("enter", Some(id)) => self.open(&id, window, cx),
            ("space", Some(id)) => self.tick(&id, window, cx),
            ("delete" | "backspace", Some(id)) => self.remove(&id, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Up from the first todo goes back to the box.
    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.close(window, cx) {
            return;
        }
        let here = self.picked.as_ref().and_then(|picked| self.rows().position(|row| row.id == *picked));
        let next = here.map_or(Some(0), |here| here.checked_add_signed(by));
        let Some(next) = next.filter(|_| self.rows().next().is_some()) else {
            self.picked = None;
            self.list.scroll_to_reveal_item(0);
            self.write.focus_handle(cx).focus(window, cx);
            return cx.notify();
        };
        self.picked = self.nearest(next);
        self.focus.focus(window, cx);
        if let Some(picked) = &self.picked {
            self.reveal(picked);
        }
        cx.notify();
    }
}

impl Focusable for TodoPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TodoPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.todo").entered();
        let item = cx.processor(|this: &mut Self, index: usize, window, cx| this.line(index, window, cx));
        board_page("todo", "Todo", &self.focus, list(self.list.clone(), item).size_full())
            .capture_key_down(cx.listener(Self::key_down))
            .capture_action(cx.listener(Self::leave_box))
    }
}
