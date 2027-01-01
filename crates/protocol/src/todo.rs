use crate::{
    limits::{TODO_LINE, TODO_TEXT, TODO_TITLE},
    replica::Replica,
    *,
};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;

/// A thing that the user wants to do. All the workspaces have the same list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Todo {
    pub id: TodoId,
    /// Empty when the todo is only a text.
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub day: Option<Day>,
    /// When the user chose the day. A day chosen after the time of the reminder needs none.
    #[serde(default)]
    pub day_set_at: Timestamp,
    #[serde(default)]
    pub created_at: Timestamp,
    #[serde(default)]
    pub done_at: Option<Timestamp>,
    /// The thread that Claude opened for it. The user can delete the thread, so it can be gone.
    #[serde(default)]
    pub thread: Option<ThreadId>,
    #[serde(default)]
    pub order: u32,
    /// The day of the last reminder.
    #[serde(default)]
    pub told: Option<Day>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoCommand {
    Add(NewTodo),
    Change {
        todo: TodoId,
        title: String,
        text: String,
    },
    /// `None` takes the day away.
    Move {
        todo: TodoId,
        day: Option<Day>,
    },
    /// `done: false` opens it again.
    Done {
        todo: TodoId,
        done: bool,
    },
    Delete {
        todos: Vec<TodoId>,
    },
    /// Puts back what `Delete` took.
    Restore {
        todos: Vec<Todo>,
    },
    /// Opens a thread with the words of the todo as its first message.
    Ask {
        todo: TodoId,
        thread: NewThread,
        turn: TurnId,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewTodo {
    /// The window chooses the id, so a second send is harmless.
    pub id: TodoId,
    pub title: String,
    pub text: String,
    pub day: Option<Day>,
}

impl Replica {
    /// The command of a todo asks for what is so already.
    pub fn is_so(&self, command: &Command) -> bool {
        match command {
            Command::Todo(TodoCommand::Done { todo, done }) => {
                self.todos.get(todo).is_none_or(|todo| todo.is_open() != *done)
            }
            Command::Todo(TodoCommand::Restore { todos }) => todos.iter().all(|todo| self.todos.contains_key(&todo.id)),
            _ => false,
        }
    }
}

/// The groups of the list, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TodoGroup {
    Late,
    Today,
    Next,
    NoDate,
    Done,
}

impl Todo {
    pub fn is_open(&self) -> bool {
        self.done_at.is_none()
    }

    /// It waits, and its day is today or before.
    pub fn is_due(&self, today: Day) -> bool {
        self.is_open() && self.day.is_some_and(|day| day <= today)
    }

    /// The title, or the first line of the text.
    pub fn name(&self) -> &str {
        match self.title.is_empty() {
            true => self.text.lines().next().unwrap_or_default(),
            false => &self.title,
        }
    }

    /// The words of the user, as a message for Claude.
    pub fn message(&self) -> String {
        let parts = [self.title.as_str(), self.text.as_str()];
        parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n")
    }

    fn group(&self, today: Day) -> TodoGroup {
        match self.day {
            Some(day) if day < today => TodoGroup::Late,
            Some(day) if day == today => TodoGroup::Today,
            Some(_) => TodoGroup::Next,
            None => TodoGroup::NoDate,
        }
    }
}

/// The groups that have a todo. `stays` keeps a done todo in the group of its day.
pub fn todo_groups<'a>(
    todos: impl IntoIterator<Item = &'a Todo>,
    today: Day,
    stays: impl Fn(&TodoId) -> bool,
) -> Vec<(TodoGroup, Vec<&'a Todo>)> {
    let place = |todo: &Todo| {
        let group = if todo.is_open() || stays(&todo.id) { todo.group(today) } else { TodoGroup::Done };
        let day = todo.day.filter(|_| matches!(group, TodoGroup::Late | TodoGroup::Next));
        let done = todo.done_at.filter(|_| group == TodoGroup::Done);
        (group, Reverse(done), day, todo.order)
    };
    let mut todos: Vec<_> = todos.into_iter().map(|todo| (place(todo), todo)).collect();
    todos.sort_by(|(a, one), (b, other)| a.cmp(b).then_with(|| one.id.cmp(&other.id)));
    let mut groups: Vec<(TodoGroup, Vec<&Todo>)> = Vec::new();
    for ((group, ..), todo) in todos {
        match groups.last_mut() {
            Some((last, todos)) if *last == group => todos.push(todo),
            _ => groups.push((group, vec![todo])),
        }
    }
    groups
}

/// What the user wrote for a new todo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Written {
    pub title: String,
    pub text: String,
    pub day: Option<Day>,
}

/// The first line is the title and the rest is the text. A long line alone is a text. The day comes from the words of the
/// first line, which leave a title. `chosen` is the day that the user picked, and then no word leaves.
pub fn written(text: &str, today: Day, chosen: Option<Option<Day>>) -> Written {
    let text = text.trim();
    let (first, rest) = text.split_once('\n').map_or((text, ""), |(first, rest)| (first.trim(), rest.trim()));
    let found = if chosen.is_none() { day_in(first, today) } else { None };
    let day = chosen.unwrap_or(found.as_ref().map(|found| found.day));
    if rest.is_empty() && first.chars().count() > TODO_LINE {
        return Written { title: String::new(), text: first.into(), day };
    }
    let without = found.filter(|found| found.can_go).map(|found| found.taken_out(first));
    let has_words = |title: &String| title.chars().any(char::is_alphanumeric);
    Written { title: without.filter(has_words).unwrap_or_else(|| first.into()), text: rest.into(), day }
}

