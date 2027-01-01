//! The parts of the page Todo: the box of a new todo, the rows, an open row with its calendar, an empty list.

use gpui_kit::component::input::TextareaState;
use ui::prelude::*;

fn nothing() -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    |_, _, _| {}
}

fn month() -> Vec<DayCell> {
    let day = |at: u32| DayCell {
        number: at % 31 + 1,
        name: format!("Day {}", at % 31 + 1).into(),
        chosen: at == 17,
        today: at == 9,
        faint: !(9..=30).contains(&at),
        here: at == 18,
    };
    (0..35).map(day).collect()
}

pub fn page(focus: &FocusHandle, area: &Entity<TextareaState>, cx: &App) -> impl IntoElement {
    let days = [
        DayChip::new("gallery-today", "Today", true).on_click(nothing()).into_any_element(),
        DayChip::new("gallery-tomorrow", "Tomorrow", false).on_click(nothing()).into_any_element(),
        DayChip::new("gallery-date", "Date", false).icon(Icon::Calendar).on_click(nothing()).into_any_element(),
    ];
    let foot = todo_foot(days, "Shift Enter for a description", Button::new("gallery-todo-add", "Add").small(), cx);
    let new = todo_box(text_area(area, "New todo"), foot, None::<Div>, true, cx);
    let row = |id: &'static str, title: &'static str, text: &'static str| {
        TodoRow::new(id, title, text).on_tick(nothing()).on_click(nothing())
    };
    let picker = DayPicker::new(focus, "December 2025", month())
        .quick(vec![("Tomorrow".into(), false), ("Next week".into(), true)], |_, _, _| {})
        .on_day(|_, _, _| {})
        .on_month(|_, _, _| {});
    let tools = todo_tools(
        [Button::new("gallery-todo-date", "18 December").small().quiet().before(Icon::Calendar)],
        [
            Button::new("gallery-todo-ask", "Ask Claude").small(),
            Button::new("gallery-todo-drop", "Delete").small().quiet(),
        ],
    );
    let open = TodoCard::new("gallery-todo-open", "Read the plan of the migration", false, focus)
        .on_tick(nothing())
        .child(todo_text("Read the plan of the migration"))
        .child(tools)
        .child(picker);
    let list = div()
        .col()
        .child(todo_top(todo_head("Todo", "The same list in all your workspaces", cx), new))
        .child(todo_group("Late", 1, cx))
        .child(row("gallery-todo-1", "Answer the team", "").day("Yesterday", true))
        .child(todo_group("Next", 2, cx))
        .child(row("gallery-todo-2", "Write the notes", "For the review of Friday").day("Friday", false).selected(true))
        .child(open)
        .child(TodoFold::new("Done", 1, true).on_click(nothing()))
        .child(row("gallery-todo-3", "Order the cables", "").done(true));
    div().col().child(todo_line(list)).child(todo_none(cx))
}
