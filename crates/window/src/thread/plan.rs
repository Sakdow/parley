//! The plan that Claude proposes in the Plan mode. Its buttons are right under it while it waits.

use super::ThreadView;
use crate::client::Ask as _;
use gpui_kit::component::text::TextViewState;
use protocol::{Answer, Command, DecisionKind, StepBody, ToolState};
use ui::prelude::*;

impl ThreadView {
    pub(super) fn proposed_plan(&mut self, at: u32, step: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(found) = self.step(at, step, cx).cloned() else { return div().into_any_element() };
        let StepBody::Tool(tool) = &found.body else { return div().into_any_element() };
        let text = tool.input.get("plan").and_then(|plan| plan.as_str()).unwrap_or_default().to_string();
        let state = self.prose.take(found.id.clone(), at, || cx.new(|cx| TextViewState::markdown(&text, cx)));
        let body = div().type_message().child(prose(&state, cx));
        let waits = self
            .decision(cx)
            .filter(|decision| matches!(&decision.kind, DecisionKind::Permission { call, .. } if *call == tool.call));
        let (tone, detail) = match (tool.state, waits.is_some()) {
            (_, true) => (Tone::Signal, "Claude attend ton accord"),
            (ToolState::Refused, _) => (Tone::Plain, "À corriger, Claude le reprend"),
            (ToolState::Running, _) => (Tone::Plain, "Plus attendu"),
            _ => (Tone::Good, "Lancé en Auto"),
        };
        let copy = CopyButton::new(SharedString::from(format!("plan-copy-{at}-{step}")), text, "Copier le plan");
        let card = StepCard::new(("plan-card", step as usize), Icon::Goal, tone, "Plan proposé")
            .detail(detail)
            .end(copy)
            .body(body);
        let Some(decision) = waits.map(|decision| decision.id.clone()) else { return card.into_any_element() };
        let accept = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let answer = Answer::Allow { always: false };
            cx.command(Command::Decide { decision: decision.clone(), answer });
        };
        let fix = cx.listener(|this, _: &ClickEvent, window, cx| this.composer.focus_handle(cx).focus(window, cx));
        card.actions([
            Button::new("plan-run", "Lancer en Auto").small().primary().key("Entrée").on_click(accept),
            Button::new("plan-fix", "Corriger le plan").small().on_click(fix),
        ])
        .note("Pour corriger, écris dans la saisie ce qu’il faut changer. Claude refait le plan.")
        .into_any_element()
    }
}
