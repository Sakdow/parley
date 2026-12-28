//! The design system: colors, text, icons, motion and components.
//!
//! A screen uses only these parts. It never writes a color, a text size or a duration itself. If a
//! screen needs something new, the part comes here first and the gallery shows it.

#![recursion_limit = "256"]

// The macros of the toolkit write `gpui::` in the code that they make.
extern crate gpui_kit as gpui;

mod assets;
pub mod code;
pub mod motion;
mod parts;
mod prose;
mod style;
mod tokens;

pub use assets::{Assets, FileIcon, Icon};
pub use parts::*;
pub use prose::{DiagramView, Document, ExpandDiagram, Folder, OpenPath, is_diagram, markdown, prose};
pub use style::{Fonts, Layout, Type};
pub use tokens::{Design, Hues, Look, Palette, Tokens, parse_color, size};

/// The name that the user sees.
pub const PRODUCT: &str = "Parley";

/// The build that runs. A build for development says so in its title, its mark and its waits, so that the user
/// never confuses it with the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Edition {
    #[default]
    Release,
    Dev,
}

impl gpui_kit::Global for Edition {}

impl Edition {
    pub fn of(cx: &gpui_kit::App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    /// The name of the app in the title of a window.
    pub fn product(self) -> String {
        match self {
            Self::Release => PRODUCT.to_string(),
            Self::Dev => format!("{PRODUCT} Dev"),
        }
    }
}

/// All that a screen needs. The names of the design system win over those of the toolkit.
pub mod prelude {
    pub use crate::{
        AgentRow, AgentState, AgentTitle, AskedQuestion, Avatar, Band, Banner, Button, ChangeLetter, CheckRow, Chip,
        ChipBand, CopyButton, Dot, Drawing, Edition, Emblem, Empty, Field, FileChange, FileChip, FileIcon, FileLine,
        Framed, HuePicker, Icon, Layout, LensHead, LineState, Look, Mark, Menu, Meter, OutputBlock, Pager, Picture,
        PictureChanged, PictureMouse, PictureSource, PictureViewer, Place, PlanList, PlanMark, PostBox, PostRow,
        QueuedMessage, RepoMark, Row, SafeSvg, Segmented, Sign, StatusLine, StepCard, Stepper, SwarmCard, Switch, Tag,
        TaskGroup, TeamRow, ThreadMark, ThreadRow, Toast, Tokens, Tone, ToolLine, TurnFiles, Type, Waves, Wordmark,
        WorkHead, agent_text, agent_timeline, card_rows, code_editor, command_line, crumb, detail_area, dev_badge,
        edge_grip, fact, fact_action, fact_group, fact_line, faint_line, file_icon, floating, floating_at, form_part,
        icon, key_hint, label_line, lens_page, lens_page_with, lens_scroll, lens_section, lens_section_with,
        lens_sections, lens_title, line_counts, look_editor, look_panel, markdown, motion, page_body, page_column,
        page_line, page_link, page_marks, page_section, page_title, picture_block, picture_page, plain_rows, post_feed,
        prose, quote, section_title, shown_lines, size, sub_line, text_area, tip, top_line, two_lines, whole_label,
        with_menu,
    };
    pub use gpui_kit::prelude::FluentBuilder;
    // The toolkit has a `test` attribute too, and it hides the usual one.
    pub use gpui_kit::*;
    pub use std::prelude::v1::test;
}

use gpui_kit::App;

/// Installs the fonts, the components and the colors. Each process and each test calls it one time.
pub fn init(look: Look, cx: &mut App) -> anyhow::Result<()> {
    gpui_kit::init(cx);
    code::context::install(cx);
    gpui_kit::component::set_locale("en");
    cx.text_system().add_fonts(assets::fonts())?;
    look.apply(cx);
    Ok(())
}
