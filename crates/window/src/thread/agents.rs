//! The subagents that Claude starts. The main conversation shows one line for each. A click opens its own
//! conversation in the same list, and a button goes back.

use super::ThreadView;
use crate::client::Ask;
use protocol::*;
use serde_json::Value;
use ui::prelude::*;

use super::draw;

/// The height of a line of the task, which is a message of Claude.
const TASK_LINE: f32 = 22.;

impl ThreadView {
    pub(super) fn open_agent(&mut self, call: String, cx: &mut Context<Self>) {
        self.main_top = Some((self.list.logical_scroll_top(), self.list.is_following_tail()));
        self.list.set_follow_mode(FollowMode::Normal);
        self.agent = Some(call);
        self.whole_task = false;
        self.show_again(cx);
    }

    pub(super) fn close_agent(&mut self, cx: &mut Context<Self>) {
        self.agent = None;
        self.show_again(cx);
        if let Some((top, following)) = self.main_top.take() {
            self.list.scroll_to(top);
            if following {
                self.list.set_follow_mode(FollowMode::Tail);
            }
        }
    }

    fn show_again(&mut self, cx: &mut Context<Self>) {
        self.pieces.clear();
        self.list.reset(0);
        self.refresh(cx);
    }

    /// The steps of a subagent, in all the turns.
    fn agent_steps(&self, call: &str, cx: &App) -> usize {
        let Some(open) = cx.replica().open.get(&self.id) else { return 0 };
        let turns = open.turns.values();
        turns.map(|turn| open.steps_of(&turn.id).filter(|step| step.parent() == Some(call)).count()).sum()
    }

    /// The calls of the subagents that work now.
    fn running_agents(&self, cx: &App) -> Vec<String> {
        let Some(open) = cx.replica().open.get(&self.id) else { return Vec::new() };
        let steps = open.turns.values().flat_map(|turn| open.steps_of(&turn.id));
        let running = steps.filter_map(|step| match &step.body {
            StepBody::Tool(tool) if tool.verb == ToolVerb::Agent && tool.state == ToolState::Running => {
                Some(tool.call.clone())
            }
            _ => None,
        });
        running.collect()
    }

    /// The line of a subagent in the main conversation. It opens its conversation.
    pub(super) fn agent_line(&mut self, tool: &ToolStep, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let count = self.agent_steps(&tool.call, cx);
        let running = tool.state == ToolState::Running;
        let failed = tool.state == ToolState::Failed;
        let steps = if count > 1 { format!("{count} étapes") } else { format!("{count} étape") };
        let call = tool.call.clone();
        let open = cx.listener(move |this, _: &ClickEvent, _, cx| this.open_agent(call.clone(), cx));
        div()
            .id(SharedString::from(format!("agent-{}", tool.call)))
            .test_support()
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(format!("Ouvrir le sous-agent {}", tool.target))
            .tab_index(0)
            .row()
            .gap(px(8.))
            .min_h(px(24.))
            .text_color(c.text_soft)
            .cursor_pointer()
            .hover(move |s| s.text_color(c.text))
            .focus_visible(move |s| s.text_color(c.link))
            .child(icon(Icon::Layers).size(px(size::ICON_SMALL)).text_color(c.text_faint))
            .child(div().flex_none().child("Sous-agent"))
            .child(div().fill().truncate().text_color(c.text_faint).child(tool.target.clone()))
            .child(
                div()
                    .flex_none()
                    .row()
                    .gap(px(6.))
                    .type_small()
                    .text_color(if failed { c.removed } else { c.text_faint })
                    .when(running, |el| el.child(Waves::new()))
                    .child(if failed { "échec".to_string() } else { steps })
                    .child(icon(Icon::ChevronRight).size(px(size::ICON_SMALL))),
            )
            .on_click(open)
            .into_any_element()
    }

    /// The task of the subagent, above its conversation.
    pub(super) fn agent_head(&mut self, at: u32, step: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(StepBody::Tool(tool)) = self.step(at, step, cx).map(|step| step.body.clone()) else {
            return div().into_any_element();
        };
        let c = *cx.colors();
        let text = |key: &str| tool.input.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let kind = Some(text("subagent_type")).filter(|kind| !kind.is_empty());
        let task = text("prompt");
        let lines = cx.replica().settings.output_lines as usize;
        let long = draw::shown_lines(&task) > lines;
        let whole = self.whole_task;
        let fold = if whole { "Réduire" } else { "Voir toute la demande" };
        let back = cx.listener(|this, _: &ClickEvent, _, cx| this.close_agent(cx));
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.whole_task = !this.whole_task;
            this.resize(0, cx);
        });
        div()
            .col()
            .gap(px(12.))
            .child(div().row().ml(px(-12.)).child(
                Button::new("agent-back", "Retour au fil").before(Icon::ChevronLeft).quiet().small().on_click(back),
            ))
            .child(
                div()
                    .col()
                    .gap(px(2.))
                    .child(
                        div()
                            .type_small()
                            .text_color(c.text_faint)
                            .child(kind.map_or_else(|| "Sous-agent".to_string(), |kind| format!("Sous-agent {kind}"))),
                    )
                    .child(div().type_title().child(tool.target.clone())),
            )
            .child(
                div()
                    .col()
                    .gap(px(4.))
                    .child(div().type_small().text_color(c.text_faint).child("Ce que Claude lui demande"))
                    .child(
                        div()
                            .border_l_2()
                            .border_color(c.line_strong)
                            .pl(px(12.))
                            .text_color(c.text_soft)
                            .when(long && !whole, |el| el.max_h(px(lines as f32 * TASK_LINE)).overflow_hidden())
                            .child(markdown(("agent-task", step as usize), task, cx)),
                    )
                    .when(long, |el| {
                        el.child(
                            div()
                                .id("agent-task-whole")
                                .test_support()
                                .role(gpui_kit::accesskit::Role::Button)
                                .aria_expanded(whole)
                                .tab_index(0)
                                .pl(px(14.))
                                .type_small()
                                .text_color(c.text_faint)
                                .cursor_pointer()
                                .hover(move |s| s.text_color(c.text))
                                .focus_visible(move |s| s.text_color(c.link))
                                .on_click(toggle)
                                .aria_label(fold)
                                .child(fold),
                        )
                    }),
            )
            .into_any_element()
    }

    /// What the subagent gives back to the main conversation, once it ends.
    pub(super) fn agent_end(&mut self, index: usize, at: u32, step: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(found) = self.step(at, step, cx).cloned() else { return div().into_any_element() };
        let StepBody::Tool(tool) = &found.body else { return div().into_any_element() };
        let Some(output) = tool.output.as_ref().filter(|output| !output.head.trim().is_empty()) else {
            return div().into_any_element();
        };
        let c = *cx.colors();
        div()
            .col()
            .gap(px(6.))
            .child(div().type_small().text_color(c.text_faint).child("Ce qu’il rend au fil"))
            .child(self.output(index, found.id.clone(), output.head.clone(), cx))
            .into_any_element()
    }

    /// What the chip under the message says about the subagents that work now, and the first one to open.
    pub(super) fn agents_now(&self, cx: &App) -> Option<(String, String)> {
        let running = self.running_agents(cx);
        let first = running.first()?.clone();
        let text =
            if running.len() > 1 { format!("{} sous-agents", running.len()) } else { "1 sous-agent".to_string() };
        Some((text, first))
    }
}
