//! The texts that the user writes in the settings.

use super::SettingsPage;
use gpui_kit::component::input::InputState;
use protocol::Settings;
use ui::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Forge,
    Token,
    Binary,
    Tracker,
    Account,
    TrackerToken,
    Projects,
    Owner,
    Query,
}

impl Slot {
    const ALL: [(Self, &'static str); 9] = [
        (Self::Forge, "https://git.example.com"),
        (Self::Token, "Paste the token"),
        (Self::Binary, "From PATH"),
        (Self::Tracker, "https://team.example.com"),
        (Self::Account, "you@example.com"),
        (Self::TrackerToken, "Paste the token"),
        (Self::Projects, "Add, like SHOP"),
        (Self::Owner, "No owner"),
        (Self::Query, "labels = shop"),
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Forge => "Forge URL",
            Self::Token => "Forge token",
            Self::Binary => "Claude Code path",
            Self::Tracker => "Jira address",
            Self::Account => "Jira account",
            Self::TrackerToken => "Jira token",
            Self::Projects => "Project",
            Self::Owner => "Owner field",
            Self::Query => "JQL filter",
        }
    }

    /// One value, not a list of words.
    pub fn is_single(self) -> bool {
        matches!(self, Self::Forge | Self::Binary | Self::Tracker | Self::Account | Self::Owner | Self::Query)
    }

    pub fn words(self, settings: &mut Settings) -> Option<&mut Vec<String>> {
        match self {
            Self::Projects => Some(&mut settings.tracker.projects),
            _ => None,
        }
    }

    fn text(self, settings: &Settings) -> String {
        match self {
            Self::Forge => settings.forge.url.clone().unwrap_or_default(),
            Self::Binary => settings.claude.binary.as_ref().map(|path| path.display().to_string()).unwrap_or_default(),
            Self::Tracker => settings.tracker.url.clone().unwrap_or_default(),
            Self::Account => settings.tracker.email.clone(),
            Self::Owner => settings.tracker.owner_field.clone().unwrap_or_default(),
            Self::Query => settings.tracker.query.clone(),
            Self::Token | Self::TrackerToken | Self::Projects => String::new(),
        }
    }

    /// Writes the text in the settings, or says what is wrong.
    pub fn put(self, settings: &mut Settings, text: &str) -> Result<(), &'static str> {
        let value = Some(text).filter(|text| !text.is_empty());
        match self {
            Self::Forge => settings.forge.url = address(value)?,
            Self::Tracker => settings.tracker.url = address(value)?,
            Self::Account if value.is_some_and(|email| !email.contains('@')) => {
                return Err("Write the email of the account.");
            }
            Self::Account => settings.tracker.email = text.into(),
            Self::Owner => settings.tracker.owner_field = value.map(Into::into),
            Self::Query => settings.tracker.query = text.into(),
            Self::Projects if !text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => {
                return Err("Use the key of the project, like SHOP.");
            }
            Self::Projects => add(&mut settings.tracker.projects, &text.to_uppercase()),
            Self::Binary => settings.claude.binary = value.map(Into::into),
            Self::Token | Self::TrackerToken => {}
        }
        Ok(())
    }
}

fn address(value: Option<&str>) -> Result<Option<String>, &'static str> {
    if value.is_some_and(|url| !(url.starts_with("https://") || url.starts_with("http://"))) {
        return Err("The URL starts with https://");
    }
    Ok(value.map(|url| url.trim_end_matches('/').to_string()))
}

fn add(words: &mut Vec<String>, word: &str) {
    if !word.is_empty() && !words.iter().any(|known| known == word) {
        words.push(word.to_string());
    }
}

pub struct Fields {
    all: Vec<(Slot, Entity<InputState>)>,
}

impl Fields {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let field = |(slot, example): (Slot, &'static str)| {
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(example)
                    .masked(matches!(slot, Slot::Token | Slot::TrackerToken))
            });
            (slot, field)
        };
        Self { all: Slot::ALL.into_iter().map(field).collect() }
    }

    pub fn watch(&self, window: &mut Window, cx: &mut Context<SettingsPage>) -> Vec<Subscription> {
        let watch = |(slot, field): &(Slot, Entity<InputState>)| {
            let slot = *slot;
            cx.subscribe_in(field, window, move |this: &mut SettingsPage, field, event, window, cx| {
                this.typed(slot, field, event, window, cx);
            })
        };
        self.all.iter().map(watch).collect()
    }

    pub fn get(&self, slot: Slot) -> &Entity<InputState> {
        let at = self.all.iter().position(|(known, _)| *known == slot).unwrap_or(0);
        &self.all[at].1
    }

    /// Shows the values of the settings, except in the field where the user writes.
    pub fn fill(&self, settings: &Settings, window: &mut Window, cx: &mut App) {
        for (slot, field) in self.all.iter().filter(|(slot, _)| slot.is_single()) {
            let text = slot.text(settings);
            let writes = field.focus_handle(cx).is_focused(window);
            if !writes && field.read(cx).value() != text {
                field.update(cx, |field, cx| field.set_value(text, window, cx));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_checked_before_it_is_saved() {
        let mut settings = Settings::default();
        assert!(Slot::Forge.put(&mut settings, "git.test").is_err());
        assert_eq!(settings, Settings::default());
        Slot::Forge.put(&mut settings, "https://git.test/").unwrap();
        assert_eq!(settings.forge.url.as_deref(), Some("https://git.test"));
        Slot::Forge.put(&mut settings, "").unwrap();
        assert_eq!(settings.forge.url, None);
    }

    #[test]
    fn a_project_is_a_key() {
        let mut settings = Settings::default();
        assert!(Slot::Projects.put(&mut settings, "Shop front").is_err());
        assert!(Slot::Account.put(&mut settings, "heron").is_err());
        for (slot, text) in [(Slot::Projects, "shop"), (Slot::Projects, "SHOP"), (Slot::Owner, "Lead")] {
            slot.put(&mut settings, text).unwrap();
        }
        assert_eq!(
            (settings.tracker.projects, settings.tracker.owner_field),
            (vec!["SHOP".into()], Some("Lead".into()))
        );
    }

    #[test]
    fn a_word_is_added_once() {
        let mut settings = Settings::default();
        for word in ["SHOP", "SHOP", ""] {
            Slot::Projects.put(&mut settings, word).unwrap();
        }
        assert_eq!(settings.tracker.projects, ["SHOP"]);
    }
}
