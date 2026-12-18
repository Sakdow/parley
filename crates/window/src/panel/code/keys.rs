//! The keys of the code. They work in the whole panel, on the file that shows.

use gpui_kit::actions;

actions!(
    code,
    [
        Save,
        Definition,
        About,
        References,
        Rename,
        Fixes,
        GoLine,
        NextProblem,
        PreviousProblem,
        Breakpoint,
        RunTest,
        DebugGo,
        DebugPause,
        DebugOver,
        DebugIn,
        DebugOut,
        DebugStop,
        Forward,
        ToggleTerminal,
    ]
);

pub const CONTEXT: &str = "Code";

/// On the file or the folder under the cursor of the explorer.
pub mod files {
    gpui_kit::actions!(files, [NewFile, NewFolder, Rename, Remove, OpenMenu]);

    pub const CONTEXT: &str = "Files";
}