/// Why the app does not keep these words.
pub fn too_long(title: &str, text: &str) -> Option<String> {
    let above = |words: &str, limit: usize| words.len() > limit && words.chars().count() > limit;
    if above(title, TODO_TITLE) {
        return Some(format!("a title has at most {TODO_TITLE} characters"));
    }
    above(text, TODO_TEXT).then(|| format!("a todo has at most {TODO_TEXT} characters"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::todo;

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    fn names(groups: &[(TodoGroup, Vec<&Todo>)]) -> Vec<(TodoGroup, Vec<String>)> {
        groups.iter().map(|(group, all)| (*group, all.iter().map(|todo| todo.id.to_string()).collect())).collect()
    }

    #[test]
    fn a_command_that_changes_nothing_is_so() {
        let mut replica = Replica::default();
        let done = |done| Command::Todo(TodoCommand::Done { todo: "one".into(), done });
        let back = Command::Todo(TodoCommand::Restore { todos: vec![todo("one"), todo("two")] });
        assert!(replica.is_so(&done(false)), "the todo is gone");
        assert!(!replica.is_so(&back));
        replica.todos.insert("one".into(), todo("one"));
        assert!(replica.is_so(&done(false)) && !replica.is_so(&done(true)));
        assert!(!replica.is_so(&back), "one of the two is there");
        replica.todos.insert("two".into(), todo("two"));
        assert!(replica.is_so(&back));
    }

    #[test]
    fn the_todos_go_in_the_groups_of_their_day() {
        let on = |id: &str, order, text: &str| Todo { day: Some(day(text)), order, ..todo(id) };
        let done = |id: &str, at| Todo { done_at: Some(Timestamp(at)), ..on(id, 0, "2026-12-16") };
        let all = [
            Todo { order: 9, ..todo("later") },
            Todo { order: 2, ..todo("sooner") },
            on("far", 1, "2027-01-04"),
            on("near", 8, "2026-12-18"),
            on("second", 7, "2026-12-17"),
            on("first", 3, "2026-12-17"),
            on("late", 5, "2026-12-15"),
            on("later-late", 4, "2026-12-16"),
            done("old", 1),
            done("new", 2),
            done("leaves", 3),
        ];
        let today = day("2026-12-17");
        let list = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        assert_eq!(
            names(&todo_groups(&all, today, |id| id.as_str() == "leaves")),
            [
                (TodoGroup::Late, list(&["late", "leaves", "later-late"])),
                (TodoGroup::Today, list(&["first", "second"])),
                (TodoGroup::Next, list(&["near", "far"])),
                (TodoGroup::NoDate, list(&["sooner", "later"])),
                (TodoGroup::Done, list(&["new", "old"])),
            ]
        );
        assert!(todo_groups(&[], today, |_| false).is_empty());
        let due = |todo: &&Todo| todo.is_due(today);
        assert_eq!(all.iter().filter(due).count(), 4, "a done todo waits for nobody");
    }

    #[test]
    fn the_first_line_is_the_title() {
        let today = day("2026-12-17");
        let read = |text: &str, chosen| {
            let Written { title, text, day } = written(text, today, chosen);
            (title, text, day.map(|day| day.to_string()))
        };
        let parts = |title: &str, text: &str, day: Option<&str>| (title.into(), text.into(), day.map(String::from));
        assert_eq!(read("  Call the bank  ", None), parts("Call the bank", "", None));
        assert_eq!(
            read("Call the bank tomorrow\n\nThe number is\n  in the contract", None),
            parts("Call the bank", "The number is\n  in the contract", Some("2026-12-18"))
        );
        assert_eq!(
            read("Call the bank\nThe one of tomorrow", None),
            parts("Call the bank", "The one of tomorrow", None)
        );
        assert_eq!(read("tomorrow", None), parts("tomorrow", "", Some("2026-12-18")), "the words are all the title");
        let long = format!("{} tomorrow", "word ".repeat(20).trim());
        assert_eq!(read(&long, None), parts("", &long, Some("2026-12-18")), "a long line stays whole");
        assert_eq!(read("Call tomorrow", Some(None)), parts("Call tomorrow", "", None), "the user wants no day");
        let monday = Some(Some(day("2026-12-21")));
        assert_eq!(read("Call tomorrow", monday), parts("Call tomorrow", "", Some("2026-12-21")));
        assert_eq!(read(" \n ", None), parts("", "", None));
    }

    #[test]
    fn an_old_todo_without_the_new_fields_is_readable() {
        let read: Todo = serde_json::from_str(r#"{ "id": "todo_1", "title": "Call", "color": "red" }"#).unwrap();
        assert_eq!((read.title.as_str(), read.day, read.is_open()), ("Call", None, true));
    }

    #[test]
    fn the_message_has_all_the_words() {
        let both = Todo { title: "Call".into(), text: "The bank".into(), ..todo("a") };
        assert_eq!(both.message(), "Call\n\nThe bank");
        let text = Todo { title: String::new(), text: "One\nTwo".into(), ..todo("a") };
        assert_eq!((text.message().as_str(), text.name()), ("One\nTwo", "One"));
    }

    #[test]
    fn the_words_have_a_limit() {
        assert_eq!(too_long("é".repeat(TODO_TITLE).as_str(), ""), None);
        assert!(too_long(&"é".repeat(TODO_TITLE + 1), "").is_some());
        assert!(too_long("", &"a".repeat(TODO_TEXT + 1)).is_some());
    }
}
