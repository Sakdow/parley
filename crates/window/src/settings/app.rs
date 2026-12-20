//! When the app calls the user, how it looks, and the session that repairs it.

use super::{
    SettingsPage,
    row::{Line, choice, nearest, switch},
};
use crate::{client::Ask as _, faults::link, go, words};
use protocol::{Command, Maintainer, Notify, Settings, ThemeChoice};
use ui::prelude::*;

const THEMES: [(ThemeChoice, &str); 3] =
    [(ThemeChoice::Dark, "Sombre"), (ThemeChoice::Light, "Clair"), (ThemeChoice::System, "Système")];
const CONTRASTS: [(u32, &str); 4] = [(85, "Doux"), (100, "Normal"), (115, "Fort"), (130, "Maximal")];
const SIZES: [(u32, &str); 4] = [(92, "Petit"), (100, "Normal"), (108, "Grand"), (116, "Très grand")];
const PER_HOUR: [(u32, &str); 3] = [(2, "2"), (6, "6"), (12, "12")];

fn hundredths(value: f32) -> u32 {
    (value * 100.).round() as u32
}

fn closest(values: &[(u32, &str)], now: u32) -> u32 {
    let values: Vec<u32> = values.iter().map(|(value, _)| *value).collect();
    nearest(&values, now)
}

impl SettingsPage {
    /// A listener that changes one field.
    pub(super) fn set<T: 'static>(
        &self,
        put: impl Fn(&mut Settings, T) + Clone + 'static,
        cx: &Context<Self>,
    ) -> impl Fn(T, &mut Window, &mut App) + Clone + 'static {
        let this = cx.weak_entity();
        move |value, _, cx| {
            let put = put.clone();
            let _ = this.update(cx, |this, cx| this.change(|settings| put(settings, value), cx));
        }
    }

    pub(super) fn notify(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Notify { pull_arrived, messages_ready, remarks, decisions, turns } = self.settings(cx).notify;
        [
            switch(
                "pull-arrived",
                "Une PR attend ta review",
                "La notification propose de lancer la review ou d’ouvrir la PR.",
                pull_arrived,
                self.set(|s, on| s.notify.pull_arrived = on, cx),
            ),
            switch(
                "messages-ready",
                "Les messages d’une review sont prêts",
                "Claude a fini de relire. Rien n’est encore envoyé.",
                messages_ready,
                self.set(|s, on| s.notify.messages_ready = on, cx),
            ),
            switch(
                "remarks",
                "Une de tes PR reçoit une remarque",
                "La notification ouvre un fil pour la traiter.",
                remarks,
                self.set(|s, on| s.notify.remarks = on, cx),
            ),
            switch(
                "decisions",
                "Claude pose une question",
                "Seulement quand aucune fenêtre de l’app n’est devant toi.",
                decisions,
                self.set(|s, on| s.notify.decisions = on, cx),
            ),
            switch(
                "turns",
                "Un fil a fini ce que tu as demandé",
                "Avec les fichiers à relire. Un clic ouvre le fil.",
                turns,
                self.set(|s, on| s.notify.turns = on, cx),
            ),
        ]
        .map(IntoElement::into_any_element)
        .into()
    }

    pub(super) fn look(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = self.settings(cx);
        let contrast = closest(&CONTRASTS, hundredths(settings.contrast));
        let text = closest(&SIZES, hundredths(settings.text_size));
        [
            Line::new("Thème", "Système suit le réglage de ton bureau.").control(choice(
                "theme",
                &THEMES,
                settings.theme,
                self.set(|s, theme| s.theme = theme, cx),
            )),
            Line::new("Contraste", "Écarte les gris les uns des autres.").control(choice(
                "contrast",
                &CONTRASTS,
                contrast,
                self.set(|s, value: u32| s.contrast = value as f32 / 100., cx),
            )),
            Line::new("Taille du texte", "Le texte change. La place des lignes reste la même.").control(choice(
                "text-size",
                &SIZES,
                text,
                self.set(|s, value: u32| s.text_size = value as f32 / 100., cx),
            )),
        ]
        .map(IntoElement::into_any_element)
        .into()
    }

    pub(super) fn faults(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(Maintainer { on, source, per_hour, .. }) = self.settings(cx).maintainer else {
            return vec![
                Line::new(
                    "Aucune session liée",
                    "Donne le dossier du code de l’app. Claude y étudie chaque erreur et propose une correction.",
                )
                .control(Button::new("link", "Lier une session").on_click(|_, _, cx| link::pick_source(cx)))
                .into_any_element(),
            ];
        };
        let off = |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(Command::UnlinkMaintainer);
        let folder = words::path(&source);
        let maintainer = |settings: &mut Settings, change: &dyn Fn(&mut Maintainer)| {
            if let Some(maintainer) = &mut settings.maintainer {
                change(maintainer);
            }
        };
        [
            switch(
                "maintain",
                "Étudier les erreurs de l’app",
                "Claude lit le code et propose. Rien ne change sans ton accord.",
                on,
                self.set(move |s, on| maintainer(s, &|m| m.on = on), cx),
            ),
            Line::new("Études par heure", "Au plus. Chaque étude compte dans tes limites.").control(choice(
                "per-hour",
                &PER_HOUR,
                closest(&PER_HOUR, per_hour),
                self.set(move |s, count| maintainer(s, &|m| m.per_hour = count), cx),
            )),
            Line::new("Dossier du code", folder)
                .control(Button::new("source", "Changer de dossier").on_click(|_, _, cx| link::pick_source(cx))),
            Line::new("Session liée", "Délier garde la liste des erreurs. Claude arrête de les étudier.").control(
                div()
                    .row()
                    .gap(px(4.))
                    .child(Button::new("unlink", "Délier").quiet().on_click(off))
                    .child(Button::new("see-faults", self.fault_count(cx)).on_click(go::go(go::Target::Faults(None)))),
            ),
        ]
        .map(IntoElement::into_any_element)
        .into()
    }

    fn fault_count(&self, cx: &App) -> String {
        let faults = cx.replica().faults.values().filter(|fault| fault.state.is_open());
        match faults.count() {
            0 => "Voir la page".into(),
            count => format!("Voir {}", words::count(count, "erreur")),
        }
    }
}
