use super::{
    Part, SettingsPage,
    fields::Slot,
    row::{Group, group},
};
use crate::texts::Texts;
use ui::prelude::*;

impl SettingsPage {
    fn groups(&self, part: Part, cx: &mut Context<Self>) -> Vec<Group> {
        match part {
            Part::Notify => self.notify(cx),
            Part::Reviews => self.reviews(cx),
            Part::Tickets => vec![group("Jira", self.tickets(cx)), group("Move the ticket in Jira", self.moves(cx))],
            Part::Steps => self.steps(cx),
            Part::Claude => self.claude(cx),
            Part::Places => self.places(cx),
            Part::Look => self.look(cx),
            Part::Keys => super::keys::groups(cx),
            Part::Faults => self.faults(cx),
            Part::Engine => self.engine(cx),
            Part::About => self.about(cx),
        }
    }

    fn sections(&self, cx: &mut Context<Self>) -> Vec<NavRow> {
        let section = |(at, (part, icon, name)): (usize, (Part, Icon, &'static str))| {
            let open = cx.listener(move |this, _: &ClickEvent, window, cx| this.go_to(part, window, cx));
            NavRow::new(("part", at), icon, name).selected(part == self.part).on_click(open)
        };
        Part::ALL.into_iter().enumerate().map(section).collect()
    }

    fn texts(&self, texts: &Entity<Texts>, cx: &mut Context<Self>) -> Div {
        let back = cx.listener(|this, _: &ClickEvent, window, cx| this.close_texts(window, cx));
        let head = div()
            .row()
            .flex_none()
            .h(px(size::NAV_ROW + 12.))
            .px(px(8.))
            .gap(px(4.))
            .border_b_1()
            .border_color(cx.colors().line)
            .child(Button::icon("texts-back", Icon::ChevronLeft, "Back to settings").on_click(back))
            .child(div().strong().child("Prompts"));
        div().col().size_full().child(head).child(div().fill().min_h_0().child(texts.clone()))
    }

    /// A list of words with a field to add one.
    pub(super) fn words(&self, slot: Slot, words: &[String], cx: &mut Context<Self>) -> Div {
        let id = slot.name();
        let chips = words.iter().enumerate().map(|(at, word)| {
            let gone = word.clone();
            let remove = cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.change(
                    |settings| {
                        if let Some(words) = slot.words(settings) {
                            words.retain(|word| *word != gone);
                        }
                    },
                    cx,
                );
            });
            let remove = Button::icon((id, at), Icon::Close, format!("Remove {word}")).on_click(remove);
            setting_chip(word.clone(), remove, cx).into_any_element()
        });
        let chips: Vec<_> = chips.collect();
        let field = setting_field(Field::new(self.fields.get(slot), id));
        setting_words(chips.into_iter().chain([field.into_any_element()]))
    }

    pub(super) fn wrong(&self, slot: Slot) -> Option<&'static str> {
        self.problem.filter(|(wrong, _)| *wrong == slot).map(|(_, text)| text)
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.settings").entered();
        self.drawn = std::time::Instant::now();
        if let Some(texts) = self.texts.clone().filter(|_| self.in_texts) {
            return self.texts(&texts, cx).into_any_element();
        }
        let groups = self.groups(self.part, cx);
        let groups: Vec<_> = groups.into_iter().map(|group| settings_group(group.name, group.rows, cx)).collect();
        let open = settings_section(self.part.name(), &self.scroll, groups, cx);
        settings_page("Settings", self.sections(cx), open, cx)
            .id("settings")
            .role(accesskit::Role::Main)
            .aria_label("Settings")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::pressed))
            .into_any_element()
    }
}
