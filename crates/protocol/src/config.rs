use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

/// The file that has the settings, for the user and for Claude.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsFile {
    pub path: PathBuf,
    pub problem: Option<SettingsProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsProblem {
    /// The app keeps its settings and does not write the file until someone corrects it.
    NotReadable { reason: String },
    /// These settings have no effect: the place in the file, such as `review.short`, and the reason.
    Ignored { settings: Vec<(String, String)> },
}

/// A text that the app writes to Claude or to Git, with what the user changed in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptInfo {
    pub key: String,
    pub group: PromptGroup,
    pub title: String,
    pub about: String,
    /// What `{{name}}` can be in this text.
    pub values: Vec<PromptValue>,
    pub original: String,
    /// The text of the user for all the repositories.
    pub general: Option<String>,
    /// The texts of the user for one repository. There, `{{general}}` is the text of all the repositories.
    pub repos: BTreeMap<String, String>,
    /// The file of the general text. It exists only after a change.
    pub file: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptValue {
    pub name: String,
    pub about: String,
    /// Without it, the text asks for something and does not say what.
    pub needed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptGroup {
    Threads,
    Review,
    /// The steps of the work on a ticket, and the profiles of the agents.
    Work,
    Delivery,
    Maintainer,
    /// The descriptions of the tools that the app gives to Claude.
    Tools,
}
