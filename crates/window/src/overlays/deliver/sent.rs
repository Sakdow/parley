//! A delivery that the user started: what is done, what runs, what failed and what is next.

use super::{
    Deliver,
    plan::{footer, sheet},
};
use crate::{client::Ask as _, words};
use protocol::{Delivery, DeliveryKind, DeliveryState, DeliveryStep};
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
        let Some(delivery) = self.last(cx) else { return sheet("Livraison", cx) };
        let replica = cx.replica();
        let mut names: Vec<_> = delivery.steps.iter().filter_map(|step| replica.repos.get(&step.repo)).collect();
        names.dedup_by(|a, b| a.id == b.id);
        let title = match names.as_slice() {
            [one] => format!("Livraison de {}", one.name),
            many => format!("Livraison de {}", words::count(many.len(), "repo")),
        };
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
        let body = div().id("sent-steps").col().min_h_0().overflow_y_scroll().children(rows);
        sheet(title, cx).child(body).child(self.outcome(delivery, pull, cx))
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
            .gap(px(12.))
            .pl(px(10.))
            .pr(px(4.))
            .py(px(8.))
            .child(div().w(px(size::ICON)).h(px(20.)).flex_none().row().justify_center().child(sign))
            .child(
                div()
                    .col()
                    .fill()
                    .child(div().truncate().when(waits, |el| el.text_color(c.text_faint)).child(title))
                    .when(!detail.is_empty(), |el| el.child(detail_text.child(detail))),
            )
            .children(
                url.map(|url| Button::new(("link", at), "Voir").small().after(Icon::External).on_click(open_link(url))),
            )
    }

    fn outcome(&self, delivery: &Delivery, pull: Option<SharedString>, cx: &Context<Self>) -> Div {
        let failed = delivery.steps.iter().find(|step| matches!(step.state, DeliveryState::Failed { .. }));
        let open_pull =
            pull.map(|url| Button::new("open-pull", "Ouvrir la PR").after(Icon::External).on_click(open_link(url)));
        let again = cx.listener(|this, _: &ClickEvent, window, cx| this.prepare(window, cx));
        let Some(step) = failed else {
            if delivery.is_open() {
                return footer("La livraison continue si tu fermes", cx).children(open_pull);
            }
            return footer("Tout est parti", cx)
                .child(Button::new("again", "Livrer à nouveau").quiet().on_click(again))
                .children(open_pull.map(Button::primary));
        };
        if step.kind == DeliveryKind::Follow {
            let replica = cx.replica();
            let opened = delivery.steps.iter().find(|one| one.kind == DeliveryKind::Pull && one.repo == step.repo);
            let known = opened.and_then(|opened| replica.pulls.values().find(|pull| pull.url == opened.detail));
            let fix = known.map(|known| {
                let pull = known.id.clone();
                let fix = cx.listener(move |this, _: &ClickEvent, _, cx| this.fix_checks(pull.clone(), cx));
                Button::new("ask", "Corriger").primary().on_click(fix)
            });
            return footer("La PR est ouverte", cx).children(open_pull).children(fix);
        }
        let (title, reason) = words::step(step, cx.replica());
        let text = format!("La livraison s’est arrêtée à l’étape « {title} ». Trouve la cause, sans push : {reason}");
        let ask = cx.listener(move |this, _: &ClickEvent, _, cx| this.ask_claude(text.clone(), cx));
        footer("Le reste n’est pas parti", cx)
            .child(Button::new("ask", "Demander à Claude").on_click(ask))
            .child(Button::new("again", "Reprendre").primary().on_click(again))
    }
}
