//! The todo that the user opened: its fields, what they save and what closes them.

use super::TodoPage;
use crate::{
    client::Ask as _,
    go::{self, Then},
};
use gpui_kit::component::input::{InputEvent, TextareaState};
use protocol::{Command, NewThread, Subject, ThreadId, Todo, TodoCommand, TodoId, TurnId, too_long};
use std::time::Duration;
use ui::prelude::*;

/// The words leave for the engine when the user stops typing for this time.
const SAVE: Duration = Duration::from_millis(500);
const ROWS: (usize, usize) = (1, 8);

/// A field of the open todo.
pub(super) struct Words {
    pub area: Entity<TextareaState>,
    /// What the engine has or gets from this field, the last one at the end.
    sent: Vec<String>,
}

impl Words {
    fn new(area: Entity<TextareaState>, words: &str) -> Self {
        Self { area, sent: vec![words.trim().into()] }
    }

    fn now(&self, cx: &App) -> String {
        self.area.read(cx).value().trim().to_string()
    }

    fn is_changed(&self, cx: &App) -> bool {
        self.sent.last() != Some(&self.now(cx))
    }

    /// What the engine must keep. Another window can write in a field that the user did not change here.
    fn send(&mut self, known: &str, cx: &App) -> String {
        if !self.is_changed(cx) {
            return known.into();
        }
        let now = self.now(cx);
        self.sent.push(now.clone());
        now
    }

    /// Shows what another window wrote, if the user did not change the field here.
    fn follow(&mut self, known: &str, window: &mut Window, cx: &mut App) {
        let known = known.trim();
        let is_last = self.sent.last().is_some_and(|last| last == known);
        // An answer to an older save can come after the next one.
        if !is_last && (self.is_changed(cx) || self.sent.iter().any(|sent| sent == known)) {
            return;
        }
        self.sent = vec![known.into()];
        if !is_last {
            write_text(&self.area, known.to_string(), window, cx);
        }
    }
}

pub(super) struct Edit {
    pub id: TodoId,
    /// The todo as the user opened it.
    pub before: Todo,
    pub title: Words,
    pub text: Words,
    pub focus: FocusHandle,
    typed: bool,
    save: Task<()>,
    _heard: [Subscription; 2],
}

impl Edit {
    fn words(&self, cx: &App) -> (String, String) {
        (self.title.now(cx), self.text.now(cx))
    }

    pub fn has_words(&self, cx: &App) -> bool {
        let (title, text) = self.words(cx);
        !(title.is_empty() && text.is_empty())
    }

    /// The title takes the keyboard, or the text of a todo that has no title.
    pub fn take_keys(&self, window: &mut Window, cx: &mut App) {
        let (title, text) = self.words(cx);
        let field = if title.is_empty() && !text.is_empty() { &self.text } else { &self.title };
        field.area.focus_handle(cx).focus(window, cx);
    }
}

impl TodoPage {
    pub(super) fn is_open(&self, id: &TodoId) -> bool {
        self.edit.as_ref().is_some_and(|edit| edit.id == *id)
    }

    pub(super) fn open(&mut self, id: &TodoId, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open(id) || !self.close(window, cx) {
            return;
        }
        let Some(before) = cx.replica().todos.get(id).cloned() else { return };
        let title = cx.new(|cx| {
            TextareaState::new(window, cx).auto_grow(ROWS.0, ROWS.1).submit_on_enter(true).placeholder("Title")
        });
        write_text(&title, before.title.clone(), window, cx);
        let text = cx.new(|cx| TextareaState::new(window, cx).auto_grow(ROWS.0, ROWS.1).placeholder("Description"));
        write_text(&text, before.text.clone(), window, cx);
        let heard = [
            cx.subscribe_in(&title, window, |this: &mut Self, _, event, window, cx| match event {
                InputEvent::PressEnter { shift: false, .. } => {
                    this.close(window, cx);
                }
                event => {
                    this.keep_one_line(window, cx);
                    this.hear_field(event, window, cx);
                }
            }),
            cx.subscribe_in(&text, window, |this: &mut Self, _, event, window, cx| match event {
                InputEvent::PressEnter { secondary: true, .. } => {
                    this.close(window, cx);
                }
                event => this.hear_field(event, window, cx),
            }),
        ];
        let focus = cx.focus_handle();
        let save = Task::ready(());
        let (title, text) = (Words::new(title, &before.title), Words::new(text, &before.text));
        let edit = Edit { id: id.clone(), before, title, text, focus, typed: false, save, _heard: heard };
        edit.take_keys(window, cx);
        self.calendar = None;
        self.picked = Some(id.clone());
        self.edit = Some(edit);
        self.measure(id);
        self.show_whole(Some(id.clone()), cx);
        cx.notify();
    }

