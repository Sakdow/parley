//! Claude Code, and how a new thread starts.

use super::{
    OpenMenu, SettingsPage,
    fields::Slot,
    row::{Line, choice, nearest, switch},
};
use crate::{client::Ask as _, health, thread::composer::MODELS, words};
use protocol::{ClaudeHealth, Detail, Effort, Mode};
use ui::{Place, prelude::*};

const DETAILS: [(Detail, &str); 3] = [(Detail::Normal, "Résumé"), (Detail::Detailed, "Étapes"), (Detail::Full, "Tout")];
const OUTPUT_LINES: [(u32, &str); 4] = [(6, "6"), (12, "12"), (24, "24"), (48, "48")];
const EFFORTS: [(Option<Effort>, &str); 6] = [
    (None, "Défaut"),
    (Some(Effort::Low), "Bas"),
    (Some(Effort::Medium), "Moyen"),
    (Some(Effort::High), "Haut"),
    (Some(Effort::Xhigh), "Très haut"),
    (Some(Effort::Max), "Max"),
];

/// The program that works.
fn known(claude: &ClaudeHealth) -> String {
    match (&claude.path, &claude.version) {
        (Some(path), Some(version)) => format!("Version {version}, {}", words::path(path)),
        _ => "Recherche du programme…".into(),
    }
}

impl SettingsPage {
    pub(super) fn claude(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = self.settings(cx);
        let program = self.program(cx);
        let model = settings.claude.model.as_deref();
        let mode = settings.claude.mode;
        let close = || Self::close_menu(cx);
        let models = (self.menu == Some(OpenMenu::Model))
            .then(|| floating(Place::BelowRight, self.model_menu(model, cx), close()));
        let modes =
            (self.menu == Some(OpenMenu::Mode)).then(|| floating(Place::BelowRight, self.mode_menu(mode, cx), close()));
        let open = |menu| cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_menu(menu, cx));
        [
            program,
            Line::new("Modèle d’un nouveau fil", "Tu peux le changer dans chaque fil.").control(
                div()
                    .relative()
                    .child(
                        Button::new("model", words::model(model))
                            .after(Icon::ChevronDown)
                            .on_click(open(OpenMenu::Model)),
                    )
                    .children(models),
            ),
            Line::new("Mode d’un nouveau fil", words::mode_detail(mode)).control(
                div()
                    .relative()
                    .child(
                        Button::new("mode", words::mode(mode)).after(Icon::ChevronDown).on_click(open(OpenMenu::Mode)),
                    )
                    .children(modes),
            ),
            Line::new("Effort d’un nouveau fil", "Plus d’effort fait réfléchir Claude plus longtemps.").control(
                choice("effort", &EFFORTS, settings.claude.effort, self.set(|s, effort| s.claude.effort = effort, cx)),
            ),
            Line::new("Travail de Claude dans un fil", "Ce que tu vois entre ta demande et sa réponse.")
                .control(choice("detail", &DETAILS, settings.detail, self.set(|s, detail| s.detail = detail, cx))),
            switch(
                "group-tools",
                "Regrouper les outils",
                "Les outils entre deux textes de Claude tiennent sur une ligne qui s’ouvre.",
                settings.group_tools,
                self.set(|s, on| s.group_tools = on, cx),
            ),
            Line::new("Lignes d’une sortie d’outil", "Une sortie plus longue s’ouvre en entier d’un clic.").control(
                choice(
                    "output-lines",
                    &OUTPUT_LINES,
                    nearest(&OUTPUT_LINES.map(|(value, _)| value), settings.output_lines),
                    self.set(|s, lines| s.output_lines = lines, cx),
                ),
            ),
            Line::new("Lignes d’un bloc de changements", "Un bloc plus long s’ouvre en entier d’un clic.").control(
                choice(
                    "block-lines",
                    &OUTPUT_LINES,
                    nearest(&OUTPUT_LINES.map(|(value, _)| value), settings.block_lines),
                    self.set(|s, lines| s.block_lines = lines, cx),
                ),
            ),
            Line::new("Textes envoyés à Claude", "Les reviews, les commits, les PR et les règles des outils.").control(
                Button::new("texts", "Modifier les textes")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_texts(window, cx))),
            ),
        ]
        .map(IntoElement::into_any_element)
        .into()
    }

    /// The place of the program. An empty field lets the engine find it.
    fn program(&self, cx: &mut Context<Self>) -> Line {
        let field = Field::new(self.fields.get(Slot::Binary), Slot::Binary.name()).code();
        let need = health::need(&cx.replica().claude);
        let Some(need) = need else {
            let check =
                cx.listener(|this, _: &ClickEvent, _, cx| this.health.update(cx, |health, cx| health.check(cx)));
            let check = Button::icon("claude-check", Icon::Refresh, "Vérifier à nouveau")
                .busy(self.health.read(cx).is_checking())
                .on_click(check);
            let control = div().row().gap(px(6.)).child(div().w(px(280.)).child(field)).child(check);
            return Line::new("Claude Code", known(&cx.replica().claude)).control(control);
        };
        let actions = self.health.update(cx, |health, cx| health.actions(&need, cx));
        Line::new("Claude Code", "")
            .wrong(Some(format!("{}. {}", need.title, need.detail)))
            .control(div().w(px(280.)).child(field))
            .child(actions)
    }

    fn model_menu(&self, chosen: Option<&str>, cx: &Context<Self>) -> Menu {
        let pick = self.set(|s, model: Option<&'static str>| s.claude.model = model.map(String::from), cx);
        let default = (None, "Celui des réglages de Claude Code");
        let choices = MODELS.map(|(id, detail)| (Some(id), detail));
        std::iter::once(default).chain(choices).fold(Menu::new("models").width(300.), |menu, (id, detail)| {
            let pick = pick.clone();
            menu.item(words::model(id), move |_, window, cx| pick(id, window, cx)).detail(detail).checked(id == chosen)
        })
    }

    fn mode_menu(&self, chosen: Mode, cx: &Context<Self>) -> Menu {
        let pick = self.set(|s, mode| s.claude.mode = mode, cx);
        Mode::ALL.into_iter().fold(Menu::new("modes").width(330.), |menu, mode| {
            let pick = pick.clone();
            menu.item(words::mode(mode), move |_, window, cx| pick(mode, window, cx))
                .detail(words::mode_detail(mode))
                .checked(mode == chosen)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_says_which_program_runs() {
        let claude = ClaudeHealth {
            path: Some("/bin/claude".into()),
            version: Some("2.1.3".into()),
            wanted: "2.1".into(),
            ok: true,
        };
        assert_eq!(known(&claude), "Version 2.1.3, /bin/claude");
        assert_eq!(known(&ClaudeHealth::default()), "Recherche du programme…");
    }
}
