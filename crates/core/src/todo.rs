//! The todos of the user: one list for all the workspaces.

use crate::{Draft, Effect, missing, wrong_state};
use protocol::{limits::TODOS, *};

fn invalid(detail: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::Invalid, detail)
}

/// The words as the app keeps them. A title has one line.
fn clean(title: &str, text: &str) -> Result<(String, String), Refusal> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.trim().to_string();
    if title.is_empty() && text.is_empty() {
        return Err(invalid("a todo needs words"));
    }
    match too_long(&title, &text) {
        Some(reason) => Err(invalid(reason)),
        None => Ok((title, text)),
    }
}

impl Draft<'_> {
    fn todo(&self, id: &TodoId) -> Result<Todo, Refusal> {
        latest!(self, Todo, id, self.state.todos).ok_or_else(|| missing("todo", id))
    }

    pub(crate) fn todo_command(&mut self, command: TodoCommand) -> Result<(), Refusal> {
        match command {
            TodoCommand::Add(new) => self.add_todo(new)?,
            TodoCommand::Change { todo, title, text } => {
                let todo = self.todo(&todo)?;
                let (title, text) = clean(&title, &text)?;
                if (&title, &text) != (&todo.title, &todo.text) {
                    self.put(Change::Todo(Todo { title, text, ..todo }));
                }
            }
            TodoCommand::Move { todo, day } => {
                let todo = self.todo(&todo)?;
                if todo.day != day {
                    self.put(Change::Todo(Todo { day, day_set_at: self.now, ..todo }));
                }
            }
            TodoCommand::Done { todo, done } => {
                let todo = self.todo(&todo)?;
                if todo.is_open() == done {
                    self.put(Change::Todo(Todo { done_at: done.then_some(self.now), ..todo }));
                }
            }
            TodoCommand::Delete { todos } => {
                for todo in todos.into_iter().filter(|todo| self.state.todos.contains_key(todo)) {
                    self.put(Change::TodoGone(todo));
                }
            }
            TodoCommand::Restore { todos } => {
                let gone: Vec<Todo> =
                    todos.into_iter().filter(|todo| !self.state.todos.contains_key(&todo.id)).collect();
                self.room_for(gone.len())?;
                for todo in gone {
                    let (title, text) = clean(&todo.title, &todo.text)?;
                    self.put(Change::Todo(Todo { title, text, ..todo }));
                }
            }
            TodoCommand::Ask { todo, thread, turn } => self.ask_claude(&todo, thread, turn)?,
        }
        Ok(())
    }

    fn room_for(&self, more: usize) -> Result<(), Refusal> {
        match self.state.todos.len() + more > TODOS {
            true => Err(invalid(format!("the list has at most {TODOS} todos. Delete the done ones"))),
            false => Ok(()),
        }
    }

    fn add_todo(&mut self, new: NewTodo) -> Result<(), Refusal> {
        if self.state.todos.contains_key(&new.id) {
            return Ok(());
        }
        self.room_for(1)?;
        let (title, text) = clean(&new.title, &new.text)?;
        let order = self.state.todos.values().map(|todo| todo.order.saturating_add(1)).max().unwrap_or(0);
        self.put(Change::Todo(Todo {
            id: new.id,
            title,
            text,
            day: new.day,
            day_set_at: self.now,
            created_at: self.now,
            done_at: None,
            thread: None,
            order,
            told: None,
        }));
        Ok(())
    }

    /// The thread, its message and the link are one decision, so a refusal leaves nothing behind.
    fn ask_claude(&mut self, todo: &TodoId, thread: NewThread, turn: TurnId) -> Result<(), Refusal> {
        let todo = self.todo(todo)?;
        let id = thread.id.clone();
        match &todo.thread {
            Some(known) if *known == id => return Ok(()),
            Some(known) if self.thread(known).is_ok() => return Err(wrong_state("this todo has a thread already")),
            _ => {}
        }
        self.create_thread(thread)?;
        let text = todo.message();
        self.send(Outgoing { thread: id.clone(), turn, text, attachments: Vec::new(), when: SendWhen::Now })?;
        self.put(Change::Todo(Todo { thread: Some(id), ..todo }));
        Ok(())
    }

    /// One reminder a day, for the todos that had this day before `at`. A todo that the user adds for today during the day
    /// needs none.
    pub(crate) fn remind(&mut self, day: Day, at: Timestamp) {
        if !self.state.settings.notify.todos {
            return;
        }
        let waits = |todo: &&Todo| todo.is_open() && todo.day == Some(day) && todo.told != Some(day);
        let todos: Vec<Todo> =
            self.state.todos.values().filter(waits).filter(|todo| todo.day_set_at < at).cloned().collect();
        if todos.is_empty() {
            return;
        }
        self.run(Effect::NotifyTodos { todos: todos.iter().map(|todo| todo.id.clone()).collect() });
        for todo in todos {
            self.put(Change::Todo(Todo { told: Some(day), ..todo }));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Context, Effect, Fact, Input, Outcome, State, decide};
    use protocol::{
        fixtures::{repo, todo},
        limits::{TODO_TITLE, TODOS},
        *,
    };

    struct Play(State, i64);

    impl Play {
        fn new() -> Self {
            let mut state = State::default();
            state.apply(&Change::Workspace(Workspace {
                id: "ws".into(),
                name: "Work".into(),
                repos: vec!["repo".into()],
                opened_at: Timestamp(0),
                look: WorkspaceLook::default(),
            }));
            state.apply(&Change::Repo(repo("repo", "/code/repo")));
            Self(state, 1_000)
        }

        fn input(&mut self, input: Input) -> Result<Outcome, Refusal> {
            self.1 += 1;
            let mut ids = IdGen::sequence();
            let outcome = decide(&self.0, input, &mut Context { now: Timestamp(self.1), ids: &mut ids })?;
            outcome.changes.iter().for_each(|change| self.0.apply(change));
            Ok(outcome)
        }

        fn send(&mut self, command: TodoCommand) -> Result<Outcome, Refusal> {
            self.input(Input::Command(Command::Todo(command)))
        }

        fn add(&mut self, id: &str, title: &str, day: Option<Day>) {
            let new = NewTodo { id: id.into(), title: title.into(), text: String::new(), day };
            self.send(TodoCommand::Add(new)).unwrap();
        }

        fn todo(&self, id: &str) -> &Todo {
            &self.0.todos[&TodoId::from(id)]
        }

        fn morning(&mut self, day: Day, at: i64) -> Vec<Effect> {
            self.input(Input::Fact(Fact::Morning { day, at: Timestamp(at) })).unwrap().effects
        }
    }

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    fn new_thread(id: &str) -> NewThread {
        let workspace = "ws".into();
        NewThread { id: id.into(), workspace, subjects: Vec::new(), mode: Mode::Auto, model: None, effort: None }
    }

    #[test]
    fn a_todo_goes_at_the_end_one_time() {
        let mut play = Play::new();
        play.add("a", "  Call \n the bank ", None);
        play.add("b", "Write", Some(day("2026-12-17")));
        play.add("a", "Another title", None);
        assert_eq!((play.todo("a").title.as_str(), play.todo("a").order), ("Call the bank", 0));
        assert_eq!((play.todo("b").order, play.todo("b").day), (1, Some(day("2026-12-17"))));
    }

    #[test]
    fn a_todo_without_words_or_with_too_many_is_refused() {
        let mut play = Play::new();
        play.add("a", "Call", None);
        let mut change =
            |title: &str| play.send(TodoCommand::Change { todo: "a".into(), title: title.into(), text: " ".into() });
        assert_eq!(change(" ").unwrap_err().code, RefusalCode::Invalid);
        assert_eq!(change(&"a".repeat(TODO_TITLE + 1)).unwrap_err().code, RefusalCode::Invalid);
        assert_eq!(change("Call Ada").unwrap().changes.len(), 1);
        assert!(change("Call Ada").unwrap().changes.is_empty(), "nothing to write");
        let gone = play.send(TodoCommand::Done { todo: "x".into(), done: true });
        assert_eq!(gone.unwrap_err().code, RefusalCode::NotFound);
    }

    #[test]
    fn the_list_has_a_limit() {
        let mut play = Play::new();
        for at in 0..TODOS {
            play.0.apply(&Change::Todo(todo(&format!("t{at}"))));
        }
        let new = NewTodo { id: "more".into(), title: "More".into(), text: String::new(), day: None };
        assert_eq!(play.send(TodoCommand::Add(new)).unwrap_err().code, RefusalCode::Invalid);
        assert!(play.send(TodoCommand::Restore { todos: vec![todo("more")] }).is_err());
        assert!(play.send(TodoCommand::Restore { todos: vec![todo("t1")] }).unwrap().changes.is_empty());
    }

    #[test]
    fn done_comes_back_and_keeps_its_first_time() {
        let mut play = Play::new();
        play.add("a", "Call", None);
        let done = |done| TodoCommand::Done { todo: "a".into(), done };
        play.send(done(true)).unwrap();
        let at = play.todo("a").done_at;
        assert!(at.is_some());
        assert!(play.send(done(true)).unwrap().changes.is_empty());
        assert_eq!(play.todo("a").done_at, at);
        play.send(done(false)).unwrap();
        assert!(play.todo("a").is_open());
    }

    #[test]
    fn an_undo_puts_back_what_the_delete_took() {
        let mut play = Play::new();
        play.add("a", "Call", Some(day("2026-12-17")));
        play.add("b", "Write", None);
        let before: Vec<Todo> = play.0.todos.values().cloned().collect();
        let all = || vec!["a".into(), "b".into(), "x".into()];
        play.send(TodoCommand::Delete { todos: all() }).unwrap();
        assert!(play.0.todos.is_empty());
        assert!(play.send(TodoCommand::Delete { todos: all() }).unwrap().changes.is_empty(), "a second click");
        play.send(TodoCommand::Restore { todos: before.clone() }).unwrap();
        assert_eq!(play.0.todos.values().cloned().collect::<Vec<_>>(), before);
        play.send(TodoCommand::Change { todo: "a".into(), title: "Call Ada".into(), text: String::new() }).unwrap();
        play.send(TodoCommand::Restore { todos: before }).unwrap();
        assert_eq!(play.todo("a").title, "Call Ada", "a second undo loses no work");
    }

    #[test]
    fn claude_gets_the_words_in_a_thread_that_the_todo_knows() {
        let mut play = Play::new();
        play.add("a", "Call", None);
        play.send(TodoCommand::Change { todo: "a".into(), title: "Call".into(), text: "The bank".into() }).unwrap();
        let ask = |thread: &str| TodoCommand::Ask { todo: "a".into(), thread: new_thread(thread), turn: thread.into() };
        let outcome = play.send(ask("one")).unwrap();
        let prompt = Effect::Prompt { thread: "one".into(), turn: "one".into() };
        assert_eq!(outcome.effects.last(), Some(&prompt));
        assert_eq!(play.0.turns[&TurnId::from("one")].text, "Call\n\nThe bank");
        assert_eq!(play.todo("a").thread, Some("one".into()));
        assert!(play.send(ask("one")).unwrap().changes.is_empty(), "a second send");
        assert_eq!(play.send(ask("two")).unwrap_err().code, RefusalCode::WrongState);
        assert!(!play.0.threads.contains_key(&ThreadId::from("two")), "a refusal leaves no thread");
        play.0.apply(&Change::ThreadGone("one".into()));
        play.send(ask("two")).unwrap();
        assert_eq!(play.todo("a").thread, Some("two".into()), "a deleted thread leaves room for another");
    }

    #[test]
    fn a_todo_of_the_day_is_told_one_time() {
        let (mut play, today) = (Play::new(), day("2026-12-17"));
        play.add("a", "Call", Some(today));
        play.add("done", "Write", Some(today));
        play.add("tomorrow", "Read", Some(today.plus(1)));
        play.add("late", "Send", Some(today.plus(-1)));
        play.add("none", "Think", None);
        play.send(TodoCommand::Done { todo: "done".into(), done: true }).unwrap();
        let nine = play.1 + 1;
        play.add("after", "Print", Some(today));
        assert_eq!(play.morning(today, nine), [Effect::NotifyTodos { todos: vec!["a".into()] }]);
        assert!(play.morning(today, nine).is_empty(), "the next minute");
        assert_eq!(play.morning(today.plus(1), nine + 100), [Effect::NotifyTodos { todos: vec!["tomorrow".into()] }]);
    }

    #[test]
    fn a_todo_that_moves_to_another_day_is_told_again() {
        let (mut play, today) = (Play::new(), day("2026-12-17"));
        play.add("a", "Call", Some(today));
        assert_eq!(play.morning(today, 9_000).len(), 1);
        play.send(TodoCommand::Move { todo: "a".into(), day: Some(today.plus(1)) }).unwrap();
        assert!(play.morning(today, 9_000).is_empty());
        assert_eq!(play.morning(today.plus(1), 9_000).len(), 1);
    }

    #[test]
    fn the_switch_of_the_settings_stops_the_reminder() {
        let (mut play, today) = (Play::new(), day("2026-12-17"));
        play.0.settings.notify.todos = false;
        play.add("a", "Call", Some(today));
        assert!(play.morning(today, 9_000).is_empty());
        assert_eq!(play.todo("a").told, None);
    }
}
