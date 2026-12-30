//! The forge, and how Claude writes a review.

use super::{
    SettingsPage,
    fields::Slot,
    row::{Group, Line, choice, group, nearest, switch},
};
use crate::{client::Ask as _, words};
use protocol::{Command, ReviewSettings};
use std::collections::BTreeSet;
use ui::prelude::*;

const POLLS: [(u32, &str); 2] = [(60, "Every minute"), (300, "Every 5 minutes")];
const HOLDS: [(u32, &str); 4] = [(0, "None"), (5, "5 seconds"), (10, "10 seconds"), (30, "30 seconds")];

impl SettingsPage {
    pub(super) fn reviews(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let settings = self.settings(cx);
        let ReviewSettings { language, conventional, short, hold_secs, on_work, .. } = settings.review.clone();
        let address = Line::new("Address", "")
            .wrong(self.wrong(Slot::Forge))
            .control(setting_field(Field::new(self.fields.get(Slot::Forge), Slot::Forge.name())));
        let poll = Line::new("Look for new PRs", "Also when the window is closed").control(choice(
            "poll",
            &POLLS,
            nearest(&[60, 300], settings.forge.poll_secs),
            self.set(|s, secs| s.forge.poll_secs = secs, cx),
        ));
        let comments = [
            Line::new("Language", "").control(choice(
                "language",
                &[(false, "French"), (true, "English")],
                language == "en",
                self.set(|s, english| s.review.language = if english { "en" } else { "fr" }.into(), cx),
            )),
            switch(
                "short",
                "Short comments",
                "One idea in each comment",
                short,
                self.set(|s, on| s.review.short = on, cx),
            ),
            switch(
                "conventional",
                "Type prefix",
                "For example “question:” in Gitea",
                conventional,
                self.set(|s, on| s.review.conventional = on, cx),
            ),
            Line::new("Send delay", "The time to undo").control(choice(
                "hold",
                &HOLDS,
                if hold_secs == 0 { 0 } else { nearest(&[5, 10, 30], hold_secs) },
                self.set(|s, secs| s.review.hold_secs = secs, cx),
            )),
        ];
        let apart = switch(
            "apart",
            "Keep the reviews out of Work",
            "They stay in Reviews only",
            !on_work,
            self.set(|s, apart: bool| s.review.on_work = !apart, cx),
        );
        vec![
            group("Gitea", [address, self.token_line(settings.forge.has_token, cx), poll]),
            group("Comments of Claude", comments),
            group("List", [apart, self.hidden(&settings.forge.muted, cx)]),
        ]
    }

    /// The repositories that the forge gave, and the ones that are already hidden.
    fn hidden(&self, muted: &[String], cx: &mut Context<Self>) -> Line {
        let replica = cx.replica();
        let slugs = replica.pulls.values().map(|pull| pull.slug.clone());
        let slugs = slugs.chain(replica.repos.values().filter_map(|repo| repo.slug.clone()));
        let slugs: BTreeSet<String> = slugs.chain(muted.iter().cloned()).collect();
        let now = if muted.is_empty() { "None".into() } else { words::count(muted.len(), "repo") };
        let toggle = self.set(
            |s, slug: String| match s.forge.muted.iter().position(|known| *known == slug) {
                Some(at) => drop(s.forge.muted.remove(at)),
                None => s.forge.muted.push(slug),
            },
            cx,
        );
        let pick = Pick::new("hidden", now, |menu| {
            slugs.into_iter().fold(menu.width(260.), |menu, slug| {
                let (toggle, on) = (toggle.clone(), muted.contains(&slug));
                menu.item(slug.clone(), move |_, window, cx| toggle(slug.clone(), window, cx)).checked(on)
            })
        });
        Line::new("Hide a repo", "Its PRs do not come to the list").control(pick)
    }

    fn token_line(&self, has: bool, cx: &mut Context<Self>) -> Line {
        let open = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.token = true;
            this.fields.get(Slot::Token).focus_handle(cx).focus(window, cx);
            cx.notify();
        });
        let detail = if has { "Token in the keychain of the system" } else { "No token. No PR arrives." };
        let line = Line::new("Access", detail);
        if !self.token {
            return line.control(Button::new("token", if has { "Change token" } else { "Add token" }).on_click(open));
        }
        let save = cx.listener(|this, _: &ClickEvent, window, cx| this.save_token(window, cx));
        let remove = cx.listener(|this, _: &ClickEvent, window, cx| {
            cx.command(Command::SetForgeToken { token: String::new() });
            this.close_token(window, cx);
        });
        let cancel = cx.listener(|this, _: &ClickEvent, window, cx| this.close_token(window, cx));
        let buttons = [
            Some(Button::new("save-token", "Save").on_click(save)),
            has.then(|| Button::new("remove-token", "Delete token").quiet().on_click(remove)),
            Some(Button::new("cancel-token", "Cancel").quiet().on_click(cancel)),
        ];
        let field = Field::new(self.fields.get(Slot::Token), Slot::Token.name());
        line.wrong(self.wrong(Slot::Token)).child(field_form(field, buttons.into_iter().flatten()))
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
