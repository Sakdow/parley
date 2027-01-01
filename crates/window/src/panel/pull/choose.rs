//! The comments of the review, one by one: the user keeps each one, changes it or leaves it out.

use super::{Load, PullPanel, Shown, View, card::Act, kind::proposes, notes::spot_of_message};
use crate::{client::Ask as _, words};
use protocol::{
    Answer, Command, MessageId, MessagePlace, MessageState, Pull, ReviewMessage, ReviewPhase, ReviewStage, ReviewStand,
};
use ui::prelude::*;

/// The lines of code before and after the one of a comment.
const BEFORE: usize = 2;
const AFTER: usize = 1;
/// The list draws this much out of the screen.
const OVERDRAW: f32 = 400.;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Claude,
    Mine,
}

const FILTERS: [(Filter, &str); 3] = [(Filter::All, "All"), (Filter::Claude, "Claude’s"), (Filter::Mine, "Mine")];

impl Filter {
    fn takes(self, message: &ReviewMessage) -> bool {
        match self {
            Self::All => true,
            Self::Claude => message.original.is_some(),
            Self::Mine => message.original.is_none(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Line {
    Track,
    /// Claude read it again and has nothing new to say.
    Reread,
    Top,
    Sent(usize),
    NotSent(usize),
    Space,
    Comment(MessageId),
    /// The filter keeps no comment.
    None,
    /// The review has no comment.
    Empty,
}

pub struct Choose {
    /// One comment is open at a time.
    pub open: Option<MessageId>,
    filter: Filter,
    lines: Vec<Line>,
    list: ListState,
}

impl Default for Choose {
    fn default() -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(OVERDRAW));
        Self { open: None, filter: Filter::All, lines: Vec::new(), list }
    }
}

/// The comments of a round, then those that left before it.
fn lines(messages: &[&ReviewMessage], filter: Filter, stand: Option<&ReviewStand>, reread: bool) -> Vec<Line> {
    let mut lines = vec![Line::Track];
    if messages.is_empty() {
        lines.push(Line::Empty);
        return lines;
    }
    if reread {
        lines.push(Line::Reread);
    }
    lines.push(Line::Top);
    let shown = || messages.iter().filter(|message| filter.takes(message));
    let is_sent = |message: &&&ReviewMessage| matches!(message.state, MessageState::Sent { .. });
    let sent: Vec<_> = shown().filter(is_sent).collect();
    let others: Vec<_> = shown().filter(|message| !is_sent(message)).collect();
    if sent.is_empty() && others.is_empty() {
        lines.push(Line::None);
    }
    let id = |message: &&&ReviewMessage| Line::Comment(message.id.clone());
    let is_over = stand.is_some_and(|stand| stand.phase == ReviewPhase::Sent);
    let groups =
        [(&others, if is_over { Line::NotSent(others.len()) } else { Line::Space }), (&sent, Line::Sent(sent.len()))];
    let groups = if is_over { [groups[1].clone(), groups[0].clone()] } else { groups };
    for (messages, title) in groups {
        if !messages.is_empty() {
            lines.push(title);
            lines.extend(messages.iter().map(id));
        }
    }
    lines
}

/// The comments that the user did not choose yet, from the one after `from` and around.
fn next_waiting(waits: &[(MessageId, bool)], from: Option<&MessageId>) -> Option<MessageId> {
    let start = from.and_then(|from| waits.iter().position(|(id, _)| id == from)).map_or(0, |at| at + 1);
    let around = waits[start..].iter().chain(&waits[..start]);
    around.filter(|(id, waits)| *waits && Some(id) != from).map(|(id, _)| id.clone()).next()
}

impl PullPanel {
    /// Puts the comments in lines again. The place of the list stays.
    pub(super) fn sort_comments(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let stand = self.stand(cx);
        let reread = self.shown(cx).is_some_and(|pull| said_nothing_new(pull, stand.as_ref()));
        let lines = lines(&self.messages(cx), self.choose.filter, stand.as_ref(), reread);
        if lines != self.choose.lines {
            let same = self.choose.lines.iter().zip(&lines).take_while(|(a, b)| a == b).count();
            self.choose.list.splice(same..self.choose.lines.len(), lines.len() - same);
            self.choose.lines = lines;
        }
    }

    fn waiting(&self, cx: &App) -> Vec<(MessageId, bool)> {
        let replica = cx.replica();
        let waits = |message: &ReviewMessage| {
            matches!(replica.place_of(message), MessagePlace::Unread | MessagePlace::TakenBack)
        };
        self.messages(cx).into_iter().map(|message| (message.id.clone(), waits(message))).collect()
    }

    /// Opens the first comment that waits, if none is open.
    pub(super) fn open_waiting(&mut self, cx: &mut Context<Self>) {
        let waiting = self.waiting(cx);
        let is_here = |open: &MessageId| waiting.iter().any(|(id, _)| id == open);
        let sent = self.stand(cx).is_some_and(|stand| stand.phase == ReviewPhase::Sent);
        if !sent && !self.choose.open.as_ref().is_some_and(is_here) {
            self.open_comment(next_waiting(&waiting, None), cx);
        }
    }

    /// Goes to the comments that the user did not choose.
    pub(super) fn read_comments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.choose.filter = Filter::All;
        self.choose.open = None;
        self.visit(View::Comments, window, cx);
        self.open_waiting(cx);
    }

    /// Goes to one comment of the list.
    pub(super) fn read_comment(&mut self, id: &MessageId, window: &mut Window, cx: &mut Context<Self>) {
        self.choose.filter = Filter::All;
        self.visit(View::Comments, window, cx);
        self.sort_comments(window, cx);
        self.open_comment(Some(id.clone()), cx);
    }

    /// Opens one comment in the list, or folds them all. Its new height counts at once.
    pub(super) fn open_comment(&mut self, open: Option<MessageId>, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.choose.open, open.clone());
        for id in before.iter().chain(&open) {
            if let Some(at) = self.line_of(id) {
                self.choose.list.splice(at..at + 1, 1);
            }
        }
        if let Some(at) = open.and_then(|id| self.line_of(&id)) {
            self.choose.list.scroll_to_reveal_item(at);
        }
        cx.notify();
    }

