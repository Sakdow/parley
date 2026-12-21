//! The models of the menus come from Claude Code, in its order. The newest stand first.

use crate::words;
use protocol::{ClaudeModel, Effort};

/// The models of a menu. `older` adds those that a newer model replaces. The chosen model is always there.
pub fn offered<'a>(models: &'a [ClaudeModel], chosen: Option<&str>, older: bool) -> Vec<&'a ClaudeModel> {
    models.iter().filter(|model| older || !model.older || chosen.is_some_and(|chosen| model.is(chosen))).collect()
}

/// The name that Claude Code gives. Before its first session, a name made from the id.
pub fn name(id: Option<&str>, models: &[ClaudeModel]) -> String {
    find(id, models).map_or_else(|| words::model(id), |model| model.name.clone())
}

/// The efforts that a model takes. All of them when Claude Code did not describe it.
pub fn efforts(id: Option<&str>, models: &[ClaudeModel]) -> Vec<Effort> {
    find(id, models).map_or_else(|| Effort::ALL.into(), |model| model.efforts.clone())
}

fn find<'a>(id: Option<&str>, models: &'a [ClaudeModel]) -> Option<&'a ClaudeModel> {
    let id = id?;
    models.iter().find(|model| model.is(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(value: &str, name: &str, resolved: &str, older: bool) -> ClaudeModel {
        ClaudeModel {
            value: value.into(),
            name: name.into(),
            text: String::new(),
            resolved: resolved.into(),
            older,
            efforts: if older { Vec::new() } else { Effort::ALL.into() },
        }
    }

    #[test]
    fn a_menu_offers_the_newest_models_and_the_chosen_one() {
        let models = [
            model("opus", "Opus 5.5", "claude-opus-5-5", false),
            model("claude-opus-4-8", "Opus 4.8", "claude-opus-4-8", true),
            model("claude-haiku-4-5", "Haiku 4.5", "claude-haiku-4-5", true),
        ];
        let values =
            |chosen, older| offered(&models, chosen, older).iter().map(|m| m.value.clone()).collect::<Vec<_>>();
        assert_eq!(values(None, false), ["opus"]);
        assert_eq!(values(Some("claude-opus-4-8"), false), ["opus", "claude-opus-4-8"]);
        assert_eq!(values(None, true).len(), 3);
        assert_eq!(name(Some("claude-opus-5-5"), &models), "Opus 5.5", "an id finds its alias");
        assert_eq!(name(Some("claude-sonnet-5-5"), &[]), "Sonnet 5.5", "before the first session");
        assert!(efforts(Some("claude-haiku-4-5"), &models).is_empty());
        assert_eq!(efforts(None, &models).len(), 5);
    }
}
