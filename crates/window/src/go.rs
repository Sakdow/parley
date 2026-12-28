//! The actions that open something. A view dispatches one, and the shell of its window does it.

use gpui_kit::{Action, App, ClickEvent, Window, actions};
use protocol::{DecisionId, FaultId, PostId, PullId, RepoId, ThreadId, WorkspaceId};

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = go, no_json)]
pub struct Go(pub Target);

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Thread(ThreadId),
    Reviews,
    /// The review of a pull request: its conversation on the left, the diff on the right.
    Review(PullId),
    New,
    /// The files of the workspace, without a thread.
    Files,
    Settings(Section),
    Faults(Option<FaultId>),
    /// What the app needs on this computer.
    Setup,
    /// In the panel of the thread.
    File {
        repo: RepoId,
        path: String,
        line: Option<u32>,
    },
    /// The diff of the thread. With `turn`, only what its last turn that changed files did.
    Changes {
        repo: RepoId,
        path: Option<String>,
        turn: bool,
    },
    Folder {
        repo: RepoId,
        folder: String,
    },
    Pull {
        pull: PullId,
        path: Option<String>,
        line: Option<u32>,
    },
    /// The source of a diagram, to draw it in the whole panel.
    Diagram(gpui_kit::SharedString),
    /// The subagents of the thread, in the panel.
    Team,
    /// One subagent of the thread, by the call that starts it.
    Agent(String),
    /// The box of the team, to answer a question of an agent.
    Answer(PostId),
    /// Shows another workspace in this window. `None` opens the page that makes a new one.
    Workspace(Option<WorkspaceId>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    Appearance,
    #[default]
    Notifications,
    Claude,
    Reviews,
    Workspaces,
    Keys,
    Maintainer,
    Engine,
    Memory,
    About,
    /// The texts that the app writes to Claude and to Git.
    Texts,
}

/// Opens a window on a workspace.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = go, no_json)]
pub struct OpenWorkspace(pub WorkspaceId);

/// What opens above the page.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = go, no_json)]
pub struct Open(pub Overlay);

#[derive(Clone, Debug, PartialEq)]
pub enum Overlay {
    Palette(PaletteMode),
    Limits,
    /// What Claude knows in this thread.
    Tray,
    Launch(PullId),
    Deliver,
    /// The text of a proposed rule, before the user accepts it.
    Rule(DecisionId),
    /// The files that the user did not save, before the app quits.
    Unsaved,
    /// An image that a tool gave back, at the size of the window.
    Image(protocol::ImageInfo),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaletteMode {
    #[default]
    All,
    Files,
    /// A text in the files of the workspace.
    Text,
}

/// Puts a text in the message that the user writes, for example a selection of code.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = go, no_json)]
pub struct Attach(pub protocol::Attachment);

actions!(
    go,
    [
        Close,
        Back,
        NewThread,
        NewWindow,
        CloseWindow,
        FindAll,
        FindFile,
        FindText,
        OpenSettings,
        OpenReviews,
        OpenCode,
        ToggleSidebar,
        TogglePanel,
        ToggleThread,
        ToggleTray,
        LaunchReview,
        NextDecision,
        NextDetail,
        AddSelection,
        FocusMessage,
        Quit,
        ToggleFrames,
    ]
);

pub fn go(target: Target) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| window.dispatch_action(Box::new(Go(target.clone())), cx)
}

pub fn open(overlay: Overlay) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| window.dispatch_action(Box::new(Open(overlay.clone())), cx)
}

pub fn run(action: impl Action + Clone) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| window.dispatch_action(Box::new(action.clone()), cx)
}
