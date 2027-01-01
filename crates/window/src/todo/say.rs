//! The words of the page: a day as a person says it, and what the sidebar counts.

use crate::{client::Ask as _, words};
use protocol::{Day, Todo, TodoGroup};
use ui::prelude::*;

/// A day that is farther than this shows its year.
const NEAR: i32 = 330;
/// The lines that a row shows of a text, and the letters of each one.
const LINES: usize = 3;
const LETTERS: usize = 300;

pub fn today(cx: &App) -> Day {
    words::local_day(cx.now(), cx.zone())
}

/// The todos whose day is here, then all the ones that wait.
pub fn counts(cx: &App) -> (usize, usize) {
    let today = today(cx);
    let open = cx.replica().todos.values().filter(|todo| todo.is_open());
    open.fold((0, 0), |(due, open), todo| (due + usize::from(todo.is_due(today)), open + 1))
}

fn weekday(day: Day) -> &'static str {
    words::WEEK.get(day.weekday() as usize).copied().unwrap_or_default()
}

/// `8 January`, with the year if the day is far.
pub fn date(day: Day, today: Day) -> String {
    let (year, month, number) = day.parts();
    let month = words::month(month);
    if day.since(today).abs() > NEAR { format!("{number} {month} {year}") } else { format!("{number} {month}") }
}

/// The day of a todo that waits.
pub fn day(day: Day, today: Day) -> String {
    match day.since(today) {
        ..=-2 => format!("{} late", words::count(today.since(day).unsigned_abs() as usize, "day")),
        -1 => "Yesterday".into(),
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        2..=6 => weekday(day).into(),
        _ => date(day, today),
    }
}

/// `January 2027`
pub fn month(day: Day) -> String {
    let (year, month, _) = day.parts();
    format!("{} {year}", words::month(month))
}

/// `Friday 8 January 2027`
pub fn whole(day: Day) -> String {
    format!("{} {} {}", weekday(day), day.parts().2, month(day))
}

pub fn group(group: TodoGroup) -> &'static str {
    match group {
        TodoGroup::Late => "Late",
        TodoGroup::Today => "Today",
        TodoGroup::Next => "Next",
        TodoGroup::NoDate => "No date",
        TodoGroup::Done => "Done",
    }
}

fn cut(line: &str) -> &str {
    line.char_indices().nth(LETTERS).and_then(|(end, _)| line.get(..end)).unwrap_or(line)
}

/// The title and the start of the text, for a row.
pub fn short(todo: &Todo) -> (SharedString, SharedString) {
    let mut lines = todo.text.lines().filter(|line| !line.trim().is_empty());
    let mut text = lines.by_ref().take(LINES).map(cut).collect::<Vec<_>>().join("\n");
    if lines.next().is_some() {
        text.push('…');
    }
    (todo.title.clone().into(), text.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_reads_as_a_person_says_it() {
        let of = |text: &str| text.parse::<Day>().unwrap();
        let today = of("2026-12-17");
        for (text, said) in [
            ("2026-12-14", "3 days late"),
            ("2026-12-16", "Yesterday"),
            ("2026-12-17", "Today"),
            ("2026-12-18", "Tomorrow"),
            ("2026-12-23", "Wednesday"),
            ("2026-12-24", "24 December"),
            ("2027-01-08", "8 January"),
            ("2028-01-08", "8 January 2028"),
        ] {
            assert_eq!(day(of(text), today), said);
        }
        assert_eq!(date(of("2026-12-16"), today), "16 December");
        assert_eq!(whole(of("2027-01-08")), "Friday 8 January 2027");
    }
}
