//! A rule that Claude proposes, or a line of a rule that is no longer true. The user corrects the text, then the
//! file goes in the repository.

use crate::{client::Ask as _, thread::finding, words};
use gpui_kit::component::input::TextareaState;
use protocol::{Answer, Command, Decision, DecisionId, DecisionKind};
use ui::prelude::*;

pub struct RuleView {
    decision: DecisionId,
    text: Entity<TextareaState>,
}

impl EventEmitter<DismissEvent> for RuleView {}

impl RuleView {
    pub fn new(decision: DecisionId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let text = match cx.replica().decisions.get(&decision).map(|decision| &decision.kind) {
            Some(DecisionKind::Rule(rule)) => rule.text.clone(),
            Some(DecisionKind::Stale(line)) => line.text.clone(),
            _ => String::new(),
        };
        cx.new(|cx| Self {
            decision,
            text: cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 16).default_value(text)),
        })
    }

    fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        cx.command(Command::Decide { decision: self.decision.clone(), answer });
        cx.emit(DismissEvent);
    }

    /// The title, the reason, where the text goes, and what the main button says.
    fn texts(decision: &Decision, cx: &App) -> Option<(String, String, String, &'static str)> {
        match &decision.kind {
            DecisionKind::Rule(rule) => {
                let repo = cx.replica().repos.get(&rule.repo).map(|repo| repo.name.as_str()).unwrap_or_default();
                let place = [repo, &rule.folder].join("/");
                let place = place.trim_matches('/');
                let covers = format!("{}, covers {}", rule.path, words::count(rule.covers as usize, "file"));
                let when = format!("Claude reads it each time it opens a file of {place}.");
                let reason = [rule.reason.trim(), &when].join(" ");
                Some((format!("Remember this for {place}?"), reason.trim().into(), covers, "Add rule"))
            }
            DecisionKind::Stale(line) => {
                let place = format!("{}, line {}", line.path, line.line);
                Some(("Outdated rule".into(), sentence(&finding(&line.finding)), place, "Fix line"))
            }
            _ => None,
        }
    }
}

fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).chain(['.']).collect()).unwrap_or_default()
}

impl Focusable for RuleView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.focus_handle(cx)
    }
}

impl Render for RuleView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let texts = cx.replica().decisions.get(&self.decision).and_then(|decision| Self::texts(decision, cx));
        let (title, reason, place, save) = texts.unwrap_or_default();
        let decline = cx.listener(|this, _: &ClickEvent, _, cx| this.answer(Answer::Dismiss, cx));
        let accept = cx.listener(|this, _: &ClickEvent, _, cx| {
            let text = this.text.read(cx).value().to_string();
            this.answer(Answer::SaveRule { text }, cx);
        });
        let content = vec![
            dialog_text(text_area(&self.text, "Rule text"), cx).into_any_element(),
            dialog_note(reason, cx).into_any_element(),
            faint_line(place, cx).pt(px(4.)).into_any_element(),
        ];
        let acts = vec![
            Button::new("refuse", "Decline").quiet().on_click(decline).into_any_element(),
            Button::new("save", save).primary().on_click(accept).into_any_element(),
        ];
        dialog("rule-view", title, 480., content, acts, cx)
    }
}
