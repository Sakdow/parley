//! The name of what is open, in its bar. A click opens the list of the others.

use super::{OnClick, file_icon, icon, tip};
use crate::{FileIcon, Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    App, ClickEvent, ElementId, SharedString, TestSupportExt as _, Window, accesskit::Role, div, prelude::*, px,
};
use std::rc::Rc;

#[derive(IntoElement)]
pub struct FilePick {
    id: ElementId,
    name: SharedString,
    label: SharedString,
    icon: Option<FileIcon>,
    about: Option<SharedString>,
    code: bool,
    open: bool,
    on_click: Option<OnClick>,
}

impl FilePick {
    /// `label` tells what the click does, for a reader of the screen.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            label: label.into(),
            icon: None,
            about: None,
            code: false,
            open: false,
            on_click: None,
        }
    }

    /// The icon and the whole path of a file.
    pub fn path(mut self, path: impl Into<SharedString>) -> Self {
        let path = path.into();
        self.icon = Some(FileIcon::of(&path));
        self.about = Some(path);
        self
    }

    /// The name comes from the code.
    pub fn code(mut self) -> Self {
        self.code = true;
        self
    }

    /// Its list shows.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for FilePick {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let code = self.code;
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(self.label)
            .aria_expanded(self.open)
            .tab_index(0)
            .row()
            .min_w_0()
            .h(px(size::BUTTON))
            .gap(px(7.))
            .px(px(7.))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .text_color(if code { c.text_soft } else { c.text_strong })
            .when_else(self.open, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover).text_color(c.text_strong)))
            .focus_visible(move |s| s.bg(c.hover))
            .when_some(self.about, |el, about| el.tooltip(tip(about)))
            .children(self.icon.map(|glyph| file_icon(glyph, false)))
            .child(div().min_w_0().truncate().when(code, |el| el.type_code().type_small()).child(self.name))
            .child(icon(Icon::ChevronDown).size(px(12.)))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}