    /// A title has one line. The other lines that the user writes or pastes in it start the description.
    fn keep_one_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &self.edit else { return };
        let title = edit.title.area.read(cx).value();
        let Some((first, rest)) = title.split_once('\n') else { return };
        let text = edit.text.area.read(cx).value();
        let gap = if rest.is_empty() || text.is_empty() { "" } else { "\n" };
        write_text(&edit.title.area, first.trim_end().to_string(), window, cx);
        write_text_at(&edit.text.area, format!("{rest}{gap}{text}"), rest.len(), window, cx);
        edit.text.area.focus_handle(cx).focus(window, cx);
    }

    /// The fields that the user did not change show what another window wrote.
    pub(super) fn follow_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &mut self.edit else { return };
        let Some(known) = cx.replica().todos.get(&edit.id) else { return };
        let (title, text) = (known.title.clone(), known.text.clone());
        edit.title.follow(&title, window, cx);
        edit.text.follow(&text, window, cx);
    }

    fn hear_field(&mut self, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                let Some(edit) = &mut self.edit else { return };
                edit.typed = true;
                edit.save = cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(SAVE).await;
                    let _ = this.update(cx, |this, cx| this.save(cx));
                });
                cx.notify();
            }
            InputEvent::Blur => self.save(cx),
            _ => {}
        }
    }

    /// Sends the words that the engine does not have. A todo without words is not saved: its close deletes it.
    pub(super) fn save(&mut self, cx: &mut App) {
        let Some(edit) = self.edit.as_mut().filter(|edit| edit.typed) else { return };
        let (title, text) = edit.words(cx);
        if title.is_empty() && text.is_empty() || too_long(&title, &text).is_some() {
            return;
        }
        edit.typed = false;
        let Some(known) = cx.replica().todos.get(&edit.id) else { return };
        let (title, text) = (edit.title.send(&known.title, cx), edit.text.send(&known.text, cx));
        if (&known.title, &known.text) != (&title, &text) {
            let todo = edit.id.clone();
            cx.command(Command::Todo(TodoCommand::Change { todo, title, text }));
        }
    }

    /// `false` if the todo stays open, because the app cannot keep its words.
    pub(super) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(edit) = &self.edit else { return true };
        let (title, text) = edit.words(cx);
        if let Some(reason) = too_long(&title, &text) {
            go::tell(crate::words::sentence(&reason), None, window, cx);
            return false;
        }
        let had_keys = edit.focus.contains_focused(window, cx);
        self.save(cx);
        if !self.has_calendar(&None) {
            self.calendar = None;
        }
        let Some(edit) = self.edit.take() else { return true };
        if had_keys {
            self.focus.focus(window, cx);
        }
        let known = cx.replica().todos.get(&edit.id).cloned();
        if let Some(known) = known.filter(|_| title.is_empty() && text.is_empty()) {
            let Todo { title, text, .. } = edit.before;
            self.delete(vec![Todo { title, text, ..known }], "Todo deleted", window, cx);
        }
        self.measure(&edit.id);
        self.lay(cx);
        true
    }

    /// The undo gives back the words of `todos`. It shows when the engine has deleted them.
    pub(super) fn delete(&mut self, todos: Vec<Todo>, said: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if todos.is_empty() {
            return;
        }
        let gone = todos.iter().map(|todo| todo.id.clone()).collect();
        let undo = Then::send(Command::Todo(TodoCommand::Restore { todos }));
        let answer = cx.command_result(Command::Todo(TodoCommand::Delete { todos: gone }));
        cx.spawn_in(window, async move |_, cx| {
            if answer.await.is_ok() {
                let _ = cx.update(|window, cx| go::tell(said, Some(("Undo", undo)), window, cx));
            }
        })
        .detach();
    }

    /// Deletes one todo with the words that its fields have.
    pub(super) fn remove(&mut self, id: &TodoId, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.edit.as_ref().filter(|edit| edit.id == *id).map(|edit| edit.words(cx));
        let words = words.filter(|(title, text)| !(title.is_empty() && text.is_empty()));
        let Some(known) = cx.replica().todos.get(id).cloned() else { return };
        let todo = match words.filter(|(title, text)| too_long(title, text).is_none()) {
            Some((title, text)) => Todo { title, text, ..known },
            None => known,
        };
        if self.is_open(id) {
            self.edit = None;
            self.calendar = None;
            self.focus.focus(window, cx);
        }
        self.delete(vec![todo], "Todo deleted", window, cx);
        self.lay(cx);
    }

    /// Claude gets the words of the todo in a new thread. The page follows it only if the user is still here.
    pub(super) fn ask(&mut self, id: &TodoId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone().filter(|_| self.asking.is_none()) else { return };
        if let Some(edit) = self.edit.as_ref().filter(|edit| edit.id == *id) {
            let (title, text) = edit.words(cx);
            if !edit.has_words(cx) || too_long(&title, &text).is_some() {
                self.close(window, cx);
                return;
            }
        }
        self.save(cx);
        let subjects = cx.replica().last_place(&workspace).into_iter().map(|repo| Subject::Repo { repo }).collect();
        let mode = cx.settings().claude.mode;
        let thread = NewThread { id: ThreadId::new(), workspace, subjects, mode, model: None, effort: None };
        let target = go::Target::Thread(thread.id.clone());
        let ask = TodoCommand::Ask { todo: id.clone(), thread, turn: TurnId::new() };
        let done = cx.command_result(Command::Todo(ask));
        self.asking = Some(id.clone());
        cx.spawn_in(window, async move |this, cx| {
            let is_done = done.await.is_ok();
            let _ = this.update_in(cx, |this, window, cx| {
                this.asking = None;
                if is_done && this.shown {
                    window.dispatch_action(Box::new(go::Go(target)), cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
