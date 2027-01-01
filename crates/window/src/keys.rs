//! The shortcuts. This list is the only one: the window binds it, and the settings, the sidebar and the palette show it.

mod choice;

use crate::{
    client::{Ask as _, News},
    go::*,
    panel::{
        code::keys::{self as code, files},
        pull,
    },
    thread::{composer, find, rewind as message},
};
pub use choice::{Problem, Shortcuts};
use gpui_kit::{Action, App, SharedString};
use protocol::replica::Touch;
use std::{any::TypeId, collections::BTreeMap};

/// The keys that work in one place.
pub struct Group {
    /// The name that the view gives to `key_context`. `None` is the whole window.
    pub context: Option<&'static str>,
    pub title: &'static str,
    pub keys: &'static [Key],
}

pub struct Key {
    /// The name of the action in `Settings.shortcuts`. A new name drops the choice of the user.
    pub id: &'static str,
    /// The word `secondary` is Ctrl on Linux and Cmd on macOS.
    default: &'static str,
    /// The default keys on macOS, if they are not the same.
    mac: Option<&'static str>,
    pub label: &'static str,
    kind: TypeId,
    action: fn() -> Box<dyn Action>,
}

macro_rules! keys {
    ($($id:literal $default:literal $(/ $mac:literal)? $action:path, $label:literal;)*) => {
        &[$(Key {
            id: $id,
            default: $default,
            mac: [$($mac,)?].first().copied(),
            label: $label,
            kind: TypeId::of::<$action>(),
            action: || Box::new($action),
        }),*]
    };
}

/// In the order of the settings page. At the same place, the keys of a group win over the keys of the groups before it.
pub const ALL: &[Group] = &[
    Group {
        context: None,
        title: "Global",
        keys: keys![
            "search.all" "secondary-k" FindAll, "Search everything";
            "search.file" "secondary-p" FindFile, "Go to file";
            "search.text" "secondary-shift-f" FindText, "Search in files";
            "thread.new" "secondary-n" NewThread, "New thread";
            "window.new" "secondary-shift-n" NewWindow, "New window";
            "window.close" "secondary-w" CloseWindow, "Close window";
            "message.write" "secondary-i" FocusMessage, "Write a message";
            "message.attach" "secondary-l" AddSelection, "Attach selection";
            "context.show" "secondary-j" ToggleTray, "Show Claude’s context";
            "question.next" "secondary-." NextDecision, "Next question";
            "detail.next" "secondary-o" NextDetail, "Change detail level";
            "work.open" "secondary-shift-h" OpenWork, "Open work";
            "tickets.open" "secondary-t" OpenTickets, "Open tickets";
            "review.open" "secondary-shift-r" OpenReviews, "Open reviews";
            "questions.open" "secondary-shift-q" OpenQuestions, "Open questions";
            "agents.open" "secondary-shift-a" OpenAgents, "Open agents";
            "code.open" "secondary-e" OpenCode, "Open workspace code";
            "todo.open" "secondary-d" OpenTodo, "Open todo";
            "review.launch" "secondary-r" LaunchReview, "Start review";
            "sidebar.toggle" "secondary-b" ToggleSidebar, "Toggle threads";
            "panel.toggle" "secondary-shift-b" TogglePanel, "Toggle panel";
            "thread.fold" "secondary-shift-m" ToggleThread, "Toggle thread";
            "settings.open" "secondary-," OpenSettings, "Open settings";
            "page.back" "alt-left" Back, "Go back";
            "page.forward" "alt-right" Forward, "Go forward";
            "overlay.close" "escape" Close, "Close what’s open";
            "frames.toggle" "secondary-shift-p" ToggleFrames, "Measure render speed";
            "app.quit" "secondary-q" Quit, "Quit";
        ],
    },
    Group {
        context: Some(code::CONTEXT),
        title: "Code",
        keys: keys![
            "file.save" "secondary-s" code::Save, "Save";
            "code.definition" "f12" code::Definition, "Go to definition";
            "code.references" "shift-f12" code::References, "Find references";
            "code.about" "alt-f12" code::About, "Show docs";
            "code.rename" "f2" code::Rename, "Rename";
            "code.fixes" "alt-enter" code::Fixes, "Show fixes";
            "file.line" "secondary-g" code::GoLine, "Go to line";
            "problem.next" "f8" code::NextProblem, "Next problem";
            "problem.previous" "shift-f8" code::PreviousProblem, "Previous problem";
            "change.next" "f7" code::NextFile, "Next changed file";
            "change.previous" "shift-f7" code::PreviousFile, "Previous changed file";
            "test.run" "secondary-shift-t" code::RunTest, "Run test";
            "debug.breakpoint" "f9" code::Breakpoint, "Set breakpoint";
            "debug.start" "f5" code::DebugGo, "Debug or continue";
            "debug.pause" "f6" code::DebugPause, "Pause";
            "debug.over" "f10" code::DebugOver, "Step over";
            "debug.into" "f11" code::DebugIn, "Step into";
            "debug.out" "shift-f11" code::DebugOut, "Step out";
            "debug.stop" "shift-f5" code::DebugStop, "Stop debugging";
            "code.forward" "alt-right" code::Forward, "Go forward";
        ],
    },
    Group {
        context: Some(files::CONTEXT),
        title: "Files",
        keys: keys![
            "entry.file" "alt-n" files::NewFile, "New file";
            "entry.folder" "alt-shift-n" files::NewFolder, "New folder";
            "entry.rename" "f2" files::Rename, "Rename file or folder";
            "entry.remove" "delete" / "cmd-backspace" files::Remove, "Move to trash";
            "entry.menu" "shift-f10" files::OpenMenu, "Open menu";
        ],
    },
    Group {
        context: Some(pull::CONTEXT),
        title: "Review",
        keys: keys![
            "review.send" "secondary-shift-enter" pull::SendReview, "Check and send review";
            "review.next" "f7" pull::NextFile, "Next file";
            "review.previous" "shift-f7" pull::PreviousFile, "Previous file";
        ],
    },
    Group {
        context: Some(find::CONTEXT),
        title: "Thread",
        keys: keys![
            "thread.find" "secondary-f" find::FindInThread, "Find in thread";
        ],
    },
    Group {
        context: Some(composer::TEXT),
        title: "Message box",
        keys: keys![
            "message.queue" "alt-enter" composer::QueueMessage, "Send after the turn";
            "message.recall" "up" composer::RecallMessage, "Recall last message";
        ],
    },
    Group {
        context: Some(message::CONTEXT),
        title: "Message menu",
        keys: keys![
            "message.edit" "e" message::EditMessage, "Edit and rerun";
            "message.resume" "r" message::ResumeHere, "Resume from here";
            "message.branch" "n" message::BranchHere, "New thread from here";
        ],
    },
];

