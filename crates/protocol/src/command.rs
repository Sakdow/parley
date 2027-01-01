use crate::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What a window asks the engine to do. The id of the command makes a second send harmless.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    CreateWorkspace {
        name: String,
        roots: Vec<PathBuf>,
    },
    RenameWorkspace {
        workspace: WorkspaceId,
        name: String,
    },
    SetWorkspaceLook {
        workspace: WorkspaceId,
        look: WorkspaceLook,
    },
    /// The engine keeps a copy of the image, then puts it in the look.
    SetWorkspaceImage {
        workspace: WorkspaceId,
        slot: ImageSlot,
        source: PathBuf,
    },
    AddRepo {
        workspace: WorkspaceId,
        path: PathBuf,
    },
    RemoveRepo {
        workspace: WorkspaceId,
        repo: RepoId,
    },
    /// A repository that the user removed comes back at its place in the list.
    PutRepoBack {
        workspace: WorkspaceId,
        repo: RepoId,
        at: usize,
    },
    /// The folder of the repository is now `path`. Its threads and the maintainer follow it.
    MoveRepo {
        repo: RepoId,
        path: PathBuf,
    },
    RemoveWorkspace {
        workspace: WorkspaceId,
    },
    UpdateSettings(Box<Settings>),
    /// An empty token deletes it from the keyring.
    SetForgeToken {
        token: String,
    },

    CreateThread(NewThread),
    /// Continues a session that Claude Code has on this computer.
    ResumeSession {
        workspace: WorkspaceId,
        session: String,
        cwd: PathBuf,
        title: String,
    },
    Send(Outgoing),
    /// Acts on a message that waits for the end of the turn and that Claude Code does not have yet.
    Queued {
        turn: TurnId,
        action: QueuedAction,
    },
    Stop {
        thread: ThreadId,
    },
    /// Stops the subagents of the thread that work in the background, or one call of the background. The turn goes on.
    StopAgents {
        thread: ThreadId,
        /// The call that started a subagent or a command. `None` stops all the subagents.
        #[serde(default)]
        agent: Option<String>,
    },
    Resume {
        thread: ThreadId,
    },
    /// The user writes to the subagents of a thread. They read it in the reply of their next team tool.
    Post {
        thread: ThreadId,
        /// `None` for the whole team.
        to: Option<Member>,
        text: String,
        /// The question that the post answers.
        answers: Option<PostId>,
    },
    Rename {
        thread: ThreadId,
        title: String,
    },
    /// Keeps what the user writes in the message box of a thread. An empty text removes it.
    Draft {
        thread: ThreadId,
        text: String,
    },
    Archive {
        thread: ThreadId,
    },
    /// The thread is in the lists again.
    Unarchive {
        thread: ThreadId,
    },
    AddSubject {
        thread: ThreadId,
        subject: Subject,
    },
    RemoveSubject {
        thread: ThreadId,
        subject: Subject,
    },
    SetMode {
        thread: ThreadId,
        mode: Mode,
    },
    /// Turns Remote Control on or off. On starts Claude Code if it does not run.
    SetRemote {
        thread: ThreadId,
        on: bool,
    },
    SetModel {
        thread: ThreadId,
        model: Option<String>,
    },
    /// Claude Code takes it at its start: the process starts again before the next message.
    SetEffort {
        thread: ThreadId,
        effort: Option<Effort>,
    },
    MuteServer {
        thread: ThreadId,
        server: String,
        muted: bool,
    },
    /// Starts the Claude process of the thread again before the next message, for example to connect a server again.
    Reload {
        thread: ThreadId,
    },
    /// Looks for Claude Code again.
    CheckClaude,
    /// Claude Code opens the browser, and the user signs in there. `Live::Claude` tells the rest. Then the threads that
    /// stopped for the login go on.
    SignIn,
    CancelSignIn,
    /// Looks again at what the app needs. The windows get `Live::Setup` if something changed.
    CheckSetup,
    /// Looks for a new version of the app now. With the automatic updates, the engine also installs it beside the
    /// current one. `Live::Update` tells the rest.
    CheckUpdate,
    /// Installs the new version of the app, with the automatic updates or without them.
    InstallUpdate,
    /// Writes the name and the email of the commits in the Git settings of the user, for all the repositories.
    SetIdentity {
        name: String,
        email: String,
    },
    /// Summarizes the thread and continues in a new one.
    StartFresh {
        thread: ThreadId,
    },
    Decide {
        decision: DecisionId,
        answer: Answer,
    },
    /// The user changes the answer of a closed question. The engine forgets a closed question, so the window gives it.
    /// Claude gets the new answer a few seconds later, and `KeepAnswer` takes it back before.
    ChangeAnswer {
        decision: Box<Decision>,
        answer: Answer,
    },
    KeepAnswer {
        decision: DecisionId,
    },
    Restore {
        checkpoint: CheckpointId,
    },
    /// Takes one block of the changes since the checkpoint out of its file, or puts it back.
    RevertBlock {
        checkpoint: CheckpointId,
        block: RevertedBlock,
        /// The other name of a renamed file.
        old_path: Option<String>,
    },
    /// Claude forgets the turns after `turn`. With `text`, Claude also forgets `turn`, and `text` leaves in its place.
    /// `files` puts the files back as they were at that point of the conversation.
    Rewind {
        thread: ThreadId,
        turn: TurnId,
        files: bool,
        text: Option<String>,
    },
    /// A new thread `id` continues the conversation of `thread` until the end of `turn`. `thread` stays as it is.
    Branch {
        id: ThreadId,
        thread: ThreadId,
        turn: TurnId,
    },

    WatchPull {
        url: String,
    },
    /// Reads the pull requests again now.
    CheckPulls,
    LaunchReview(ReviewLaunch),
    /// An empty token deletes it from the keyring.
    SetTrackerToken {
        token: String,
    },
    /// Reads the tickets again now.
    CheckTickets,
    /// Reads one ticket from its link or its key, and keeps it.
    WatchTicket {
        text: String,
    },
    EditTicket {
        ticket: TicketId,
        edit: TicketEdit,
    },
    /// Writes a comment on the ticket, after a delay.
    CommentTicket {
        ticket: TicketId,
        text: String,
    },
    CancelComment {
        ticket: TicketId,
    },
    LaterTicket {
        ticket: TicketId,
        on: bool,
    },

    StartWork(Box<WorkStart>),
    /// A message about one step of a work, whatever the step where Claude is.
    AskStep {
        step: String,
        message: Outgoing,
    },
    /// The user read the result of the step that waits. The next step gets `note`, when it is not empty.
    GoOn {
        work: WorkId,
        note: String,
    },
    /// Runs a step again. The results after it stay, and show that they can be wrong.
    RedoStep {
        work: WorkId,
        step: String,
        note: String,
    },
    /// No other step starts, or the work goes on. A work that the user ended too early goes on too.
    PauseWork {
        work: WorkId,
        on: bool,
    },
    /// Replaces the steps that did not start. A work that ended goes on with them.
    PlanSteps {
        work: WorkId,
        steps: Vec<PlannedStep>,
    },
    /// The work ends where it is.
    EndWork {
        work: WorkId,
    },
    JoinReview {
        pull: PullId,
        thread: ThreadId,
    },
    DetachReview {
        pull: PullId,
    },
    /// Opens a work thread about a pull request of the user.
    TreatPull {
        pull: PullId,
        workspace: WorkspaceId,
    },
    /// Asks Claude to answer the comments of a pull request of the user and to solve its conflict, in its work thread.
    /// The engine writes the message from the text `treat`.
    AddressPull {
        pull: PullId,
        workspace: WorkspaceId,
        turn: TurnId,
    },
    /// Makes the conversation of a review without a pass, for a question about the pull request.
    TalkReview {
        pull: PullId,
        workspace: WorkspaceId,
    },
    EditReview {
        pull: PullId,
        general: Option<String>,
        verdict: Option<Verdict>,
    },
    MarkRead {
        pull: PullId,
        path: String,
        read: bool,
    },
    /// Keeps a thread, a review or a ticket in the sidebar.
    Pin {
        what: RowOf,
        on: bool,
    },
    IgnoreName {
        pull: PullId,
        name: String,
    },
    AddMessage {
        pull: PullId,
        anchor: Anchor,
        kind: MessageKind,
        text: String,
    },
    EditMessage {
        message: MessageId,
        text: Option<String>,
        kind: Option<MessageKind>,
    },
    /// Puts back the text that Claude wrote.
    ResetMessage {
        message: MessageId,
    },
    Shorten {
        message: MessageId,
    },
    Discard {
        message: MessageId,
    },
    Recover {
        message: MessageId,
    },
    /// Drops a comment that the user wrote. A point of Claude stays, so the user can put it back.
    DeleteMessage {
        message: MessageId,
    },
    Fix {
        message: MessageId,
        thread: FixTarget,
    },
    /// Asks Claude to correct the checks of a pull request that failed. The engine writes the message from the text
    /// `checks`, and sends it in the thread as the user's.
    FixChecks {
        thread: ThreadId,
        turn: TurnId,
        pull: PullId,
    },
    /// Sends the review as one review of the forge, after a delay: each message that the user did not leave out, the
    /// general message and the verdict.
    SendReview {
        pull: PullId,
    },
    CancelSend {
        pull: PullId,
    },
    /// The user read these points of Claude and wants them in the review. A point that was left out comes back.
    KeepMessages {
        messages: Vec<MessageId>,
    },
    /// Merges the pull request on the forge, after a delay. Only the user asks for it.
    MergePull {
        pull: PullId,
    },
    /// The user does not merge this commit now. The pull request then asks nothing, and the merge stays possible.
    PutOffMerge {
        pull: PullId,
    },
    /// Closes the pull request on the forge without a merge, after a delay.
    ClosePull {
        pull: PullId,
    },
    /// Takes back a merge or a close that waits, or forgets the one that the forge refused.
    CancelEnd {
        pull: PullId,
    },
    /// Asks a person of the forge for a review.
    AskReviewer {
        pull: PullId,
        login: String,
    },
    /// Forgets a pull request that the user added with its link.
    UnwatchPull {
        pull: PullId,
    },
    /// Writes on the forge under a talk. `Live::Answered` tells when the forge has it.
    AnswerTalk {
        pull: PullId,
        place: Option<TalkPlace>,
        text: String,
    },
    /// Deletes from the forge the review that has this message. Its messages become drafts again.
    TakeBack {
        message: MessageId,
    },
    /// Replaces a text of [`PromptInfo`], for all the repositories or for the one with this slug.
    SavePrompt {
        key: String,
        repo: Option<String>,
        text: String,
    },
    ResetPrompt {
        key: String,
        repo: Option<String>,
    },

    WriteFile {
        repo: RepoId,
        path: String,
        text: String,
        base: String,
    },
    /// Gives the language servers a text that is not on the disk. Their problems come as `Live::Problems`. `None` gives
    /// them the text of the disk again, as a save or a read of the file does.
    EditFile {
        repo: RepoId,
        path: String,
        text: Option<String>,
    },
    ApplyEdits {
        repo: RepoId,
        edits: Vec<TextEdit>,
    },
    CreateFolder {
        repo: RepoId,
        path: String,
    },
    /// A new name or a new folder. It never replaces a file that exists.
    MoveEntry {
        repo: RepoId,
        from: String,
        to: String,
    },
    /// Moves a file or a folder to the trash of the system.
    RemoveEntry {
        repo: RepoId,
        path: String,
    },
    /// Takes back the last entry that went to the trash from this path. It never replaces a file that exists.
    RestoreEntry {
        repo: RepoId,
        path: String,
    },
    /// Makes a worktree on `branch`, or on a new branch that starts at the last commit of the default branch.
    AddCopy {
        repo: RepoId,
        branch: Option<String>,
    },
    /// Removes a worktree and keeps its branch. The thread that works there closes. Without `lose`, it refuses when work
    /// is lost.
    RemoveCopy {
        copy: RepoId,
        lose: bool,
    },
    /// Merges the default branch of the remote into the branch of the folder.
    UpdateCopy {
        copy: RepoId,
    },
    Deliver(DeliveryPlan),
    Todo(TodoCommand),

    /// Links a Claude session to the source of the app. It studies the errors of the app.
    LinkMaintainer {
        workspace: WorkspaceId,
        source: PathBuf,
    },
    UnlinkMaintainer,
    ReportFault(FaultReport),
    StudyFault {
        fault: FaultId,
    },
    /// Opens a work thread that makes the correction.
    FixFault {
        fault: FaultId,
        thread: ThreadId,
    },
    /// Drops the correction of Claude. The cause that the study found stays.
    RefuseFix {
        fault: FaultId,
    },
    IgnoreFault {
        fault: FaultId,
        ignored: bool,
    },
    /// The user says whether the code of the app is wrong. A study does not change it after that.
    ClassifyFault {
        fault: FaultId,
        app: bool,
    },
    /// `false` opens it again.
    MarkFaultFixed {
        fault: FaultId,
        fixed: bool,
    },
    RunTest {
        repo: RepoId,
        test: TestCase,
    },
    Debug {
        repo: RepoId,
        action: DebugAction,
    },
    /// Installs the program that `LanguageState::Missing` names. If it is there, starts its server again.
    InstallLanguage {
        repo: RepoId,
        language: String,
    },
}

