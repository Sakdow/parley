//! What Claude does in a turn: its words, its thoughts and its calls of tools.

use crate::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One finished or running action in a turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub id: StepId,
    pub thread: ThreadId,
    pub turn: TurnId,
    pub index: u32,
    pub at: Timestamp,
    pub body: StepBody,
}

impl Step {
    /// The call of the subagent that made this step. `None` for the main conversation.
    pub fn parent(&self) -> Option<&str> {
        match &self.body {
            StepBody::Say { parent, .. } | StepBody::Think { parent, .. } => parent.as_deref(),
            StepBody::Tool(tool) => tool.parent.as_deref(),
            StepBody::Raw { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[expect(clippy::large_enum_variant, reason = "most of the steps are tools, so a box saves nothing")]
pub enum StepBody {
    Say {
        text: String,
        /// The call of the subagent that wrote it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    Think {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    Tool(ToolStep),
    /// A message of Claude Code that the app does not know. It shows as it is.
    Raw {
        kind: String,
        json: Value,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolStep {
    pub call: String,
    pub name: String,
    pub verb: ToolVerb,
    /// A path, a command or a pattern. One line.
    pub target: String,
    pub input: Value,
    pub output: Option<Blob>,
    pub state: ToolState,
    pub ended_at: Option<Timestamp>,
    /// The call of the subagent that made this call.
    pub parent: Option<String>,
    /// For a skill, the rule or the message that names it.
    pub cause: Option<String>,
    /// The call goes on in the background after its result, so it can end after its turn.
    #[serde(default)]
    pub background: bool,
    /// The user stopped it. Claude Code then ends it as failed.
    #[serde(default)]
    pub stopped: bool,
    /// For a message to a subagent, the call that started this subagent. Its steps and its posts keep that call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumes: Option<String>,
}

impl ToolStep {
    /// The call that names the subagent of this step in the whole thread, for a start or for a message.
    pub fn agent(&self) -> &str {
        self.resumes.as_deref().unwrap_or(&self.call)
    }

    /// A subagent, or a call that goes on in the background. A message to a subagent that works only writes to it. A
    /// message to one that ended runs it again in the background.
    pub fn launches(&self) -> bool {
        (self.verb == ToolVerb::Agent && self.name != TO_AGENT) || self.background
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolVerb {
    Read,
    Edit,
    Write,
    Run,
    Search,
    Fetch,
    Skill,
    Agent,
    Plan,
    Server,
    App,
    Other,
}

/// The part of a command that says what it does. Claude often starts with `cd <folder>` and with variables.
pub fn gist(command: &str) -> &str {
    let mut rest = command.trim();
    while let Some((first, after)) =
        rest.split_once("&&").into_iter().chain(rest.split_once(';')).min_by_key(|(first, _)| first.len())
    {
        let is_name =
            |name: &str| !name.is_empty() && name.chars().all(|letter| letter.is_alphanumeric() || letter == '_');
        let sets = |word: &str| word.split_once('=').is_some_and(|(name, _)| is_name(name));
        let mut words = first.split_whitespace();
        let is_place = match (words.next(), words.next(), words.next()) {
            (Some("cd"), Some(_), None) => true,
            (Some("export"), Some(word), None) | (Some(word), None, None) => sets(word),
            _ => false,
        };
        if !is_place || after.trim().is_empty() {
            break;
        }
        rest = after.trim();
    }
    rest
}

/// The tool that Claude calls when its plan is ready. To accept the plan is to let Claude do it.
pub const PLAN_DONE: &str = "ExitPlanMode";

/// The tool that writes to a subagent.
pub const TO_AGENT: &str = "SendMessage";

/// The tool that a subagent calls to give its whole report. The result of the subagent then only names this call.
pub const HANDBACK: &str = "SubagentHandback";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    Running,
    Done,
    Failed,
    Refused,
}

/// What a tool gave back. A short text is in `head`. A long one has only its start there, and all of it is in a file
/// named by its hash. An image is always in such a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blob {
    pub head: String,
    pub bytes: u64,
    pub hash: Option<String>,
    /// The engine cut the output at the size limit.
    pub cut: bool,
    /// The hashes of the images, in their order.
    #[serde(default, skip_serializing_if = "<[String]>::is_empty")]
    pub images: Box<[String]>,
}

impl Blob {
    /// Stands in the text for an image that the app did not keep.
    pub const LOST_IMAGE: &str = "[image]";

    pub fn inline(text: impl Into<String>) -> Self {
        let head = text.into();
        Self { bytes: head.len() as u64, head, hash: None, cut: false, images: Box::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.images.is_empty() && self.head.trim().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_output_without_an_image_keeps_its_form() {
        let text = r#"{"head":"a","bytes":1,"hash":null,"cut":false}"#;
        let blob: Blob = serde_json::from_str(text).unwrap();
        assert_eq!(blob, Blob::inline("a"));
        assert_eq!(serde_json::to_string(&blob).unwrap(), text);
        assert!(Blob::inline(" \n").is_empty());
        assert!(!Blob { images: ["hash".into()].into(), ..Blob::inline("") }.is_empty());
    }

    #[test]
    fn a_command_shows_from_what_it_does() {
        assert_eq!(gist("cd /code/app && cargo test"), "cargo test");
        assert_eq!(gist("cd /code/app; S=/tmp/x; export A=1 && ls $S; pwd"), "ls $S; pwd");
        assert_eq!(gist("cd /code/app"), "cd /code/app", "it does nothing else");
        assert_eq!(gist("git log; cd /code"), "git log; cd /code");
        assert_eq!(gist("A=1 make && make install"), "A=1 make && make install");
    }
}
