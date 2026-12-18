//! The forge, and how Claude writes a review.

use super::{
    OpenMenu, SettingsPage,
    fields::Slot,
    row::{Line, choice, nearest, switch},
};
use crate::client::Ask as _;
use protocol::{Command, ReviewSettings};
use ui::{Place, prelude::*};

const POLLS: [(u32, &str); 2] = [(60, "Chaque minute"), (300, "Toutes les 5 minutes")];
const HOLDS: [(u32, &str); 4] = [(0, "Aucun"), (5, "5 s"), (10, "10 s"), (30, "30 s")];
const LAST: &str = "Le dernier utilisé sur ce repo";

impl SettingsPage {
    pub(super) fn reviews(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = self.settings(cx);
        let ReviewSettings { language, conventional, short, hold_secs, apart, .. } = settings.review.clone();
        let english = language == "en";
        let chosen = settings.review.objective.as_deref();
        let objective = self.objectives.iter().find(|known| Some(known.key.as_str()) == chosen);
        let menu = (self.menu == Some(OpenMenu::Objective))
            .then(|| floating(Place::BelowRight, self.objective_menu(chosen, cx), Self::close_menu(cx)));
        let open = cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_menu(OpenMenu::Objective, cx));
        [
            Line::new("Chercher les nouvelles PR", "L’app interroge la forge, même quand la fenêtre est fermée.")
                .control(choice(
                    "poll",
                    &POLLS,
                    nearest(&[60, 300], settings.forge.poll_secs),
                    self.set(|s, secs| s.forge.poll_secs = secs, cx),
                )),
            Line::new("Objectif proposé pour une nouvelle PR", "Tu peux le changer avant de lancer.").control(
                div()
                    .relative()
                    .child(
                        Button::new("objective", objective.map_or(LAST.to_string(), |known| known.title.clone()))
                            .after(Icon::ChevronDown)
                            .on_click(open),
                    )
                    .children(menu),
            ),
            self.token_line(settings.forge.has_token, cx),
            Line::new("Adresse de la forge", "L’app y lit les PR et y envoie tes messages.")
                .wrong(self.wrong(Slot::Forge))
                .control(div().w(px(280.)).child(Field::new(self.fields.get(Slot::Forge), Slot::Forge.name()))),
            switch(
                "apart",
                "Conversations de review à part",
                "Elles restent dans la page Reviews, pas dans la liste de tes fils.",
                apart,
                self.set(|s, on| s.review.apart = on, cx),
            ),
            Line::new("Délai avant un envoi", "Tu peux encore annuler pendant ce temps.").control(choice(
                "hold",
                &HOLDS,
                nearest(&[0, 5, 10, 30], hold_secs),
                self.set(|s, secs| s.review.hold_secs = secs, cx),
            )),
            Line::new("Langue des messages", "Claude écrit sur la forge dans cette langue.").control(choice(
                "language",
                &[(false, "Français"), (true, "Anglais")],
                english,
                self.set(|s, english| s.review.language = if english { "en" } else { "fr" }.into(), cx),
            )),
            switch(
                "short",
                "Messages courts",
                "Une idée par message. La longueur est dans le texte de la review.",
                short,
                self.set(|s, on| s.review.short = on, cx),
            ),
            switch(
                "conventional",
                "Type au début du message",
                "Par exemple « issue (blocking): » ou « question: ».",
                conventional,
                self.set(|s, on| s.review.conventional = on, cx),
            ),
            Line::new("Repos masqués", "Leurs PR ne viennent plus dans la page Reviews.")
                .wrong(self.wrong(Slot::Hidden))
                .child(self.words(Slot::Hidden, &settings.forge.muted, cx)),
        ]
        .map(IntoElement::into_any_element)
        .into()
    }

    fn objective_menu(&self, chosen: Option<&str>, cx: &Context<Self>) -> Menu {
        let pick = self.set(|s, key: Option<String>| s.review.objective = key, cx);
        let last = pick.clone();
        let first = Menu::new("objectives")
            .width(330.)
            .item(LAST, move |_, window, cx| last(None, window, cx))
            .detail("Sinon, la relecture générale")
            .checked(chosen.is_none());
        let hidden = &self.settings(cx).review.hidden;
        self.objectives.iter().filter(|known| !hidden.contains(&known.key)).fold(first, |menu, known| {
            let (pick, key) = (pick.clone(), known.key.clone());
            menu.item(known.title.clone(), move |_, window, cx| pick(Some(key.clone()), window, cx))
                .detail(known.detail.clone())
                .checked(chosen == Some(known.key.as_str()))
        })
    }

    fn token_line(&self, has: bool, cx: &mut Context<Self>) -> Line {
        let open = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.token = true;
            this.fields.get(Slot::Token).focus_handle(cx).focus(window, cx);
            cx.notify();
        });
        let line = Line::new(
            "Accès à la forge",
            if has {
                "Le jeton reste dans le trousseau du système."
            } else {
                "Sans jeton, l’app ne voit aucune PR. Il va dans le trousseau du système."
            },
        );
        if !self.token {
            return line.control(
                Button::new("token", if has { "Changer le jeton" } else { "Ajouter un jeton" }).on_click(open),
            );
        }
        let save = cx.listener(|this, _: &ClickEvent, window, cx| this.save_token(window, cx));
        let remove = cx.listener(|this, _: &ClickEvent, window, cx| {
            cx.command(Command::SetForgeToken { token: String::new() });
            this.close_token(window, cx);
        });
        let cancel = cx.listener(|this, _: &ClickEvent, window, cx| this.close_token(window, cx));
        line.wrong(self.wrong(Slot::Token)).child(
            div()
                .row()
                .gap(px(8.))
                .child(div().fill().child(Field::new(self.fields.get(Slot::Token), Slot::Token.name())))
                .child(Button::new("save-token", "Enregistrer").on_click(save))
                .when(has, |el| el.child(Button::new("remove-token", "Supprimer le jeton").quiet().on_click(remove)))
                .child(Button::new("cancel-token", "Annuler").quiet().on_click(cancel)),
        )
    }

    /// The token goes to the engine and leaves the memory of the page.
    pub(super) fn save_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let token = self.fields.get(Slot::Token).read(cx).value().trim().to_string();
        if token.is_empty() {
            self.problem = Some((Slot::Token, "Colle d’abord le jeton."));
            return cx.notify();
        }
        cx.command(Command::SetForgeToken { token });
        self.close_token(window, cx);
    }

    fn close_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fields.get(Slot::Token).clone().update(cx, |field, cx| field.set_value("", window, cx));
        self.token = false;
        self.problem = None;
        cx.notify();
    }
}