    fn line_of(&self, id: &MessageId) -> Option<usize> {
        self.choose.lines.iter().position(|line| matches!(line, Line::Comment(shown) if shown == id))
    }

    /// The comment before or after the open one.
    fn step_comment(&mut self, back: bool, cx: &mut Context<Self>) {
        let ids = self.choose.lines.iter().filter_map(|line| match line {
            Line::Comment(id) => Some(id.clone()),
            _ => None,
        });
        let ids: Vec<MessageId> = ids.collect();
        let here = self.choose.open.as_ref().and_then(|open| ids.iter().position(|id| id == open));
        let next = match here {
            Some(at) if back => at.saturating_sub(1),
            Some(at) => (at + 1).min(ids.len().saturating_sub(1)),
            None => 0,
        };
        if let Some(id) = ids.get(next).cloned() {
            self.open_comment(Some(id), cx);
        }
    }

    /// Does what the user chose on a comment, then goes to the next one that waits.
    pub(super) fn act(&mut self, id: &MessageId, act: &Act, window: &mut Window, cx: &mut Context<Self>) {
        let Some(message) = cx.replica().messages.get(id).cloned() else { return };
        let place = cx.replica().place_of(&message);
        match act {
            Act::Toggle => {
                let open = (self.choose.open.as_ref() != Some(id)).then(|| id.clone());
                self.open_comment(open, cx);
                self.focus_handle(cx).focus(window, cx);
            }
            Act::Show => {
                self.choose.open = Some(id.clone());
                self.show(Some(message.anchor.path), Some(message.anchor.line), window, cx);
                self.focus_handle(cx).focus(window, cx);
            }
            Act::Keep => self.keep(id, place, window, cx),
            Act::Leave => {
                let message = id.clone();
                match place {
                    MessagePlace::Out => cx.command(Command::Recover { message }),
                    MessagePlace::Unread | MessagePlace::Goes | MessagePlace::Gone => {
                        cx.command(Command::Discard { message });
                        self.go_on(id, window, cx);
                    }
                    MessagePlace::TakenBack | MessagePlace::Sent => {}
                }
            }
            Act::Rest => self.focus_handle(cx).focus(window, cx),
        }
    }

