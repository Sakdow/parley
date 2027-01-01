//! The month where the user takes a day, for the new todo or for the open one.

use super::{TodoPage, say};
use crate::client::Ask as _;
use protocol::{Command, Day, TodoCommand, TodoId};
use ui::prelude::*;

/// The weeks that a month shows. A sixth one comes only for a month that needs it.
const WEEKS: i32 = 5;

pub(super) struct Calendar {
    /// The open todo. `None` is the new one.
    of: Option<TodoId>,
    /// The first day of the month on the screen.
    month: Day,
    /// Where the arrows are.
    here: Option<Day>,
    focus: FocusHandle,
}

impl Calendar {
    pub(super) fn is_of(&self, todo: &TodoId) -> bool {
        self.of.as_ref() == Some(todo)
    }
}

/// The first day of the grid and the number of its days.
fn grid(month: Day) -> (Day, i32) {
    let first = month.plus(-(month.weekday() as i32));
    let needs_more = first.plus(WEEKS * 7) < month.month(1);
    (first, (WEEKS + i32::from(needs_more)) * 7)
}

/// The days that people take most, then no day.
fn quick(today: Day) -> Vec<(&'static str, Option<Day>)> {
    let (tomorrow, monday) = (today.plus(1), today.next_weekday(0));
    let monday = (monday != tomorrow).then_some(("Monday", Some(monday)));
    let near = [("Today", Some(today)), ("Tomorrow", Some(tomorrow))];
    near.into_iter().chain(monday).chain([("No date", None)]).collect()
}

impl TodoPage {
    fn day_of(&self, of: &Option<TodoId>, cx: &App) -> Option<Day> {
        match of {
            Some(todo) => cx.replica().todos.get(todo)?.day,
            None => self.day(),
        }
    }

    pub(super) fn has_calendar(&self, of: &Option<TodoId>) -> bool {
        self.calendar.as_ref().is_some_and(|calendar| calendar.of == *of)
    }

    pub(super) fn toggle_calendar(&mut self, of: Option<TodoId>, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_calendar(&of) {
            return self.close_calendar(window, cx);
        }
        let day = self.day_of(&of, cx).unwrap_or(self.today);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.show_whole(of.clone(), cx);
        self.calendar = Some(Calendar { of, month: day.max(self.today).month(0), here: None, focus });
        cx.notify();
    }

    /// The keyboard goes back to the text that the day is for.
    pub(super) fn close_calendar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(calendar) = self.calendar.take() else { return };
        match (&calendar.of, &self.edit) {
            (Some(_), Some(edit)) => edit.take_keys(window, cx),
            _ => self.write.focus_handle(cx).focus(window, cx),
        }
        cx.notify();
    }

    fn choose(&mut self, day: Option<Day>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(calendar) = &self.calendar else { return };
        match calendar.of.clone() {
            Some(todo) => {
                if self.day_of(&Some(todo.clone()), cx) != day {
                    cx.command(Command::Todo(TodoCommand::Move { todo, day }));
                }
            }
            None => self.chosen = Some(day),
        }
        self.close_calendar(window, cx);
    }

    fn turn_month(&mut self, by: i32, cx: &mut Context<Self>) {
        let first = self.today.month(0);
        if let Some(calendar) = &mut self.calendar {
            calendar.month = calendar.month.month(by).max(first);
            calendar.here = None;
            cx.notify();
        }
    }

    /// The arrows move by a day or by a week, Enter takes the day. `true` if the calendar used the key.
    pub(super) fn calendar_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(calendar) = &self.calendar else { return false };
        if key == "escape" {
            self.close_calendar(window, cx);
            return true;
        }
        if !calendar.focus.is_focused(window) {
            return false;
        }
        let by = match key {
            "left" => -1,
            "right" => 1,
            "up" => -7,
            "down" => 7,
            "pageup" | "pagedown" => {
                self.turn_month(if key == "pageup" { -1 } else { 1 }, cx);
                return true;
            }
            "enter" | "space" => {
                if let Some(day) = calendar.here {
                    self.choose(Some(day), window, cx);
                }
                return true;
            }
            _ => return false,
        };
        let known = self.day_of(&calendar.of, cx).filter(|day| *day >= calendar.month);
        let from = calendar.here.or(known).unwrap_or(calendar.month.max(self.today));
        // The arrows reach the same days as the pointer: a past day of this month too.
        let first = self.today.month(0);
        let here = from.plus(by).max(grid(first).0);
        if let Some(calendar) = &mut self.calendar {
            (calendar.here, calendar.month) = (Some(here), here.month(0).max(first));
        }
        cx.notify();
        true
    }

    pub(super) fn picker(&self, of: &Option<TodoId>, cx: &mut Context<Self>) -> Option<DayPicker> {
        let calendar = self.calendar.as_ref().filter(|calendar| calendar.of == *of)?;
        let (today, month) = (self.today, calendar.month);
        let chosen = self.day_of(of, cx);
        let (first, count) = grid(month);
        let cell = |day: Day| DayCell {
            number: day.parts().2,
            name: say::whole(day).into(),
            chosen: chosen == Some(day),
            today: day == today,
            faint: day < today || day.month(0) != month,
            here: calendar.here == Some(day),
        };
        let quick = quick(today);
        let names = quick.iter().map(|(name, day)| ((*name).into(), *day == chosen)).collect();
        let this = cx.weak_entity();
        let act = move |act: &dyn Fn(&mut Self, &mut Window, &mut Context<Self>), window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| act(this, window, cx));
        };
        let (take, turn) = (act.clone(), act.clone());
        Some(
            DayPicker::new(&calendar.focus, say::month(month), (0..count).map(|at| cell(first.plus(at))).collect())
                .first(month <= today.month(0))
                .quick(names, move |at, window, cx| {
                    let day = quick.get(at).and_then(|(_, day)| *day);
                    act(&|this, window, cx| this.choose(day, window, cx), window, cx);
                })
                .on_day(move |at, window, cx| {
                    let day = first.plus(at as i32);
                    take(&|this, window, cx| this.choose(Some(day), window, cx), window, cx);
                })
                .on_month(move |by, window, cx| turn(&|this, _, cx| this.turn_month(by, cx), window, cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    #[test]
    fn a_month_shows_whole_weeks() {
        assert_eq!(grid(day("2026-12-01")), (day("2026-11-30"), 35));
        assert_eq!(grid(day("2027-02-01")), (day("2027-02-01"), 35));
        assert_eq!(grid(day("2027-05-01")), (day("2027-04-26"), 42), "the 31st is on a sixth week");
    }

    #[test]
    fn monday_shows_one_time() {
        let names = |today: &str| quick(day(today)).into_iter().map(|(name, _)| name).collect::<Vec<_>>();
        assert_eq!(names("2026-12-17"), ["Today", "Tomorrow", "Monday", "No date"]);
        assert_eq!(names("2026-12-20"), ["Today", "Tomorrow", "No date"], "the next day is Monday");
    }
}
