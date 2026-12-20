//! Where an error comes from, as the study or the user says it, and the way to say the opposite.

use super::{FaultsPage, correction::fact, facts};
use crate::client::Ask as _;
use gpui_kit::TestSupportExt as _;
use protocol::{Command, Fault, FaultId, FaultState};
use ui::prelude::*;

impl FaultsPage {
    pub(super) fn verdict(&self, fault: &Fault, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let verdict = fault.verdict.as_ref();
        let is_app = verdict.map(|verdict| verdict.app).or(fault.last.crash.then_some(true));
        let origin = match is_app {
            Some(true) => Tag::new("Erreur de l’app").tone(Tone::Bad),
            Some(false) => Tag::new("Pas une erreur de l’app"),
            None => Tag::new("Pas encore classée").tone(Tone::Faint),
        };
        let label = verdict.filter(|verdict| !verdict.by_user).and_then(|_| facts::label(fault));
        let by = verdict.map(|verdict| match verdict.by_user {
            true => "Classée par toi".to_string(),
            false => format!("Classée par l’étude le {}", facts::when(verdict.at, cx.zone())),
        });
        let head = div()
            .row()
            .flex_wrap()
            .gap(px(8.))
            .child(origin)
            .children(label.map(|label| Tag::new(label.to_string())))
            .children(by.map(|by| div().type_small().text_color(c.text_faint).child(by)));
        // The correction already gives the cause of an error of the app.
        let says = verdict.filter(|verdict| !verdict.app || fault.cure.is_none());
        let cause = says.map(|verdict| verdict.cause.trim()).filter(|cause| !cause.is_empty());
        let advice = says.map(|verdict| verdict.advice.trim()).filter(|advice| !advice.is_empty());
        let waits = (verdict.is_none() && !fault.last.crash).then(|| {
            let text = "L’étude dit si l’erreur vient du code de l’app ou d’ailleurs : un dossier déplacé, le réseau, une valeur.";
            div().text_color(c.text_faint).child(text)
        });
        div()
            .id("verdict")
            .test_support()
            .col()
            .child(page_section("Origine", cx))
            .child(
                div()
                    .col()
                    .gap(px(10.))
                    .child(head)
                    .children(waits)
                    .children(cause.map(|cause| fact("Cause", markdown("verdict-cause", cause.to_string(), cx), cx)))
                    .children(advice.map(|advice| fact("À faire", markdown("advice", advice.to_string(), cx), cx)))
                    .children(self.classify(fault, is_app, cx)),
            )
            .into_any_element()
    }

    /// The buttons under the verdict. The verdict of the user stays when the error comes back.
    fn classify(&self, fault: &Fault, is_app: Option<bool>, cx: &mut Context<Self>) -> Option<Div> {
        if matches!(fault.state, FaultState::Fixed | FaultState::Fixing) {
            return None;
        }
        let button = |id: &'static str, label: &'static str, app: bool, cx: &mut Context<Self>| {
            let fault = fault.id.clone();
            let click = cx.listener(move |this, _: &ClickEvent, _, cx| this.classify_as(&fault, app, cx));
            (is_app != Some(app)).then(|| Button::new(id, label).small().on_click(click))
        };
        let app = button("is-app", "C’est une erreur de l’app", true, cx);
        let outside = button("is-outside", "Ce n’est pas une erreur de l’app", false, cx);
        Some(div().row().flex_wrap().gap(px(6.)).mt(px(4.)).children(app).children(outside))
    }

    fn classify_as(&self, fault: &FaultId, app: bool, cx: &mut Context<Self>) {
        cx.command(Command::ClassifyFault { fault: fault.clone(), app });
    }
}
