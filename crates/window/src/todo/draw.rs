//! What the page draws: the box of a new todo, the groups, the rows and the open todo.

use super::{Line, Shown, TodoPage, say};
use crate::{
    client::Ask as _,
    go::{self, Target},
};
use gpui_kit::TestSupportExt as _;
use protocol::TodoId;
use ui::prelude::*;

/// The id of a row and of its parts.
fn name_of(id: &TodoId, part: &str) -> SharedString {
    format!("todo-{id}{part}").into()
}

impl TodoPage {
    pub(super) fn line(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let line = match self.lines.get(index).cloned() {
            Some(Line::Head) => return todo_line(self.new_todo(window, cx)).track_focus(&self.head).into_any_element(),
            Some(Line::Group { group, count }) => todo_group(say::group(group), count, cx).into_any_element(),
            Some(Line::Row(row)) => self.card(&row, cx).unwrap_or_else(|| self.row(*row, cx)),
            Some(Line::Done { count }) => self.fold(count, cx),
            Some(Line::Nothing) => todo_none(cx).into_any_element(),
            Some(Line::End) | None => return board_end().into_any_element(),
        };
        todo_line(line).into_any_element()
    }

    fn new_todo(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let day = self.day();
        let has_words = !self.write.read(cx).value().trim().is_empty();
        let name = day.map_or_else(|| "No date".into(), |day| say::day(day, self.today));
        let toggle = cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_calendar(None, window, cx));
        let chip = DayChip::new("todo-when", name, day.is_some()).icon(Icon::Calendar).on_click(toggle);
        let without = day.map(|_| {
            let without = cx.listener(|this, _: &ClickEvent, window, cx| {
                this.chosen = Some(None);
                this.write.focus_handle(cx).focus(window, cx);
                cx.notify();
            });
            Button::icon("todo-no-day", Icon::Close, "Without a date").small().on_click(without).into_any_element()
        });
        let add = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.add(window, cx);
            this.write.focus_handle(cx).focus(window, cx);
        });
        let add = Button::new("todo-add", "Add").disabled(!has_words).on_click(add);
        let add = if has_words { add.primary() } else { add };
        let days = std::iter::once(chip.into_any_element()).chain(without);
        let foot = todo_foot(days, "Shift Enter for a description", add, cx);
        let focused = self.write.focus_handle(cx).is_focused(window) || self.has_calendar(&None);
        let area = text_area(&self.write, "New todo");
        let head = todo_head("Todo", "The same list in all your workspaces", cx);
        todo_top(head, todo_box(area, foot, self.picker(&None, cx), focused, cx))
    }

    fn row(&self, row: Shown, cx: &mut Context<Self>) -> AnyElement {
        let thread = row.thread.map(|thread| {
            Button::icon(name_of(&row.id, "-thread"), Icon::Message, "Open thread")
                .fine()
                .on_click(go::go(Target::Thread(thread)))
        });
        let (ticked, opened) = (row.id.clone(), row.id.clone());
        let el = TodoRow::new(name_of(&row.id, ""), row.title, row.text)
            .day(row.day, row.due)
            .done(row.done)
            .selected(self.picked.as_ref() == Some(&row.id))
            .on_tick(cx.listener(move |this, _: &ClickEvent, window, cx| this.tick(&ticked, window, cx)))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open(&opened, window, cx)));
        el.when_some(thread, TodoRow::end).into_any_element()
    }

    /// The row that the user opened, or `None` for the others.
    fn card(&self, row: &Shown, cx: &mut Context<Self>) -> Option<AnyElement> {
        let edit = self.edit.as_ref().filter(|edit| edit.id == row.id)?;
        let todo = cx.replica().todos.get(&row.id)?;
        let (name, day) = (todo.name().to_string(), todo.day);
        let of = Some(row.id.clone());
        let ticked = row.id.clone();
        let tick = cx.listener(move |this, _: &ClickEvent, window, cx| this.tick(&ticked, window, cx));
        let card = TodoCard::new(name_of(&row.id, ""), name, row.done, &edit.focus)
            .on_tick(tick)
            .child(title_area(&edit.title.area, "Title", cx).id("todo-title").test_support())
            .child(todo_text(detail_area(&edit.text.area, "Description")));
        let picker = self.picker(&of, cx);
        let when = day.map_or_else(|| "Add a date".into(), |day| say::day(day, self.today));
        let calendar = Button::new("todo-date", when).small().quiet().before(Icon::Calendar);
        let calendar = calendar.selected(self.has_calendar(&of)).on_click(
            cx.listener(move |this, _: &ClickEvent, window, cx| this.toggle_calendar(of.clone(), window, cx)),
        );
        let claude = self.claude(row, cx);
        let removed = row.id.clone();
        let remove = cx.listener(move |this, _: &ClickEvent, window, cx| this.remove(&removed, window, cx));
        let close = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.close(window, cx);
        });
        let right = [
            Button::icon("todo-delete", Icon::Trash, "Delete").small().on_click(remove),
            Button::new("todo-close", "Close").small().on_click(close),
        ];
        let tools = todo_tools([Some(calendar), claude].into_iter().flatten(), right);
        Some(card.child(tools).children(picker).into_any_element())
    }

    /// The way to the conversation, or what starts it.
    fn claude(&self, row: &Shown, cx: &mut Context<Self>) -> Option<Button> {
        if let Some(thread) = &row.thread {
            let open = Button::new("todo-thread", "Open thread").small().quiet();
            return Some(open.on_click(go::go(Target::Thread(thread.clone()))));
        }
        self.workspace.as_ref()?;
        let id = row.id.clone();
        let ask = cx.listener(move |this, _: &ClickEvent, window, cx| this.ask(&id, window, cx));
        let button = Button::new("todo-ask", "Ask Claude").small().quiet();
        Some(button.busy(self.asking.as_ref() == Some(&row.id)).on_click(ask))
    }

    fn fold(&self, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.show_done = !this.show_done;
            this.lay(cx);
        });
        let fold = TodoFold::new("Done", count, self.show_done).on_click(toggle);
        if !self.show_done {
            return fold.into_any_element();
        }
        let clear = cx.listener(|this, _: &ClickEvent, window, cx| this.clear_done(window, cx));
        fold.clear(Button::new("todo-clear", "Delete them").small().quiet().on_click(clear)).into_any_element()
    }
}
