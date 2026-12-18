//! The name, the mark and the build of the app, and its next version.

use super::SettingsPage;
use crate::client::Ask as _;
use ui::prelude::*;

impl SettingsPage {
    pub(super) fn about(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            div().flex().py(px(14.)).child(Wordmark::new(44.)).into_any_element(),
            fact("Version", ::link::BUILD, cx).into_any_element(),
            fact("Mises à jour", updates(cx), cx).into_any_element(),
            div()
                .pt(px(12.))
                .text_color(cx.colors().text_soft)
                .child("Deux voix qui se croisent : la tienne à gauche, celle de Claude à droite.")
                .into_any_element(),
        ]
    }
}

/// The engine of an installed app puts a new version beside the current one. The next launch opens it.
fn updates(cx: &App) -> String {
    let Some(install) = ::link::Install::here() else { return "Aucune, cette copie n’est pas installée".into() };
    if ::link::release_number(::link::BUILD).is_none() {
        return "Aucune pour une version construite ici".into();
    }
    let settings = &cx.replica().settings.update;
    match install.current() {
        Some(next) if next != ::link::BUILD => format!("La version {next} s’ouvre au prochain lancement"),
        _ if settings.check_hours == 0 || settings.repo.is_empty() => "Coupées dans les réglages".into(),
        _ => "Automatiques".into(),
    }
}
