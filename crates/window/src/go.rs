//! The actions that open something. A view dispatches one, and the shell of its window does it.

use crate::shell::NOTICE;
use gpui_kit::{Action, App, ClickEvent, Window, actions};
use protocol::{
    Command, Decision, DecisionId, FaultId, PostId, PullId, RepoId, RowOf, ThreadId, TicketId, TodoId, WorkspaceId,
};
use std::{sync::Arc, time::Duration};
pub use ui::Close;

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = go, no_json)]
pub struct Go(pub Target);

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// All the works of the workspace, by who acts next.
    Work,
    Thread(ThreadId),
    Tickets,
    Ticket(TicketId),
    /// The same page, on one step of the work, by its place.
    Step(TicketId, usize),
    Reviews,
    /// The page of a pull request: its review, its files and the conversation about it.
    Review(PullId),
    /// The same page, on the card that starts a review.
    Launch(PullId),
    /// The questions of Claude, with their answers.
    Questions,
    /// The same page, on one question.
    Question(Box<Decision>),
    /// The todos of all the workspaces, or one of them, open.
    Todo(Option<TodoId>),
    /// The agents that work, their profiles and the steps of a work.
    Agents,
    /// The page of an agent, by the id of its profile.
    Profile(String),
    /// The page of a step that the lists can have, by its id.
    StepModel(String),
    /// The page of a list of steps, by its id.
    StepList(String),
    /// The window that starts a thread.
    New,
    /// The same, with the start of its message.
    Ask(String),
    /// The files of the workspace, without a thread.
    Files,
    Settings(Section),
    Faults(Option<FaultId>),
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
    #[default]
    Appearance,
    Notifications,
    Claude,
    Reviews,
    /// The tracker, such as Jira.
    Tickets,
    /// The steps of the tickets and the agents that do them.
    Steps,
    Workspaces,
    Keys,
    /// What the app needs on this computer.
    Setup,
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
    /// A question for Claude, or a ticket that the text names.
    Ask,
    Palette(PaletteMode),
    Limits,
    /// What Claude knows in this thread.
    Tray,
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

/// Opens the list of the reviews on a search, for example a label.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = go, no_json)]
pub struct FindReviews(pub String);

/// Says what just happened, at the bottom right, with a way to take it back or to follow it.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = go, no_json)]
pub struct Tell {
    pub text: gpui_kit::SharedString,
    pub then: Option<(&'static str, Then)>,
    /// How long the line stays.
    pub lasts: Duration,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    Send(Box<Command>),
    Go(Target),
    Run(Run),
}

type Act = dyn Fn(&mut Window, &mut App) + Send + Sync;

/// Takes back a change that only a view knows.
#[derive(Clone)]
pub struct Run(pub Arc<Act>);

impl std::fmt::Debug for Run {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Run")
    }
}

impl PartialEq for Run {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Then {
    pub fn send(command: Command) -> Self {
        Self::Send(Box::new(command))
    }

    pub fn run(back: impl Fn(&mut Window, &mut App) + Send + Sync + 'static) -> Self {
        Self::Run(Run(Arc::new(back)))
    }
}

actions!(
    go,
    [
        Back,
        Forward,
        NewThread,
        NewWindow,
        CloseWindow,
        FindAll,
        FindFile,
        FindText,
        OpenSettings,
        OpenWork,
        OpenTickets,
        OpenReviews,
        OpenQuestions,
        OpenAgents,
        OpenCode,
        OpenTodo,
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

/// The page of one work.
pub fn page_of(row: &RowOf) -> Target {
    match row {
        RowOf::Ticket(ticket) => Target::Ticket(ticket.clone()),
        RowOf::Review(pull) => Target::Review(pull.clone()),
        RowOf::Thread(thread) => Target::Thread(thread.clone()),
    }
}

pub fn go(target: Target) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| window.dispatch_action(Box::new(Go(target.clone())), cx)
}

pub fn open(overlay: Overlay) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| window.dispatch_action(Box::new(Open(overlay.clone())), cx)
}

/// A message at the bottom right. `then` is the name of its button and what the button does.
pub fn tell(
    text: impl Into<gpui_kit::SharedString>,
    then: Option<(&'static str, Then)>,
    window: &mut Window,
    cx: &mut App,
) {
    tell_for(NOTICE, text, then, window, cx);
}

/// The same for an action that leaves after `lasts`: its button goes with it.
pub fn tell_for(
    lasts: Duration,
    text: impl Into<gpui_kit::SharedString>,
    then: Option<(&'static str, Then)>,
    window: &mut Window,
    cx: &mut App,
) {
    window.dispatch_action(Box::new(Tell { text: text.into(), then, lasts }), cx);
}

pub fn run(action: impl Action + Clone) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| window.dispatch_action(Box::new(action.clone()), cx)
}
