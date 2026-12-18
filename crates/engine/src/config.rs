//! The folder of the user: the settings, the texts that the app writes and a guide about both. The user and Claude can
//! change these files by hand.

mod file;
mod merge;

pub use file::{File, open, run};

use crate::{Engine, Shared, not_found, prompt::refused};
use core_logic::tools;
use protocol::*;
use std::{collections::BTreeMap, path::PathBuf};

const TOOL: &str = "tool.";

/// The description of a tool is a text like the others.
pub fn tool_key(name: &str) -> String {
    format!("{TOOL}{name}")
}

pub fn prompts(engine: &Engine) -> Result<Vec<PromptInfo>, Refusal> {
    let mut all = engine.prompts.list().map_err(|error| refused(&error))?;
    let repos = engine.prompts.repositories();
    for (name, description) in tools::descriptions() {
        let info = PromptInfo {
            key: tool_key(&name),
            group: PromptGroup::Tools,
            title: name,
            about: "Ce que Claude lit pour savoir quand appeler cet outil.".into(),
            values: Vec::new(),
            original: description,
            general: None,
            repos: BTreeMap::new(),
            file: PathBuf::new(),
        };
        all.push(engine.prompts.describe(info, &repos).map_err(|error| refused(&error))?);
    }
    Ok(all)
}

pub fn save_prompt(engine: &Shared, key: &str, repo: Option<&str>, text: &str) -> Result<(), Refusal> {
    let saved = match key.strip_prefix(TOOL) {
        Some(name) => {
            let all = tools::descriptions();
            let (_, original) = all.iter().find(|(known, _)| known == name).ok_or_else(unknown)?;
            engine.prompts.save(key, original, &[], repo, text)
        }
        None => {
            let original = prompts::ALL.iter().find(|original| original.key == key).ok_or_else(unknown)?;
            let names: Vec<&str> = original.values.iter().map(|value| value.name).collect();
            engine.prompts.save(key, original.text, &names, repo, text)
        }
    };
    saved.map_err(|error| refused(&error))?;
    engine.live(Live::PromptsChanged);
    Ok(())
}

pub fn reset_prompt(engine: &Shared, key: &str, repo: Option<&str>) -> Result<(), Refusal> {
    let known = prompts::ALL.iter().any(|original| original.key == key)
        || key.strip_prefix(TOOL).is_some_and(|name| tools::descriptions().iter().any(|(known, _)| known == name));
    if !known {
        return Err(unknown());
    }
    engine.prompts.reset(key, repo).map_err(|error| refused(&error))?;
    engine.live(Live::PromptsChanged);
    Ok(())
}

fn unknown() -> Refusal {
    not_found("the app has no text with this name")
}