    fn keep(&mut self, id: &MessageId, place: MessagePlace, window: &mut Window, cx: &mut Context<Self>) {
        let is_left = self.stand(cx).is_some_and(|stand| stand.phase == ReviewPhase::Sent);
        match place {
            MessagePlace::Goes => {}
            MessagePlace::Gone | MessagePlace::Sent => return,
            MessagePlace::Unread | MessagePlace::Out | MessagePlace::TakenBack => self.keep_all(vec![id.clone()], cx),
        }
        if is_left {
            cx.command(Command::SendReview { pull: self.pull.clone() });
        }
        self.go_on(id, window, cx);
    }

    /// To keep a comment that Claude takes back is the answer to its question.
    pub(super) fn keep_all(&self, messages: Vec<MessageId>, cx: &mut Context<Self>) {
        let asks = messages.iter().filter_map(|id| cx.replica().withdraw_of(id)).map(|decision| decision.id.clone());
        for decision in asks.collect::<Vec<_>>() {
            cx.command(Command::Decide { decision, answer: Answer::Deny { reason: None } });
        }
        cx.command(Command::KeepMessages { messages });
    }

    /// The next comment that waits. In the files, the diff stays where the user reads.
    fn go_on(&mut self, id: &MessageId, window: &mut Window, cx: &mut Context<Self>) {
        let next = next_waiting(&self.waiting(cx), Some(id));
        self.open_comment(next, cx);
        self.focus_handle(cx).focus(window, cx);
    }

