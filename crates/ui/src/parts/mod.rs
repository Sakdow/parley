mod button;
mod command;
mod control;
mod editor;
mod field;
mod floating;
mod mark;
mod note;
mod page;
mod row;
mod tabs;

pub use button::Button;
pub use command::{CopyButton, command_line};
pub use control::{Dot, Meter, Segmented, Switch, Tone, icon, key_hint};
pub use editor::code_editor;
pub use field::{Field, detail_area, markdown, prose, text_area};
pub use floating::{Menu, Place, floating, floating_at, tip};
pub use mark::{Mark, Waves, Wordmark, dev_badge};
pub use note::{Banner, Empty, Toast, section_title};
pub use page::{
    fact, fact_group, fact_line, page_body, page_column, page_line, page_link, page_marks, page_section, page_title,
};
pub use row::{Row, card_rows, two_lines};
pub use tabs::{Tab, Tabs};

use gpui_kit::{App, ClickEvent, Window};
use std::rc::Rc;

pub(crate) type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
/// What a control does with its new value.
pub(crate) type On<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