impl Command {
    /// These commands do not wait behind the other work of a thread.
    pub fn is_urgent(&self) -> bool {
        matches!(
            self,
            Self::Stop { .. }
                | Self::StopAgents { .. }
                | Self::Decide { .. }
                | Self::KeepAnswer { .. }
                | Self::CancelSend { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewThread {
    /// The window chooses the id, so it can show the thread before the answer.
    pub id: ThreadId,
    pub workspace: WorkspaceId,
    pub subjects: Vec<Subject>,
    pub mode: Mode,
    pub model: Option<String>,
    /// `None` takes the effort of the settings.
    #[serde(default)]
    pub effort: Option<Effort>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outgoing {
    pub thread: ThreadId,
    pub turn: TurnId,
    pub text: String,
    pub attachments: Vec<Attachment>,
    pub when: SendWhen,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueuedAction {
    Edit {
        text: String,
    },
    Remove,
    /// Claude reads it at its next step, or at once when no turn runs.
    SendNow,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendWhen {
    /// Corrects the turn that runs.
    #[default]
    Now,
    AfterTurn,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewLaunch {
    pub pull: PullId,
    pub workspace: WorkspaceId,
    /// What must hold after the pull request, in the words of the user. Empty when the user gives nothing.
    #[serde(default)]
    pub intent: String,
    /// Files or one question that Claude looks at first. Empty when the user gives nothing.
    #[serde(default)]
    pub focus: String,
    pub repos: Vec<RepoId>,
    /// The pass starts from scratch: a new conversation, and the drafts of Claude go.
    #[serde(default)]
    pub fresh: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixTarget {
    /// The thread the review is joined to.
    Joined,
    Thread {
        thread: ThreadId,
    },
    New {
        workspace: WorkspaceId,
        thread: ThreadId,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DebugAction {
    Start { test: Option<TestCase>, program: Option<String> },
    Breakpoints { path: String, lines: Vec<u32> },
    Continue,
    StepOver,
    StepIn,
    StepOut,
    Pause,
    Expand { variable: i64 },
    Stop,
}

/// Why the engine did not do a command. The window puts the code into words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    pub code: RefusalCode,
    pub detail: String,
}

impl Refusal {
    pub fn new(code: RefusalCode, detail: impl Into<String>) -> Self {
        Self { code, detail: detail.into() }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.code, self.detail)
    }
}

impl std::error::Error for Refusal {}

impl RefusalCode {
    /// The name in the logs and in the code of an error of the app.
    pub fn name(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::WrongState => "wrong_state",
            Self::Expired => "expired",
            Self::Changed => "changed",
            Self::NotConfigured => "not_configured",
            Self::Offline => "offline",
            Self::ClaudeMissing => "claude_missing",
            Self::Invalid => "invalid",
            Self::TooLarge => "too_large",
            Self::NoClone => "no_clone",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusalCode {
    NotFound,
    /// The object is not in a state that permits the command.
    WrongState,
    /// The question no longer waits for an answer.
    Expired,
    /// The file changed on the disk.
    Changed,
    NotConfigured,
    Offline,
    ClaudeMissing,
    Invalid,
    /// The file is too large to show.
    TooLarge,
    /// No folder where the app looks for repositories holds a clone of the pull request.
    NoClone,
    Failed,
}
