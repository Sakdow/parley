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
            Self::Tracker => settings.tracker.move_to(address(value)?),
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
    let host = |url: &str| {
        let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
        let host = rest.split('/').next()?;
        (!host.is_empty() && !rest.contains(char::is_whitespace)).then_some(())
    };
    if value.is_some_and(|url| host(url).is_none()) {
        return Err("Write the whole URL, like https://git.example.com");
    }
    Ok(value.map(|url| url.trim_end_matches('/').to_string()))
}

fn add(words: &mut Vec<String>, word: &str) {
    if !word.is_empty() && !words.iter().any(|known| known == word) {
        words.push(word.to_string());
    }
}

struct Known {
    slot: Slot,
    field: Entity<InputState>,
    /// The value of the settings that the field got last. Another text in it is the one of the user.
    given: String,
}

pub struct Fields {
    all: Vec<Known>,
}

impl Fields {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let field = |(slot, example): (Slot, &'static str)| {
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(example)
                    .masked(matches!(slot, Slot::Token | Slot::TrackerToken))
            });
            Known { slot, field, given: String::new() }
        };
        Self { all: Slot::ALL.into_iter().map(field).collect() }
    }

    pub fn watch(&self, window: &mut Window, cx: &mut Context<SettingsPage>) -> Vec<Subscription> {
        let watch = |known: &Known| {
            let slot = known.slot;
            cx.subscribe_in(&known.field, window, move |this: &mut SettingsPage, field, event, window, cx| {
                this.typed(slot, field, event, window, cx);
            })
        };
        self.all.iter().map(watch).collect()
    }

    pub fn get(&self, slot: Slot) -> &Entity<InputState> {
        let at = self.all.iter().position(|known| known.slot == slot).unwrap_or(0);
        &self.all[at].field
    }

    /// Shows the values of the settings. `wrong` is the field whose text has an error, and its text stays.
    pub fn fill(&mut self, settings: &Settings, wrong: Option<Slot>, window: &mut Window, cx: &mut App) {
        for known in self.all.iter_mut().filter(|known| known.slot.is_single() && Some(known.slot) != wrong) {
            give(&known.field, &mut known.given, known.slot.text(settings), window, cx);
        }
    }
}

/// Puts a value in its field. What the user writes stays, and a field where they wrote nothing follows the value.
pub fn give(field: &Entity<InputState>, given: &mut String, value: String, window: &mut Window, cx: &mut App) {
    let text = field.read(cx).value();
    let writes = field.focus_handle(cx).is_focused(window) && text != given.as_str() && text != value;
    if writes {
        return;
    }
    if text != value {
        field.update(cx, |field, cx| field.set_value(value.clone(), window, cx));
    }
    *given = value;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_checked_before_it_is_saved() {
        let mut settings = Settings::default();
        for wrong in ["git.test", "https://", "http:///team", "https://git test"] {
            assert!(Slot::Forge.put(&mut settings, wrong).is_err(), "{wrong}");
        }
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
