//! A delivery that the user started: what is done, what runs, what failed and what is next.

use super::{
    Deliver,
    plan::{footer, sheet},
};
use crate::{client::Ask as _, panel::pull::info::check_mark, words};
use protocol::{CheckState, Delivery, DeliveryKind, DeliveryState, DeliveryStep};
use ui::prelude::*;

/// The address of the pull request, after the forge opened it.
fn link(step: &DeliveryStep) -> Option<SharedString> {
    let opened = step.kind == DeliveryKind::Pull && step.state == DeliveryState::Done;
    let checks = step.kind == DeliveryKind::Follow && step.detail.starts_with("http");
    (opened || checks).then(|| step.detail.clone().into())
}

fn open_link(url: SharedString) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, _, cx| cx.open_url(&url)
}

impl Deliver {
    pub(super) fn sent(&self, cx: &Context<Self>) -> Stateful<Div> {
        let Some(delivery) = self.last(cx) else { return sheet("Shipping", cx) };
        let replica = cx.replica();
        let mut names: Vec<_> = delivery.steps.iter().filter_map(|step| replica.repos.get(&step.repo)).collect();
        names.dedup_by(|a, b| a.id == b.id);
        let title = match names.as_slice() {
            [one] => one.name.clone(),
            many => words::count(many.len(), "repo"),
        };
        let has_left = |step: &DeliveryStep| step.kind == DeliveryKind::Follow || step.state == DeliveryState::Done;
        let over = delivery.steps.iter().all(has_left);
        let title = format!("{} {title}", if over { "Shipped to" } else { "Shipping to" });
        let pulls: Vec<_> = delivery.steps.iter().filter(|step| step.kind == DeliveryKind::Pull).collect();
        let pull = match pulls.as_slice() {
            [one] => link(one),
            _ => None,
        };
        let rows = delivery.steps.iter().enumerate().map(|(at, step)| {
            let (title, detail) = words::step(step, replica);
            let url = link(step).filter(|_| pull.is_none() || step.kind == DeliveryKind::Follow);
            Self::sent_step(at, step, title, detail, url, cx)
        });
        let rows: Vec<_> = rows.collect();
        let body = div().col().children(rows);
        sheet(title, cx).child(sheet_body("sent-steps", &self.scroll, body, cx)).child(self.outcome(delivery, pull, cx))
    }

    fn sent_step(
        at: usize,
        step: &DeliveryStep,
        title: String,
        detail: String,
        url: Option<SharedString>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let waits = step.state == DeliveryState::Waiting;
        let sign = match step.state {
            DeliveryState::Waiting => Dot::new(Tone::Faint).hollow().into_any_element(),
            DeliveryState::Running if step.kind == DeliveryKind::Follow => {
                let (mark, color) = check_mark(CheckState::Pending, cx);
                icon(mark).text_color(color).into_any_element()
            }
            DeliveryState::Running => Waves::new().into_any_element(),
            DeliveryState::Done => icon(Icon::Check).text_color(c.added).into_any_element(),
            DeliveryState::Failed { .. } => icon(Icon::Warning).text_color(c.removed).into_any_element(),
        };
        let failed = matches!(step.state, DeliveryState::Failed { .. });
        let detail_text = div().text_color(if failed { c.text_soft } else { c.text_faint });
        let detail_text = match step.kind {
            _ if failed => detail_text.type_code().line_clamp(6),
            DeliveryKind::Commit | DeliveryKind::Push | DeliveryKind::Parent if !waits => {
                detail_text.type_code().truncate()
            }
            _ => detail_text.type_small(),
        };
        div()
            .id(("sent", at))
            .test_support()
            .aria_label(words::join([title.clone(), detail.clone()]))
            .flex()
            .items_start()
            .gap(px(11.))
            .py(px(6.))
            .child(div().w(px(size::ICON)).h(px(20.)).flex_none().row().justify_center().child(sign))
            .child(
                div()
                    .col()
                    .fill()
                    .child(div().truncate().when(waits, |el| el.text_color(c.text_faint)).child(title))
                    .when(!detail.is_empty(), |el| el.child(detail_text.child(detail))),
            )
            .children(
                url.map(|url| Button::new(("link", at), "View").small().after(Icon::External).on_click(open_link(url))),
            )
    }

    fn outcome(&self, delivery: &Delivery, pull: Option<SharedString>, cx: &Context<Self>) -> Div {
        let failed = delivery.steps.iter().find(|step| matches!(step.state, DeliveryState::Failed { .. }));
        let open_pull =
            pull.map(|url| Button::new("open-pull", "Open PR").after(Icon::External).on_click(open_link(url)));
        let again = cx.listener(|this, _: &ClickEvent, window, cx| this.prepare(window, cx));
        let Some(step) = failed else {
            if delivery.is_sending() {
                return footer("Keeps running if you close", cx).children(open_pull);
            }
            return footer(if delivery.is_open() { "Checks still run" } else { "All shipped" }, cx)
                .child(Button::new("again", "Ship again").quiet().on_click(again))
                .children(open_pull);
        };
        if step.kind == DeliveryKind::Follow {
            let replica = cx.replica();
            let opened = delivery.steps.iter().find(|one| one.kind == DeliveryKind::Pull && one.repo == step.repo);
            let known = opened.and_then(|opened| replica.pulls.values().find(|pull| pull.url == opened.detail));
            let fix = known.map(|known| {
                let pull = known.id.clone();
                let fix = cx.listener(move |this, _: &ClickEvent, _, cx| this.fix_checks(pull.clone(), cx));
                Button::new("ask", "Fix").primary().on_click(fix)
            });
            return footer("PR opened", cx).children(open_pull).children(fix);
        }
        let (title, reason) = words::step(step, cx.replica());
        let text = format!("Shipping stopped at “{title}”. Find the cause, without a push: {reason}");
        let ask = cx.listener(move |this, _: &ClickEvent, _, cx| this.ask_claude(text.clone(), cx));
        footer("The rest did not ship", cx)
            .child(Button::new("ask", "Ask Claude").on_click(ask))
            .child(Button::new("again", "Resume").primary().on_click(again))
    }
}
