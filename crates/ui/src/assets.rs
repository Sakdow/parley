use gpui_kit::{AssetSource, Result, SharedString};
use std::borrow::Cow;

/// The icons of the app, then those that the components of the toolkit need.
pub struct Assets;

macro_rules! icons {
    ($($variant:ident $file:literal),* $(,)?) => {
        /// All the icons have the same grid of 16 px and the same stroke.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Icon { $($variant),* }

        impl Icon {
            pub const ALL: &[Self] = &[$(Self::$variant),*];

            pub fn path(self) -> &'static str {
                match self { $(Self::$variant => concat!("app/", $file, ".svg")),* }
            }

            fn bytes(path: &str) -> Option<&'static [u8]> {
                match path {
                    $(concat!("app/", $file, ".svg") => Some(include_bytes!(concat!("../assets/icons/", $file, ".svg"))),)*
                    _ => None,
                }
            }
        }
    };
}

icons! {
    ArrowDown "arrow_down", ArrowLeft "arrow_left", ArrowRight "arrow_right", ArrowUp "arrow_up", Attach "attach", Branch "branch", Breakpoint "breakpoint", Bug "bug", Changes "changes", Check "check",
    ChevronDown "chevron_down", ChevronLeft "chevron_left", ChevronRight "chevron_right", ChevronUp "chevron_up", Clock "clock", Close "close",
    Cloud "cloud", Copy "copy", Edit "edit", External "external", Expand "expand", Eye "eye", File "file", Folder "folder",
    Gauge "gauge", Goal "goal", Hide "hide", Layers "layers", Link "link", Lock "lock", Maximize "maximize", Message "message",
    Minimize "minimize", Minus "minus", More "more", Panel "panel", Pause "pause", Phone "phone", Play "play", Plus "plus", Pull "pull", Pulse "pulse",
    Refresh "refresh", Repo "repo", Restore "restore", Rule "rule", Search "search", Settings "settings", Setup "setup", Shrink "shrink", Shuffle "shuffle",
    Sidebar "sidebar", Skill "skill", Spinner "spinner", StepIn "step_in", StepOut "step_out", StepOver "step_over", Stop "stop",
    Team "team", Terminal "terminal", Test "test", Trash "trash", Unmaximize "unmaximize", Warning "warning", Window "window",
}

macro_rules! brand {
    ($($file:literal),* $(,)?) => {
        /// The pieces of the mark of the app. Each one is a layer that the app colors.
        fn brand(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("brand/", $file, ".svg") => Some(include_bytes!(concat!("../assets/brand/", $file, ".svg"))),)*
                _ => None,
            }
        }
    };
}

brand! {
    "you", "claude", "you_small", "claude_small", "wave_you_dot", "wave_claude_dot",
    "wave_you_1", "wave_you_2", "wave_you_3", "wave_claude_1", "wave_claude_2", "wave_claude_3",
    "wave_small_you_dot", "wave_small_claude_dot", "wave_small_you_1", "wave_small_you_2", "wave_small_claude_1",
    "wave_small_claude_2",
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match Icon::bytes(path).or_else(|| brand(path)) {
            Some(bytes) => Ok(Some(Cow::Borrowed(bytes))),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}

pub const SANS: &str = "Geist";
pub const MONO: &str = "Geist Mono";

pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    macro_rules! font {
        ($($name:literal),* $(,)?) => {
            vec![$(Cow::Borrowed(include_bytes!(concat!("../assets/fonts/", $name, ".ttf")).as_slice())),*]
        };
    }
    font![
        "Geist-Regular",
        "Geist-Medium",
        "Geist-SemiBold",
        "Geist-Italic",
        "GeistMono-Regular",
        "GeistMono-Medium",
        "GeistMono-Italic",
    ]
}