    /// The keys of the list, while no text has the keyboard.
    pub(super) fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let is_free =
            self.view == View::Comments && self.focus.is_focused(window) && !event.keystroke.modifiers.modified();
        if !is_free {
            return;
        }
        let open = self.choose.open.clone();
        match (event.keystroke.key.as_str(), open) {
            ("down", _) => self.step_comment(false, cx),
            ("up", _) => self.step_comment(true, cx),
            ("y", Some(open)) => self.act_from_key(&open, Act::Keep, window, cx),
            ("x", Some(open)) => self.act_from_key(&open, Act::Leave, window, cx),
            ("enter", Some(open)) => self.act(&open, &Act::Show, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// A review on its way takes no choice. The words of the user go first.
    fn act_from_key(&mut self, id: &MessageId, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        if self.stand(cx).is_none_or(|stand| !stand.is_open()) {
            return;
        }
        if let Some(card) = self.cards.get(id) {
            card.update(cx, |card, cx| card.save(cx));
        }
        self.act(id, &act, window, cx);
    }

    pub(super) fn comments_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let line = cx.processor(|this: &mut Self, index: usize, window, cx| this.comment_line(index, window, cx));
        round_list("review-comments", self.choose.list.clone(), line)
    }

    fn comment_line(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.choose.lines.get(index).cloned() else { return gpui_kit::Empty.into_any_element() };
        let Some(pull) = self.shown(cx).cloned() else { return gpui_kit::Empty.into_any_element() };
        let Some(stand) = self.stand(cx) else { return gpui_kit::Empty.into_any_element() };
        let content = match line {
            Line::Track => plain_rows(self.track(&pull, cx)).into_any_element(),
            Line::Reread => self.reread(&pull, cx),
            Line::Top => self.top(&pull, &stand, cx),
            Line::Space => round_space().into_any_element(),
            Line::Sent(count) => round_group(format!("Sent {count}"), None::<Div>, cx).into_any_element(),
            Line::NotSent(count) => self.not_sent(count, cx),
            Line::None => {
                let text = match self.choose.filter {
                    Filter::Claude => "No comment from Claude.",
                    _ => "You have no comment here.",
                };
                round_note(text, cx).into_any_element()
            }
            Line::Empty => self.no_comment(&pull, &stand, cx),
            Line::Comment(id) => {
                let open = self.choose.open.as_ref() == Some(&id);
                let code = open.then(|| self.code_of(&id, cx));
                round_row(self.card(&id, open, code, window, cx)).into_any_element()
            }
        };
        round_line(content).into_any_element()
    }

    /// The lines around a comment, once the diff is here.
    fn code_of(&self, id: &MessageId, cx: &mut Context<Self>) -> Vec<ExcerptLine> {
        let message = cx.replica().messages.get(id).filter(|_| self.load == Load::Ready);
        let Some(message) = message.filter(|message| message.state != MessageState::Lost) else { return Vec::new() };
        let spot = spot_of_message(message);
        self.diff.update(cx, |diff, cx| diff.around(&spot, BEFORE, AFTER, cx))
    }

    fn reread(&self, pull: &Pull, cx: &App) -> AnyElement {
        let at = pull.review.conclusion.as_ref().map(|end| words::time(end.at, cx.zone())).unwrap_or_default();
        round_said(format!("Read again at {at}. Nothing new to say."), cx).into_any_element()
    }

    /// What Claude proposes, then the choice of the comments that show.
    fn top(&self, pull: &Pull, stand: &ReviewStand, cx: &mut Context<Self>) -> AnyElement {
        let ready = stand.phase == ReviewPhase::Choosing;
        let conclusion = pull.review.conclusion.as_ref().filter(|_| ready && stand.is_read && !pull.mine);
        let (title, detail) = match conclusion {
            Some(end) => (proposes(end.verdict), end.reason.clone()),
            None if !stand.is_read && ready => ("Your comments", String::new()),
            None if stand.phase == ReviewPhase::Sent => ("Your review", String::new()),
            None => ("Comments", String::new()),
        };
        let state = if stand.round.unread > 0 { ClaudeDisc::Proposes } else { ClaudeDisc::Rests };
        let disc = conclusion.map(|_| claude_disc(state, cx));
        round_top(disc, title, detail, Some(self.filter_button(cx)), cx).into_any_element()
    }

    fn filter_button(&self, cx: &mut Context<Self>) -> Div {
        let messages = self.messages(cx);
        let current = self.choose.filter;
        let menu = Menu::new("comments-filter-menu").width(190.).title("Show the comments").keyboard(self.menu.focus());
        let menu = FILTERS.into_iter().fold(menu, |menu, (filter, name)| {
            let count = messages.iter().filter(|message| filter.takes(message)).count();
            let pick = cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.menu.close(window, cx);
                this.choose.filter = filter;
                this.sort_comments(window, cx);
                cx.notify();
            });
            menu.item(name, pick).key(count.to_string()).checked(filter == current)
        });
        let menu = self.floating(&Shown::Filter, Place::BelowRight, menu, cx);
        let name = FILTERS.iter().find(|(filter, _)| *filter == current).map_or("All", |(_, name)| *name);
        let button = Button::new("comments-filter", name)
            .quiet()
            .after(Icon::ChevronDown)
            .selected(self.menu.is(&Shown::Filter))
            .tip("Show the comments")
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_menu(Shown::Filter, window, cx)));
        with_menu(button, menu)
    }

    /// The comments that stayed here, with the way to send them all.
    fn not_sent(&self, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let ids = self.messages(cx).into_iter().filter(|message| {
            self.choose.filter.takes(message) && matches!(message.state, MessageState::Draft | MessageState::Discarded)
        });
        let ids: Vec<MessageId> = ids.map(|message| message.id.clone()).collect();
        let name = if ids.len() == 1 { "Send it" } else { "Send them" };
        let send = (!ids.is_empty()).then(|| {
            Button::new("send-left", name).quiet().on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.keep_all(ids.clone(), cx);
                cx.command(Command::SendReview { pull: this.pull.clone() });
            }))
        });
        round_group(format!("Not sent {count}"), send, cx).into_any_element()
    }

    fn no_comment(&self, pull: &Pull, stand: &ReviewStand, cx: &mut Context<Self>) -> AnyElement {
        let files = self.go_button("open-files", "Open the files", View::Files, cx);
        let id = "no-comment";
        if stand.phase == ReviewPhase::Reading {
            let detail = "Its comments come here when it ends. You can already write yours on a line.";
            return round_nothing(id, false, "Claude reads it", detail, [files.into_any_element()], cx);
        }
        if stand.is_read {
            let reason = pull.review.conclusion.as_ref().map(|end| end.reason.clone()).unwrap_or_default();
            let check = (stand.phase == ReviewPhase::Choosing).then(|| self.check_button(cx).primary());
            let actions = [files.into_any_element()].into_iter().chain(check.map(IntoElement::into_any_element));
            return round_nothing(id, true, "Claude found nothing to say", reason, actions, cx);
        }
        if stand.is_over {
            let detail = "You wrote nothing on this PR from here.";
            return round_nothing(id, false, "No comment yet", detail, [files.into_any_element()], cx);
        }
        let detail = "Claude proposes some when it has read the PR. You can write yours on a line of the files.";
        let actions = [files.into_any_element(), self.start_button(cx).primary().into_any_element()];
        round_nothing(id, false, "No comment yet", detail, actions, cx)
    }
}