/// Binds the default keys, then follows the choices of the user.
pub fn bind(cx: &mut App) {
    apply(&BTreeMap::new(), cx);
    let client = cx.client();
    let mut last = BTreeMap::new();
    cx.subscribe(&client, move |client, news, cx| {
        if matches!(news, News::Loaded | News::Touch(Touch::Shell)) {
            let chosen = client.read(cx).replica.settings.shortcuts.clone();
            if chosen != last {
                apply(&chosen, cx);
                last = chosen;
            }
        }
    })
    .detach();
}

/// Binds the keys with the choices of the user, in place of the keys of the last call.
pub fn apply(chosen: &BTreeMap<String, String>, cx: &mut App) {
    let next = Shortcuts::new(ALL, chosen, cx.platform_info().os);
    for problem in &next.problems {
        tracing::warn!(code = "keys.choice", ?problem, "A shortcut of the settings does not apply");
    }
    let mut bindings = cx.try_global::<Shortcuts>().map(|last| last.removed(cx)).unwrap_or_default();
    bindings.extend(next.bindings(cx));
    cx.bind_keys(bindings);
    cx.set_global(next);
}

/// The keys of an action, for the hint next to its button. It is empty if the action has no keys.
pub fn of<A: Action>(cx: &App) -> SharedString {
    cx.try_global::<Shortcuts>().and_then(|keys| keys.name(|key| key.kind == TypeId::of::<A>())).unwrap_or_default()
}

/// The name of keys that the user cannot change, for example `secondary-enter` in a dialog.
pub fn fixed(keys: &str, cx: &App) -> String {
    choice::name_of(keys, cx.platform_info().os)
}
