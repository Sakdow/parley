//! What the page draws: its head, the groups and one row for each work.

use super::{Line, WorkPage, say};
use crate::{
    client::Ask as _,
    go::{self, NewThread},
    keys, words,
};
use protocol::{BoardRow, RowKind, Stand};
use ui::prelude::*;

/// Below this width of the window, the filters have no icons, so that the field keeps its words.
const TIGHT: f32 = 1120.;

const KINDS: [(Option<RowKind>, &str, Icon); 4] = [
    (None, "All", Icon::Rows),
    (Some(RowKind::Ticket), "Tickets", Icon::Ticket),
    (Some(RowKind::Review), "Reviews", Icon::Pull),
    (Some(RowKind::Thread), "Threads", Icon::Message),
];

impl WorkPage {
    pub(super) fn line(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let line = match self.lines.get(index).cloned() {
            Some(Line::Head) => self.head(window, cx).into_any_element(),
            Some(Line::Group { name, count }) => board_title(name, Some(count), cx).into_any_element(),
            Some(Line::Row(row)) => self.row(&row, cx),
            Some(Line::Done { count }) => self.done(count, cx),
            Some(Line::End) | None => board_end().into_any_element(),
        };
        board_line(line).into_any_element()
    }

    fn head(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let at = KINDS.iter().position(|(kind, ..)| *kind == self.kind).unwrap_or_default();
        let this = cx.weak_entity();
        let kinds = KINDS.iter().fold(Segmented::new("kind", at).keeps_keyboard(), |kinds, (kind, name, icon)| {
            let kinds = match kind {
                None => kinds.option(*name),
                Some(_) => kinds.counted(*name, self.count(*kind)),
            };
            if window.viewport_size().width < px(TIGHT) { kinds } else { kinds.icon(*icon) }
        });
        let kinds = kinds.on_pick(move |index, _, cx| {
            let _ = this.update(cx, |this, cx| this.show(KINDS.get(index).and_then(|(kind, ..)| *kind), cx));
        });
        let ask = AskField::new("ask", Icon::Plus, "Ask, or paste a ticket")
            .key(keys::of::<NewThread>(cx))
            .on_click(go::run(NewThread));
        let head = board_head("Work", [kinds]).child(ask);
        if self.lines.len() > 2 || !cx.client().read(cx).is_loaded() {
            return head.into_any_element();
        }
        let (text, all) = match self.kind {
            None => ("Your tickets, your reviews and your threads show here.", None),
            Some(_) => ("Nothing here now.", Some(cx.listener(|this, _: &ClickEvent, _, cx| this.show(None, cx)))),
        };
        let nothing = Empty::calm("Nothing to do", text);
        let nothing = match all {
            Some(all) => nothing.child(Button::new("show-all", "Show all").on_click(all)),
            None => nothing.child(Button::new("first-thread", "New thread").on_click(go::run(NewThread))),
        };
        board_empty(head, nothing).into_any_element()
    }

    fn done(&self, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.shows_done = !this.shows_done;
            this.lay(cx);
        });
        let arrow = if self.shows_done { Icon::ChevronDown } else { Icon::ChevronRight };
        board_more(
            Button::new("done", format!("{} done", words::thousands(count as u64)))
                .quiet()
                .before(arrow)
                .on_click(toggle),
        )
        .into_any_element()
    }

    fn row(&self, row: &BoardRow, cx: &mut Context<Self>) -> AnyElement {
        let Some(said) = say::say(row, self.workspace.as_ref(), cx) else { return board_end().into_any_element() };
        let line = WorkRow::new(say::id_of(&row.of), said.mark, said.title)
            .place(said.place)
            .works(row.stand == Stand::Working)
            .age(words::long_age(cx.now(), row.at))
            .selected(self.picked.as_ref() == Some(&row.of))
            .on_click(go::go(go::page_of(&row.of)))
            .children(said.button);
        let line = match said.third {
            Some(third) => line.third(third),
            None => line,
        };
        match row.stand {
            Stand::Yours => line.question(said.line),
            _ => line.says(said.line),
        }
        .into_any_element()
    }
}