/// The last pass wrote no new comment after a review that left.
fn said_nothing_new(pull: &Pull, stand: Option<&ReviewStand>) -> bool {
    let (Some(end), Some(sent)) = (&pull.review.conclusion, pull.review.sent_at) else { return false };
    let is_quiet = stand.is_some_and(|stand| stand.round.ready() == 0 && stand.round.taken_back == 0);
    is_quiet && end.at > sent && pull.review.stage != ReviewStage::Running
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Timestamp, fixtures};
    use std::prelude::v1::test;

    fn message(id: &str, state: MessageState) -> ReviewMessage {
        ReviewMessage { state, ..fixtures::message(id, "p") }
    }

    #[test]
    fn the_next_comment_is_the_one_after_then_the_ones_before() {
        let waits = [("a", true), ("b", false), ("c", true)].map(|(id, waits)| (MessageId::from(id), waits));
        let next = |from: &str| next_waiting(&waits, Some(&from.into())).map(|id| id.to_string());
        assert_eq!([next("a"), next("b"), next("c")], [Some("c".into()), Some("c".into()), Some("a".into())]);
        assert_eq!(next_waiting(&waits, None), Some("a".into()));
        assert_eq!(next_waiting(&waits[..2], Some(&"a".into())), None);
    }

    #[test]
    fn what_left_comes_after_a_new_round_and_before_what_stayed() {
        let sent = message("sent", MessageState::Sent { at: Timestamp(5), remote: 1 });
        let draft = message("draft", MessageState::Draft);
        let all = [&draft, &sent];
        let stand = |phase| ReviewStand { phase, round: Default::default(), is_read: true, found: 2, is_over: false };
        let id = |id: &str| Line::Comment(id.into());
        let new = lines(&all, Filter::All, Some(&stand(ReviewPhase::Choosing)), false);
        assert_eq!(new, [Line::Track, Line::Top, Line::Space, id("draft"), Line::Sent(1), id("sent")]);
        let over = lines(&all, Filter::All, Some(&stand(ReviewPhase::Sent)), false);
        assert_eq!(over, [Line::Track, Line::Top, Line::Sent(1), id("sent"), Line::NotSent(1), id("draft")]);
        assert_eq!(lines(&[], Filter::All, None, false), [Line::Track, Line::Empty]);
    }
}
