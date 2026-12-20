//! The forge, and how Claude writes a review.

use super::{
    OpenMenu, SettingsPage,
    fields::Slot,
    row::{Line, choice, nearest, switch},
};
use crate::client::Ask as _;
use protocol::{Command, ReviewSettings};
use ui::{Place, prelude::*};

const POLLS: [(u32, &str); 2] = [(60, "Every minute"), (300, "Every 5 minutes")];
const HOLDS: [(u32, &str); 4] = [(0, "None"), (5, "5s"), (10, "10s"), (30, "30s")];
const LAST: &str = "Last used on this repo";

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
            Line::new("Check for new PRs", "Polls the forge, even with the window closed.").control(choice(
                "poll",
                &POLLS,
                nearest(&[60, 300], settings.forge.poll_secs),
                self.set(|s, secs| s.forge.poll_secs = secs, cx),
            )),
            Line::new("Default objective for a new PR", "Changeable before you start.").control(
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
            Line::new("Forge URL", "Where the app reads PRs and posts your comments.")
                .wrong(self.wrong(Slot::Forge))
                .control(div().w(px(280.)).child(Field::new(self.fields.get(Slot::Forge), Slot::Forge.name()))),
            switch(
                "apart",
                "Keep review threads apart",
                "They stay in Reviews, out of your thread list.",
                apart,
                self.set(|s, on| s.review.apart = on, cx),
            ),
            Line::new("Send delay", "Time to cancel.").control(choice(
                "hold",
                &HOLDS,
                nearest(&[0, 5, 10, 30], hold_secs),
                self.set(|s, secs| s.review.hold_secs = secs, cx),
            )),
            Line::new("Comment language", "Claude writes on the forge in this language.").control(choice(
                "language",
                &[(false, "French"), (true, "English")],
                english,
                self.set(|s, english| s.review.language = if english { "en" } else { "fr" }.into(), cx),
            )),
            switch(
                "short",
                "Short comments",
                "One idea per comment. The review prompt sets the length.",
                short,
                self.set(|s, on| s.review.short = on, cx),
            ),
            switch(
                "conventional",
                "Type prefix",
                "Like “issue (blocking):” or “question:”.",
                conventional,
                self.set(|s, on| s.review.conventional = on, cx),
            ),
            Line::new("Hidden repos", "Their PRs don’t show in Reviews.")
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
            .detail("Else, the general review")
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
            "Forge access",
            if has { "Token kept in the system keychain." } else { "No token, no PRs. Kept in the system keychain." },
        );
        if !self.token {
            return line.control(Button::new("token", if has { "Change token" } else { "Add token" }).on_click(open));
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
                .child(Button::new("save-token", "Save").on_click(save))
                .when(has, |el| el.child(Button::new("remove-token", "Delete token").quiet().on_click(remove)))
                .child(Button::new("cancel-token", "Cancel").quiet().on_click(cancel)),
        )
    }

    /// The token goes to the engine and leaves the memory of the page.
    pub(super) fn save_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let token = self.fields.get(Slot::Token).read(cx).value().trim().to_string();
        if token.is_empty() {
            self.problem = Some((Slot::Token, "Paste a token first."));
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
