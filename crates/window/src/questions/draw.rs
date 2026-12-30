//! What the page draws: its head, the groups and one row for each question.

use super::{Line, QuestionsPage, say};
use crate::{client::Ask as _, go, words};
use protocol::{Command, Decision};
use ui::prelude::*;

impl QuestionsPage {
    pub(super) fn line(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let line = match self.lines.get(index).cloned() {
            Some(Line::Head) => self.head(cx),
            Some(Line::Group { name, count }) => board_title(name, count, cx).into_any_element(),
            Some(Line::Question { decision, parted }) => self.question(&decision, parted, window, cx),
            Some(Line::More) => {
                let older = cx.listener(|this, _: &ClickEvent, window, cx| this.read(true, window, cx));
                board_more(Button::new("older", "Older questions").quiet().on_click(older)).into_any_element()
            }
            Some(Line::End) | None => board_end().into_any_element(),
        };
        if self.thread.is_some() { side_line(line) } else { board_line(line) }.into_any_element()
    }

    fn head(&self, cx: &mut Context<Self>) -> AnyElement {
        let search = Field::new(&self.search, "Search a question or an answer").icon(Icon::Search);
        let search = if self.search.read(cx).value().is_empty() { search.key("/") } else { search };
        let head = board_head("Questions", None::<AnyElement>).child(head_search(search));
        if self.lines.len() > 2 || !cx.client().read(cx).is_loaded() {
            return head.into_any_element();
        }
        let nothing = if self.is_searching(cx) {
            let all = cx.listener(|this, _: &ClickEvent, window, cx| this.clear(window, cx));
            Empty::new(Icon::Search, "Nothing found", "No question has these words.")
                .child(Button::new("show-all", "Show all").key("Esc").on_click(all))
        } else {
            Empty::new(Icon::Ask, "No questions yet", "A question of Claude shows here, and its answer stays.")
        };
        board_empty(head, nothing).into_any_element()
    }

    fn question(&self, decision: &Decision, parted: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((text, ..)) = decision.question() else { return board_end().into_any_element() };
        let id = decision.id.clone();
        let waits = decision.is_open();
        let open = self.is_open(decision);
        let row = QuestionRow::new(format!("question-{id}"), text.trim().to_string())
            .waits(waits)
            .open(open)
            .parted(parted)
            .selected(self.picked.as_ref() == Some(&id))
            .at(if waits {
                let asker = cx.replica().asked_by_agent(decision).map(|post| post.author.clone());
                words::join(asker.into_iter().chain([say::moment(decision.created_at, cx)]))
            } else {
                words::time(decision.answered_at.unwrap_or(decision.created_at), cx.zone())
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.toggle(&id, window, cx)));
        let row = match say::place_of(decision, cx).filter(|_| self.thread.is_none()) {
            Some(place) => row.place(place.mark, place.title),
            None => row,
        };
        let row = if waits {
            row
        } else {
            let (answer, given) = say::answer_of(decision);
            row.answer(answer, given)
        };
        if open { row.children(self.inside(decision, window, cx)) } else { row }.into_any_element()
    }

    fn inside(&self, decision: &Decision, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some((text, choices, many)) = decision.question() else { return Vec::new() };
        let waits = decision.is_open();
        let is_picked = self.picked.as_ref() == Some(&decision.id);
        let ticks = self.ticks(decision);
        let mut parts: Vec<AnyElement> = Vec::new();
        parts.extend(say::history(decision, cx).into_iter().map(|line| answer_note(line, cx).into_any_element()));
        if !choices.is_empty() {
            let rows: Vec<ChoiceRow> = choices
                .iter()
                .enumerate()
                .map(|(index, choice)| {
                    let id = decision.id.clone();
                    let (label, advised) = choice.shown();
                    let index = index as u32;
                    ChoiceRow::new(
                        SharedString::from(format!("choice-{id}-{index}")),
                        label.to_string(),
                        ticks.contains(&index),
                    )
                    .detail(choice.detail.clone())
                    .many(many)
                    .advised(advised)
                    .key(if is_picked && index < 9 { (index + 1).to_string() } else { String::new() })
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.choose(&id, index, window, cx)))
                })
                .collect();
            parts.push(choice_list(text.to_string(), rows).into_any_element());
        }
        let mut written = false;
        if let Some(own) = self.own.get(&decision.id) {
            written = !own.input.read(cx).value().trim().is_empty();
            parts.push(
                answer_box(
                    SharedString::from(format!("answer-{}", decision.id)),
                    &own.input,
                    "Your answer",
                    window,
                    cx,
                )
                .into_any_element(),
            );
        }
        if !waits && decision.next.is_none() {
            parts.push(answer_note(say::cost(decision, cx), cx).into_any_element());
        }
        parts.push(button_line(self.buttons(decision, written, cx)).into_any_element());
        parts
    }

    fn buttons(&self, decision: &Decision, written: bool, cx: &mut Context<Self>) -> Vec<Button> {
        let id = decision.id.clone();
        let mut buttons = Vec::new();
        if written || self.ticked.contains_key(&id) {
            let send = cx.listener({
                let id = id.clone();
                move |this, _: &ClickEvent, window, cx| this.send(&id, window, cx)
            });
            let label = if decision.is_open() { "Answer" } else { "Change answer" };
            let button = Button::new(SharedString::from(format!("send-{id}")), label).primary();
            buttons.push(button.busy(self.sending.contains(&id)).on_click(send));
        }
        if decision.next.is_some() {
            let keep = Command::KeepAnswer { decision: id.clone() };
            let undo = Button::new(SharedString::from(format!("undo-{id}")), "Undo");
            buttons.push(undo.on_click(move |_, _, cx| cx.command(keep.clone())));
        }
        if let Some(place) = say::place_of(decision, cx).filter(|_| self.thread.is_none()) {
            let open = Button::new(SharedString::from(format!("open-{id}")), place.open);
            buttons.push(open.on_click(go::go(place.target)));
        }
        buttons
    }
}
