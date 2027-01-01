use super::{
    GROUPS, Named, Part, SettingsPage,
    fields::Slot,
    row::{Group, Line},
};
use crate::{client::Ask as _, setup, texts::Texts};
use protocol::{SettingsFile, SettingsProblem};
use ui::prelude::*;

/// The parts of the setup that wait, and the ones that the user put off when nothing else waits.
fn unset(cx: &App) -> Option<impl IntoElement> {
    let replica = cx.replica();
    let (unset, asked) = (setup::not_ready(replica), setup::to_ask(replica).len());
    let count = if asked > 0 { asked } else { unset };
    let shown = side_count(count, SideTone::Plain, cx).id("setup-count").test_support();
    (count > 0).then(|| shown.role(accesskit::Role::Label).aria_label(count.to_string()))
}

impl SettingsPage {
    pub(super) fn groups(&self, part: Part, cx: &mut Context<Self>) -> Vec<Group> {
        match part {
            Part::Notify => self.notify(cx),
            Part::Reviews => self.reviews(cx),
            Part::Tickets => self.tickets(cx),
            Part::Steps => self.steps(cx),
            Part::Claude => self.claude(cx),
            Part::Places => self.places(cx),
            Part::Look => self.look(cx),
            Part::Keys => super::keys::groups(cx),
            Part::Setup => self.setup.update(cx, |setup, cx| setup.groups(cx)),
            Part::Faults => self.faults(cx),
            Part::Engine => self.engine(cx),
            Part::About => self.about(cx),
        }
    }

    /// What the section does, under its title.
    fn under(&self, part: Part, cx: &App) -> Option<AnyElement> {
        match part {
            Part::Notify => Some(settings_under(
                "They show at the bottom of the sidebar, or by the system when the app is not in front.",
                cx,
            )),
            Part::Setup => Some(setup_status(setup::says(cx), cx)),
            Part::Engine => {
                Some(settings_under("It runs Claude for all the windows, and it ends with the last one.", cx))
            }
            _ => None,
        }
    }

    /// The app cannot use the settings file, or a part of it. What the user changes here still applies.
    fn file_problem(cx: &App) -> Option<AnyElement> {
        let SettingsFile { path, problem } = &cx.replica().settings_file;
        let why = match problem.as_ref()? {
            SettingsProblem::NotReadable { reason } => {
                format!("Not readable: {reason}. Your changes wait for a correct file.")
            }
            SettingsProblem::Ignored { settings } => {
                let names: Vec<&str> = settings.iter().map(|(name, _)| name.as_str()).collect();
                format!("These lines have no effect: {}.", names.join(", "))
            }
        };
        let path = path.clone();
        let open = Button::new("open-settings-file", "Open file").on_click(move |_, _, cx| cx.open_with_system(&path));
        Some(Line::new("Settings file", "").id("settings-file").wrong(Some(why)).control(open).into_any_element())
    }

    /// The names of the sections. `open` is none while the results of a search show.
    fn sections(&self, open: Option<Part>, cx: &mut Context<Self>) -> Vec<Div> {
        let mut all = 0..;
        let section = |&(part, icon, name): &Named, at: usize| {
            let click = cx.listener(move |this, _: &ClickEvent, window, cx| this.go_to(part, window, cx));
            let row = NavRow::new(("part", at), icon, name).selected(open == Some(part)).on_click(click);
            row.when_some(unset(cx).filter(|_| part == Part::Setup), NavRow::end)
        };
        let groups = GROUPS.into_iter().map(|(name, parts)| {
            settings_names(name, parts.iter().zip(&mut all).map(|(part, at)| section(part, at)).collect::<Vec<_>>(), cx)
        });
        groups.collect()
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
            let remove = Button::icon((id, at), Icon::Close, format!("Remove {word}")).on_one_click(remove);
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
        let wanted = self.wanted(cx);
        let (title, under, groups) = match &wanted {
            Some(wanted) => ("Results", None, self.results(wanted, cx)),
            None => {
                let groups = self.groups(self.part, cx).into_iter().map(|group| {
                    let rows = group.rows.into_iter().map(|row| row.element);
                    settings_group(group.name, rows, cx)
                });
                (self.part.name(), self.under(self.part, cx), groups.collect())
            }
        };
        let problem = Self::file_problem(cx).map(|line| settings_group("", [line], cx));
        let open = settings_section(title, under, &self.scroll, problem.into_iter().chain(groups), cx);
        let find = Field::new(&self.find, "Search the settings").icon(Icon::Search).id("settings-find");
        let sections = self.sections(wanted.is_none().then_some(self.part), cx);
        settings_page("Settings", find, sections, open, cx)
            .id("settings")
            .role(accesskit::Role::Main)
            .aria_label("Settings")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::escaped))
            .on_action(cx.listener(Self::closed))
            .on_key_down(cx.listener(Self::pressed))
            .into_any_element()
    }
}
