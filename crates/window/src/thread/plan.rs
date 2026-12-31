//! The plan that Claude proposes in the Plan mode. Its buttons are right under it while it waits.

use super::ThreadView;
use crate::client::Ask as _;
use gpui_kit::component::text::TextViewState;
use protocol::{Answer, Command, DecisionKind, SendWhen, StepBody, ToolState};
use ui::prelude::*;

impl ThreadView {
    pub(super) fn proposed_plan(&mut self, at: u32, step: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(found) = self.step(at, step, cx).cloned() else { return div().into_any_element() };
        let StepBody::Tool(tool) = &found.body else { return div().into_any_element() };
        let text = tool.input.get("plan").and_then(|plan| plan.as_str()).unwrap_or_default().to_string();
        let state = self.prose.take(found.id.clone(), at, || cx.new(|cx| TextViewState::markdown(&text, cx)));
        let body = div().type_message().child(prose(&state, &text, cx));
        let waits = self
            .decision(cx)
            .filter(|decision| matches!(&decision.kind, DecisionKind::Permission { call, .. } if *call == tool.call));
        let (tone, detail) = match (tool.state, waits.is_some()) {
            (_, true) => (Tone::Signal, "Waiting for approval"),
            (ToolState::Refused, _) => (Tone::Plain, "Claude revising"),
            (ToolState::Running, _) => (Tone::Plain, "No longer pending"),
            _ => (Tone::Good, "Started in Auto"),
        };
        let copy = CopyButton::new(SharedString::from(format!("plan-copy-{at}-{step}")), text, "Copy plan");
        let card = StepCard::new(("plan-card", step as usize), Icon::Goal, tone, "Proposed plan")
            .detail(detail)
            .end(copy)
            .body(body);
        let Some(decision) = waits.map(|decision| decision.id.clone()) else {
            let words = self.refusal_of(&tool.call, cx).map(|words| {
                let words = format!("You wrote: {words}");
                result_note(words.clone(), cx).id("plan-words").test_support().aria_label(words)
            });
            return words.into_iter().fold(card, StepCard::body).into_any_element();
        };
        let accept = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let answer = Answer::Allow { always: false };
            cx.command(Command::Decide { decision: decision.clone(), answer });
        };
        let written = self.writes_here(cx);
        let fix = cx.listener(|this, _: &ClickEvent, window, cx| match this.writes_here(cx) {
            true => this.composer.update(cx, |composer, cx| composer.submit(SendWhen::Now, window, cx)),
            false => this.composer.focus_handle(cx).focus(window, cx),
        });
        let key = |button: Button, on: bool| if on { button.key("Enter") } else { button };
        card.actions([
            key(Button::new("plan-run", "Run in Auto").small().primary(), !written).on_click(accept),
            key(Button::new("plan-fix", "Fix plan").small(), written).on_click(fix),
        ])
        .note("Type what to change. Claude redoes the plan.")
        .into_any_element()
    }

    /// The words of the user who refused the call.
    fn refusal_of(&self, call: &str, cx: &App) -> Option<String> {
        cx.replica().decisions.values().find_map(|decision| match (&decision.kind, &decision.answer) {
            (DecisionKind::Permission { call: of, .. }, Some(Answer::Deny { reason })) if of == call => reason.clone(),
            _ => None,
        })
    }
}
