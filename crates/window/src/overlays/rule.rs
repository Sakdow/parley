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
            text: cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 16).default_value(text)),
        })
    }

    fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        cx.command(Command::Decide { decision: self.decision.clone(), answer });
        cx.emit(DismissEvent);
    }

    /// The title, the reason, where the text goes, and what the main button says.
    fn texts(decision: &Decision) -> Option<(String, String, String, &'static str)> {
        match &decision.kind {
            DecisionKind::Rule(rule) => {
                let folder = if rule.folder.is_empty() { "tout le repo" } else { rule.folder.as_str() };
                let covers = format!("{}, lue pour {}", rule.path, words::count(rule.covers as usize, "fichier"));
                Some((format!("Règle pour {folder}"), rule.reason.clone(), covers, "Ajouter la règle"))
            }
            DecisionKind::Stale(line) => {
                let place = format!("{}, ligne {}", line.path, line.line);
                Some(("Consigne à corriger".into(), sentence(&finding(&line.finding)), place, "Corriger la ligne"))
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
        let c = *cx.colors();
        let texts = cx.replica().decisions.get(&self.decision).and_then(Self::texts);
        let (title, reason, place, save) = texts.unwrap_or_default();
        div()
            .id("rule-view")
            .floating(cx)
            .col()
            .w(px(600.))
            .child(
                div()
                    .col()
                    .gap(px(2.))
                    .px(px(16.))
                    .pt(px(14.))
                    .child(div().type_title().child(title))
                    .child(div().text_color(c.text_soft).child(reason)),
            )
            .child(
                div()
                    .mx(px(12.))
                    .mt(px(12.))
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(c.pane)
                    .border_1()
                    .border_color(c.line_strong)
                    .child(text_area(&self.text, "Texte de la règle")),
            )
            .child(div().px(px(16.)).pt(px(6.)).type_small().text_color(c.text_faint).truncate().child(place))
            .child(
                div()
                    .row()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(12.))
                    .child(div().fill())
                    .child(
                        Button::new("refuse", "Refuser")
                            .quiet()
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.answer(Answer::Dismiss, cx))),
                    )
                    .child(Button::new("save", save).primary().on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let text = this.text.read(cx).value().to_string();
                        this.answer(Answer::SaveRule { text }, cx);
                    }))),
            )
    }
}
