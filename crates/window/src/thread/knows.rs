//! The line under the message box: what Claude knows, the agents, Remote Control, the plan and the context.

use super::ThreadView;
use crate::{
    client::Ask as _,
    go::{self, Overlay, Target},
};
use ui::prelude::*;

impl ThreadView {
    pub(super) fn knows(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let is_broken = self.broken_tool;
        let fill = self.thread(cx).and_then(|thread| thread.fill).map(|fill| fill.percent());
        let agents = self.agents_now(cx);
        let plan = self.plan_count(cx);
        let plan_open = self.plan_open();
        foot_line()
            .child(
                foot_item("knows", cx)
                    .aria_label(if is_broken { "Claude’s context, a tool failed" } else { "Claude’s context" })
                    .min_w_0()
                    .child(icon(Icon::Layers).size(px(size::ICON_SMALL)))
                    .when(is_broken, |el| el.text_color(c.removed))
                    .child(whole_label(if is_broken { "A tool failed" } else { "Claude’s context" }))
                    .on_click(go::open(Overlay::Tray)),
            )
            .children(agents.map(|text| {
                foot_item("agents", cx)
                    .aria_label(format!("{text} working, show the agents"))
                    .flex_none()
                    .child(Waves::new())
                    .child(text)
                    .on_click(go::go(Target::Team))
            }))
            // Remote Control, the plan and the context sit on the right, wherever the chip of the agents is.
            .children(self.remote_item(foot_item("remote", cx).ml_auto().flex_none(), cx))
            .children(plan.map(|(done, all)| {
                let verb = if plan_open { "Hide" } else { "View" };
                foot_item("plan-toggle", cx)
                    .aria_label(format!("Plan, {done} of {all} steps done"))
                    .aria_expanded(plan_open)
                    .flex_none()
                    .when(plan_open, |el| el.bg(c.raised).text_color(c.text))
                    .tooltip(tip(format!("{verb} plan")))
                    .child(icon(Icon::Goal).size(px(size::ICON_SMALL)))
                    .child(format!("{done} / {all}"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_plan(cx)))
            }))
            .children(fill.map(|percent| {
                let full = percent >= cx.replica().settings.alerts.context;
                foot_item("fill", cx)
                    .aria_label(format!("Thread context {percent}% full"))
                    .flex_none()
                    .when(full, |el| el.text_color(c.signal_text))
                    .child(icon(Icon::Gauge).size(px(size::ICON_SMALL)))
                    .child(format!("Context {percent}%"))
                    .on_click(go::open(Overlay::Tray))
            }))
    }
}
