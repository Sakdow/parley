mod asked;
mod badge;
mod button;
mod changes;
mod chat;
mod check;
mod chip;
mod command;
mod control;
mod editor;
mod field;
mod file_icon;
mod floating;
mod lens;
mod mark;
mod note;
mod output;
mod page;
mod picture;
mod row;
mod sign;
mod swarm;
mod team;
mod thread_row;
mod work;

pub use asked::AskedQuestion;
pub use badge::{Avatar, ChangeLetter, FileChange, RepoMark};
pub use button::Button;
pub use changes::{FileChip, FileLine, TurnFiles, line_counts};
pub use chat::{PlanList, PlanMark, QueuedMessage, StatusLine, StepCard};
pub use check::CheckRow;
pub use chip::Chip;
pub use command::{CopyButton, command_line};
pub use control::{Dot, Meter, Segmented, Stepper, Switch, Tag, Tone, edge_grip, icon, key_hint, whole_label};
pub use editor::code_editor;
pub use field::{Field, detail_area, text_area};
pub use file_icon::file_icon;
pub use floating::{Menu, Place, floating, floating_at, tip, with_menu};
pub use lens::{
    ChipBand, LensHead, Pager, lens_page, lens_page_with, lens_scroll, lens_section, lens_section_with, lens_sections,
    lens_title,
};
pub use mark::{Mark, Waves, Wordmark, dev_badge};
pub use note::{Banner, Empty, Toast, section_title};
pub use output::{OutputBlock, shown_lines};
pub use page::{
    fact, fact_action, fact_group, fact_line, faint_line, form_part, label_line, page_body, page_column, page_line,
    page_link, page_marks, page_section, page_title, sub_line,
};
pub use picture::{
    Picture, PictureChanged, PictureMouse, PictureSource, PictureViewer, SafeSvg, SystemClipboard, picture_block,
    picture_page,
};
pub(crate) use picture::{open_picture, picture_level};
pub use row::{Row, card_rows, plain_rows, two_lines};
pub use sign::{
    Band, Drawing, Emblem, Framed, HuePicker, Sign, crumb, drawing, look_editor, look_panel, tinted, top_line,
};
pub use swarm::{AgentRow, PostBox, SwarmCard, TaskGroup, agent_timeline};
pub use team::{AgentState, AgentTitle, PostRow, TeamRow, agent_text, post_feed, quote};
pub use thread_row::{ThreadMark, ThreadRow};
pub use work::{LineState, ToolLine, WorkHead};

use gpui_kit::{App, ClickEvent, Window};
use std::rc::Rc;

pub(crate) type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
/// What a control does with its new value.
pub(crate) type On<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
