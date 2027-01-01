//! The summary of the context. While Claude writes it, a line reads the conversation again and the user goes on. Then a
//! card stands for the messages that Claude has only in short.

use super::{
    ThreadView,
    pieces::{Piece, messages},
};
use crate::{client::Ask as _, words};
use protocol::{Command, StepBody, TurnState};
use std::time::Duration;
use ui::{
    pixel::{PACKS, TextLine, packs_into, reads_again},
    prelude::*,
};

/// The first letters of a message that the card shows.
const SHORT: usize = 400;
/// The height of a line of a message, and of a line of work.
const TEXT: f32 = 24.;
const LINE: f32 = 28.;

impl ThreadView {
    /// The turn that summarizes now.
    pub(super) fn summarizes(&self, cx: &App) -> Option<u32> {
        let open = cx.replica().open.get(&self.id)?;
        let running = open.turns.values().rev().find(|turn| turn.state == TurnState::Running)?;
        running.summarizes().then_some(running.index)
    }

    /// What Claude does over the message box, since when, and the button that stops it.
    pub(super) fn summary_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.summarizes(cx).filter(|_| self.part.as_ref().is_none_or(|part| part.here))?;
        let open = cx.replica().open.get(&self.id)?;
        let started = open.turns.get(&at)?.started_at;
        // The message that asks for the summary is not one of them.
        let count = messages(&self.pieces).saturating_sub(1);
        let text = match count {
            0 => "Claude summarizes the conversation".to_string(),
            _ if open.more => "Claude summarizes the conversation".to_string(),
            count => format!("Claude summarizes {}", words::count(count, "message")),
        };
        let stop = Command::Stop { thread: self.id.clone() };
        let stop = move |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(stop.clone());
        let line = Banner::new("summarizes", text.clone())
            .name(text)
            .mark(Waves::new().size(size::ICON))
            .detail("You can read and write in the meantime")
            .child(Clock::new("summary-clock", move |cx| minutes(cx.now().since(started))))
            .child(Button::new("stop-summary", "Stop").small().quiet().on_click(stop));
        Some(line.into_any_element())
    }

    /// The line that reads the visible messages again.
    pub(super) fn reading(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.summarizes(cx)?;
        let this = cx.weak_entity();
        let lines =
            move |_: &Window, cx: &App| this.upgrade().map(|this| this.read(cx).visible_lines(cx)).unwrap_or_default();
        reads_again("reads", lines, window, cx)
    }

    /// The lines of text that the user sees, from the places of the pieces. The last line of a text is shorter.
    fn visible_lines(&self, cx: &App) -> Vec<TextLine> {
        let shown = self.list.viewport_bounds();
        let first = self.list.logical_scroll_top().item_ix;
        let margin = if self.is_beside() { 20. } else { 24. };
        let mut lines = Vec::new();
        for (index, piece) in self.pieces.iter().enumerate().skip(first) {
            let Some(bounds) = self.list.bounds_for_item(index) else { break };
            if bounds.top() > shown.bottom() {
                break;
            }
            let room = f32::from(bounds.size.width) - 2. * margin;
            let wide = room.min(size::TALK);
            let left = f32::from(bounds.left()) + margin + (room - wide) / 2.;
            let (top, high) = (f32::from(bounds.top()), f32::from(bounds.size.height));
            let below = if index + 1 == self.pieces.len() { 12. } else { 16. };
            let above = if index == 0 { 20. } else { 0. };
            let (height, width, left) = match piece {
                Piece::You { turn, .. } => {
                    let letters = self.turn(*turn, cx).map_or(0, |turn| turn.text.chars().count());
                    let width = (letters as f32 * 7.6).min(wide * 0.8 - 28.);
                    (TEXT, width, left + wide - width - 14.)
                }
                Piece::Say { .. } | Piece::Live { .. } => (TEXT, wide, left),
                _ => (LINE, wide * 0.4, left + 28.),
            };
            let inner = high - above - below;
            let count = ((inner / height).round() as usize).max(1);
            let start = top + above + (inner - count as f32 * height) / 2.;
            lines.extend((0..count).map(|at| {
                let part = if at + 1 == count && count > 1 { 0.45 } else { 1. };
                TextLine { x: left, y: start + at as f32 * height + 4., width: width * part, height: height - 8. }
            }));
        }
        let (top, bottom) = (f32::from(shown.top()), f32::from(shown.bottom()));
        lines.retain(|line| line.y + line.height > top && line.y < bottom);
        lines
    }

    /// Computes the pieces again after news. The messages that go away fall into their summary.
    pub(super) fn refresh_with(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_folded = |this: &Self| matches!(this.pieces.first(), Some(Piece::Summary { shown: false, .. }));
        let lines = (self.was_reading && !is_folded(self)).then(|| self.visible_lines(cx));
        self.was_reading = self.summarizes(cx).is_some();
        let was_open = self.is_branch_open();
        self.refresh(cx);
        if was_open && !self.is_branch_open() {
            self.merge_branch(window, cx);
        }
        if let Some(lines) = lines.filter(|lines| !lines.is_empty() && is_folded(self)) {
            self.summary_comes = Some(cx.background_executor().now());
            let card = self.pieces.first().and_then(|piece| match piece {
                Piece::Summary { turn, .. } => Some(self.summary_place(*turn)),
                _ => None,
            });
            packs_into(&lines, SummaryCard::spots(&card.unwrap_or_default()), window, cx);
        }
    }

    /// The older messages do not load for a card that stands for them.
    pub(super) fn is_summarized(&self) -> bool {
        matches!(self.pieces.first(), Some(Piece::Summary { shown: false, .. }))
    }

    pub(super) fn summary_card(
        &mut self,
        at: u32,
        count: Option<usize>,
        shown: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(open) = cx.replica().open.get(&self.id) else { return gpui_kit::Empty.into_any_element() };
        let title = match count {
            Some(count) => format!("Summary of {}", words::count(count, "message")),
            None => "Summary of the conversation".to_string(),
        };
        let mut card = SummaryCard::new(("summary", at as usize), title);
        if !shown {
            let first = open.turns.values().find(|turn| turn.origin.calls_claude() && !turn.text.is_empty());
            let before = open.turns.range(..at).rev();
            let last = before.flat_map(|(_, turn)| open.steps_of(&turn.id).collect::<Vec<_>>().into_iter().rev());
            let last = last.filter(|step| step.parent().is_none()).find_map(|step| match &step.body {
                StepBody::Say { text, .. } => Some(text.as_str()),
                _ => None,
            });
            let first = first.filter(|turn| turn.index < at).map(|turn| turn.text.as_str());
            card = card.said("You asked", short(first)).said("Claude", short(last));
        }
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
            if !this.unfolded.remove(&at) {
                this.unfolded.insert(at);
                this.list.pause_following_tail();
            }
            this.refresh(cx);
        });
        let label = if shown { "Hide the messages" } else { "Show the messages" };
        let card = card.action(Button::new(("show-messages", at as usize), label).small().quiet().on_click(toggle));
        card.place(self.summary_place(at)).into_any_element()
    }

    fn summary_place(&self, at: u32) -> String {
        format!("summary-{}-{at}", self.id)
    }

    /// How much of the page shows while the messages make their summary.
    pub(super) fn summary_shows(&mut self, window: &Window, cx: &App) -> f32 {
        let Some(since) = self.summary_comes.filter(|_| !motion::is_still(cx)) else { return 1. };
        let part = cx.background_executor().now().duration_since(since).as_secs_f32() / PACKS;
        if part >= 1. {
            self.summary_comes = None;
            return 1.;
        }
        window.request_animation_frame();
        ((part - 0.86) / 0.14).max(0.)
    }
}

/// The start of a message, without its marks.
fn short(text: Option<&str>) -> String {
    let text = text.unwrap_or_default().trim();
    let line = text.split("\n\n").next().unwrap_or_default().replace('\n', " ");
    let line = line.trim_start_matches(['#', ' ']).replace("**", "").replace('`', "");
    line.chars().take(SHORT).collect()
}

fn minutes(time: Duration) -> String {
    format!("{}:{:02}", time.as_secs() / 60, time.as_secs() % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_has_the_first_words_of_a_message() {
        assert_eq!(short(Some("## Retry the **hold**\nafter `409`\n\nMore")), "Retry the hold after 409");
        assert_eq!(short(None), "");
        assert_eq!(short(Some(&"é".repeat(2_000))).chars().count(), SHORT);
    }

    #[test]
    fn a_wait_has_minutes_and_seconds() {
        assert_eq!(minutes(Duration::from_secs(2)), "0:02");
        assert_eq!(minutes(Duration::from_secs(75)), "1:15");
    }
}
