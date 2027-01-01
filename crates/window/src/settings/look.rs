//! How the app looks: the theme, what helps to read, and the way to the look of the workspace.

use super::{
    SettingsPage,
    row::{Group, Line, Row, group, number},
};
use crate::{
    go::{self, Section, Target},
    sign,
};
use protocol::ThemeChoice;
use ui::prelude::*;

const THEMES: [(ThemeChoice, &str, Lit); 3] = [
    (ThemeChoice::Dark, "Dark", Lit::Dark),
    (ThemeChoice::Light, "Light", Lit::Light),
    (ThemeChoice::System, "System", Lit::System),
];
const CONTRASTS: [(u32, &str); 4] = [(85, "Soft"), (100, "Normal"), (115, "High"), (130, "Max")];
const SIZES: [(u32, &str); 4] = [(92, "Small"), (100, "Normal"), (108, "Large"), (116, "Extra large")];

fn hundredths(value: f32) -> u32 {
    (value * 100.).round() as u32
}

impl SettingsPage {
    pub(super) fn look(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let settings = self.settings(cx);
        let themes = theme_cards(THEMES.into_iter().enumerate().map(|(at, (theme, name, lit))| {
            let set = self.set(move |s, ()| s.theme = theme, cx);
            let picked = settings.theme == theme;
            ThemeCard::new(("theme", at), name, lit).picked(picked).on_click(move |_, window, cx| {
                if !picked {
                    set((), window, cx);
                }
            })
        }));
        // In the results of a search, no title is over the cards.
        let themes = match self.wanted(cx) {
            Some(_) => Row::from(Line::new("Theme", "").child(themes)),
            None => Row::from(themes.into_any_element()),
        };
        let percent = |value: u32| format!("{value} %");
        let contrast = number(
            "contrast",
            ("Contrast", "Between the text and its background"),
            &CONTRASTS,
            hundredths(settings.contrast),
            percent,
            self.set(|s, value: u32| s.contrast = value as f32 / 100., cx),
        );
        let text = number(
            "text-size",
            ("Text size", "In all the pages"),
            &SIZES,
            hundredths(settings.text_size),
            percent,
            self.set(|s, value: u32| s.text_size = value as f32 / 100., cx),
        );
        let talk = sample_talk(
            "Why does the long answer stop in the middle?",
            "The channel cuts a text over its limit, without an error. I split the answer on a space, then I send the \
             parts in their order.",
            "split.py, 26 lines changed",
            cx,
        );
        let talk = Row::sample(sample("reading-sample", "A message and its answer", [talk], cx));
        let mut groups = vec![group("Theme", [themes]), group("Reading", [Row::from(contrast), Row::from(text), talk])];
        if let Some((workspace, shown)) = sign::here(self.here.as_ref(), cx) {
            let banner = Line::new("Banner and color", format!("{}, {}", workspace.name, sign::banner_name(&shown)))
                .control(
                    Button::new("change-banner", "Change").on_click(go::go(Target::Settings(Section::Workspaces))),
                );
            groups.push(group("This workspace", [banner]));
        }
        groups
    }
}
