use crate::*;
use serde::{Deserialize, Serialize};

/// What Claude knows in a thread.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Equipment {
    pub skills: Vec<Skill>,
    pub rules: Vec<Rule>,
    pub servers: Vec<Server>,
    /// What fills the context, from the heaviest.
    pub weights: Vec<Weight>,
    /// The tools of each MCP server that are in the context now. The label is the name of the server. Empty while no
    /// process of the thread runs.
    #[serde(default)]
    pub server_weights: Vec<Weight>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub text: String,
    pub source: SkillSource,
    /// Number of uses in this thread.
    pub used: u32,
    /// Number of threads that used it, this one too.
    #[serde(default)]
    pub threads: u32,
    pub cause: Option<Cause>,
    pub bytes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillSource {
    Me,
    Repo { name: String },
    Plugin { name: String },
    Builtin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub path: String,
    pub title: String,
    pub scope: RuleReach,
    pub bytes: u32,
    pub loaded: bool,
    pub cause: Option<Cause>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleReach {
    /// All the repositories of the user.
    Everywhere,
    Repo {
        name: String,
    },
    /// Files that match one of the patterns.
    Paths {
        repo: String,
        globs: Vec<String>,
    },
}

/// Why a skill or a rule is loaded. The app copies it and never guesses it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    Start,
    Read { file: String },
    Named { by: String },
    YourMessage,
    Claude,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub name: String,
    pub status: ServerStatus,
    pub tools: u32,
    pub calls: u32,
    /// The user did not cut it for this thread.
    pub on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerStatus {
    Connected,
    Pending,
    NeedsAuth,
    Failed { reason: String },
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Weight {
    pub label: String,
    pub tokens: u32,
}

/// All that Claude reads in a folder, from the most general to the most specific.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FolderContext {
    pub repo: RepoId,
    pub folder: String,
    pub layers: Vec<Layer>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layer {
    pub kind: LayerKind,
    /// One path for a file, many for the personal rules.
    pub paths: Vec<String>,
    pub bytes: u32,
    pub decision: Option<DecisionId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerKind {
    Personal,
    Repo,
    Folder,
    Pattern { globs: Vec<String> },
    Proposed,
}

/// The usage limits, as Claude Code gives them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    pub five_hours: Option<Gauge>,
    pub week: Option<Gauge>,
    /// Limits that apply to one model, and extra credits.
    pub others: Vec<(String, Gauge)>,
    pub heavy: Vec<Share>,
    /// The last limit with nothing left. It can be over: see `Limits::plan`.
    #[serde(default)]
    pub reached: Option<Reached>,
    /// Nothing until Claude Code says whether the account has credits.
    #[serde(default)]
    pub credits: Option<Credits>,
    pub at: Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Gauge {
    pub percent: f32,
    pub resets_at: Option<Timestamp>,
}

/// A habit and its part of the week.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Share {
    pub label: String,
    pub percent: f32,
    pub advice: String,
}
