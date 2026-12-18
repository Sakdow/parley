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
    Hidden,
}

impl Slot {
    const ALL: [(Self, &'static str); 4] = [
        (Self::Forge, "https://git.exemple.fr"),
        (Self::Token, "Colle le jeton ici"),
        (Self::Binary, "Celui du PATH"),
        (Self::Hidden, "Ajouter, par exemple equipe/repo"),
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Forge => "Adresse de la forge",
            Self::Token => "Jeton de la forge",
            Self::Binary => "Chemin de Claude Code",
            Self::Hidden => "Repo masqué",
        }
    }

    /// One value, not a list of words.
    pub fn is_single(self) -> bool {
        matches!(self, Self::Forge | Self::Binary)
    }

    pub fn words(self, settings: &mut Settings) -> Option<&mut Vec<String>> {
        match self {
            Self::Hidden => Some(&mut settings.forge.muted),
            Self::Forge | Self::Token | Self::Binary => None,
        }
    }

    fn text(self, settings: &Settings) -> String {
        match self {
            Self::Forge => settings.forge.url.clone().unwrap_or_default(),
            Self::Binary => settings.claude.binary.as_ref().map(|path| path.display().to_string()).unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Writes the text in the settings, or says what is wrong.
    pub fn put(self, settings: &mut Settings, text: &str) -> Result<(), &'static str> {
        let value = Some(text).filter(|text| !text.is_empty());
        match self {
            Self::Forge => {
                if value.is_some_and(|url| !(url.starts_with("https://") || url.starts_with("http://"))) {
                    return Err("L’adresse commence par https://");
                }
                settings.forge.url = value.map(|url| url.trim_end_matches('/').to_string());
            }
            Self::Binary => settings.claude.binary = value.map(Into::into),
            Self::Hidden if value.is_some_and(|slug| slug.split('/').count() != 2) => {
                return Err("Écris le propriétaire et le repo, séparés par une barre.");
            }
            _ => {
                if let (Some(words), Some(word)) = (self.words(settings), value)
                    && !words.iter().any(|known| known == word)
                {
                    words.push(word.to_string());
                }
            }
        }
        Ok(())
    }
}

pub struct Fields {
    all: Vec<(Slot, Entity<InputState>)>,
}

impl Fields {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let field = |(slot, example): (Slot, &'static str)| {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(example).masked(slot == Slot::Token));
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
        assert!(Slot::Hidden.put(&mut settings, "shop").is_err());
    }

    #[test]
    fn a_word_is_added_once() {
        let mut settings = Settings::default();
        for word in ["team/shop", "team/shop", ""] {
            Slot::Hidden.put(&mut settings, word).unwrap();
        }
        assert_eq!(settings.forge.muted, ["team/shop"]);
    }
}
