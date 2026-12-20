use crate::*;
use serde::{Deserialize, Serialize};

/// A new version of one object. The store writes it and the windows receive it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Workspace(Workspace),
    WorkspaceGone(WorkspaceId),
    Repo(Repo),
    RepoGone(RepoId),
    Settings(Box<Settings>),
    Thread(Thread),
    ThreadGone(ThreadId),
    Turn(Turn),
    /// A message that never left. It had no step.
    TurnGone(ThreadId, TurnId),
    Step(Step),
    Decision(Decision),
    Checkpoint(Checkpoint),
    CheckpointGone(CheckpointId),
    Pull(Box<Pull>),
    PullGone(PullId),
    Objective(Objective),
    Message(ReviewMessage),
    Template(String, ObjectiveTemplate),
    TemplateGone(String),
    Delivery(Delivery),
    Fault(Fault),
    FaultGone(FaultId),
}

impl Change {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Workspace(_) => "workspace",
            Self::WorkspaceGone(_) => "workspace_gone",
            Self::Repo(_) => "repo",
            Self::RepoGone(_) => "repo_gone",
            Self::Settings(_) => "settings",
            Self::Thread(_) => "thread",
            Self::ThreadGone(_) => "thread_gone",
            Self::Turn(_) => "turn",
            Self::TurnGone(..) => "turn_gone",
            Self::Step(_) => "step",
            Self::Decision(_) => "decision",
            Self::Checkpoint(_) => "checkpoint",
            Self::CheckpointGone(_) => "checkpoint_gone",
            Self::Pull(_) => "pull",
            Self::PullGone(_) => "pull_gone",
            Self::Objective(_) => "objective",
            Self::Message(_) => "message",
            Self::Template(..) => "template",
            Self::TemplateGone(_) => "template_gone",
            Self::Delivery(_) => "delivery",
            Self::Fault(_) => "fault",
            Self::FaultGone(_) => "fault_gone",
        }
    }
}

/// What the windows see and the database never stores.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Live {
    /// Text that Claude writes now. `text` goes after what the window already has.
    Text {
        thread: ThreadId,
        turn: TurnId,
        text: String,
    },
    /// The text became a step. The window deletes its live copy.
    TextDone {
        thread: ThreadId,
        turn: TurnId,
    },
    Limits(Limits),
    /// Claude or the engine asks the window to show something in the right panel.
    Show {
        thread: ThreadId,
        target: ShowTarget,
    },
    FilesChanged {
        repo: RepoId,
        paths: Vec<String>,
    },
    /// `Command::WriteFile` saved this file. It comes before the answer to the command.
    FileSaved {
        repo: RepoId,
        path: String,
        /// The `base` of the next save.
        hash: String,
        /// The same lines as in [`FileText::changed`].
        changed: Vec<(u32, u32)>,
        /// The disk also has changes of Claude, so it is not the text of the window. Read the file again.
        merged: bool,
    },
    RepoStatus {
        repo: RepoId,
        status: RepoStatus,
    },
    Problems {
        repo: RepoId,
        path: String,
        problems: Vec<Problem>,
    },
    Language(LanguageServer),
    Terminal {
        terminal: TerminalId,
        frame: TerminalFrame,
    },
    TerminalClosed {
        terminal: TerminalId,
        code: Option<i32>,
    },
    Test {
        repo: RepoId,
        path: String,
        line: u32,
        state: TestState,
    },
    Debug {
        repo: RepoId,
        state: DebugState,
    },
    Claude(ClaudeHealth),
    /// What the app needs and whether this computer has it. The engine sends it again when something changes.
    Setup(Vec<SetupItem>),
    /// Claude Code counted what fills the context of a thread. The equipment has estimates until then.
    Weights {
        thread: ThreadId,
        weights: Vec<Weight>,
        servers: Vec<Weight>,
    },
    /// The texts that the app writes are not the same on the disk. A page that shows them asks again.
    PromptsChanged,
    /// A window of the build `to` takes the data after the turns that run. Then this engine stops.
    Handover {
        to: String,
    },
    SettingsFile(SettingsFile),
    /// The forge has the answer of `Command::AnswerTalk`, or refused it.
    Answered {
        pull: PullId,
        place: Option<TalkPlace>,
        result: Result<(), Refusal>,
    },
    /// The answer to the link of a pull request that the user pasted.
    LinkRead {
        url: String,
        found: Result<PullId, Refusal>,
    },
    /// A program reached its limit of memory, or the memory of the computer was full. The turn of a thread that stopped
    /// has it too, in `Turn::failure`.
    MemoryFull(MemoryStop),
    /// Something failed outside a command. The window shows it once.
    Trouble {
        thread: Option<ThreadId>,
        refusal: Refusal,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShowTarget {
    File {
        repo: RepoId,
        path: String,
        line: u32,
        until: Option<u32>,
    },
    Pull {
        pull: PullId,
        path: Option<String>,
        line: Option<u32>,
    },
    /// The page of an error of the app. The user clicked on its notification, so it opens from any page.
    Fault {
        fault: FaultId,
    },
    /// The thread itself, from any page.
    Thread,
}

/// The visible part of a terminal. Only the rows that changed since the last frame.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalFrame {
    pub cols: u16,
    pub rows: u16,
    pub lines: Vec<(u16, Vec<TerminalRun>)>,
    /// Column and row. `None` if the program hides the cursor.
    pub cursor: Option<(u16, u16)>,
    pub title: Option<String>,
    /// Rows above the visible part.
    pub history: u32,
    /// Rows below it. Not zero while the user reads the history.
    #[serde(default)]
    pub below: u32,
    #[serde(default)]
    pub modes: crate::keys::Modes,
}

/// Characters with the same style.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalRun {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fg: Option<TerminalColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<TerminalColor>,
    /// Bits: 1 bold, 2 italic, 4 underline, 8 dim, 16 strikethrough, and [`REVERSED_DEFAULT`].
    #[serde(default, skip_serializing_if = "is_zero")]
    pub style: u8,
}

/// A style bit. The program reversed a default color, which the engine does not know. `Ansi(0)` replaces the background
/// of the theme and `Ansi(7)` replaces its text color.
pub const REVERSED_DEFAULT: u8 = 32;

fn is_zero(value: &u8) -> bool {
    *value == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalColor {
    /// 0 to 15. The window takes the color from the theme.
    Ansi(u8),
    Rgb(u8, u8, u8),
}
