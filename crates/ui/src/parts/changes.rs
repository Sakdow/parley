//! What a turn changed, in one line of the chat. The diff itself is in the panel.

use super::{Button, OnClick, Row, file_icon, icon};
use crate::{FileIcon, Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, SharedString, TestSupportExt as _, Window, accesskit::Role, div,
    prelude::*, px,
};
use std::rc::Rc;

const CHIP: f32 = 28.;

/// The lines that a file gains and loses, in their colors.
pub fn line_counts(added: u32, removed: u32, cx: &App) -> impl IntoElement + use<> {
    let c = cx.colors();
    div()
        .row()
        .flex_none()
        .gap(px(6.))
        .type_code()
        .when(added > 0, |el| el.child(div().text_color(c.added).child(format!("+{added}"))))
        .when(removed > 0, |el| el.child(div().text_color(c.removed).child(format!("−{removed}"))))
}

/// A changed file, by its name and its size. A click shows its diff. Without a size, it stands for the files that
/// the line does not name.
#[derive(IntoElement)]
pub struct FileChip {
    id: ElementId,
    name: SharedString,
    added: u32,
    removed: u32,
    on_click: Option<OnClick>,
}

impl FileChip {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, added: u32, removed: u32) -> Self {
        Self { id: id.into(), name: name.into(), added, removed, on_click: None }
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for FileChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let more = self.added == 0 && self.removed == 0;
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(self.name.clone())
            .tab_index(0)
            .row()
            .flex_none()
            .gap(px(6.))
            .h(px(CHIP))
            .px(px(10.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line)
            .type_small()
            .text_color(if more { c.text_faint } else { c.text_soft })
            .when(more, |el| el.border_dashed())
            .child(self.name)
            .child(line_counts(self.added, self.removed, cx))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(c.hover).text_color(c.text))
                    .focus_visible(move |s| s.bg(c.hover).text_color(c.text))
                    .on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// The files of a turn under its last text: their count and size, then the largest files.
#[derive(IntoElement)]
pub struct TurnFiles {
    id: ElementId,
    files: usize,
    added: u32,
    removed: u32,
    chips: Vec<AnyElement>,
    on_review: Option<OnClick>,
}

impl TurnFiles {
    pub fn new(id: impl Into<ElementId>, files: usize, added: u32, removed: u32) -> Self {
        Self { id: id.into(), files, added, removed, chips: Vec::new(), on_review: None }
    }

    pub fn chips(mut self, chips: impl IntoIterator<Item = FileChip>) -> Self {
        self.chips.extend(chips.into_iter().map(IntoElement::into_any_element));
        self
    }

    /// Shows the diff of the turn in the panel.
    pub fn on_review(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_review = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for TurnFiles {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let count =
            if self.files == 1 { "Changed 1 file".to_string() } else { format!("Changed {} files", self.files) };
        let review = self.on_review.map(|action| {
            Button::new("review-turn", "Review")
                .small()
                .quiet()
                .after(Icon::ChevronRight)
                .tip("Diff of the turn, in the panel")
                .on_click(move |event, window, cx| action(event, window, cx))
        });
        div()
            .id(self.id)
            .test_support()
            .col()
            .gap(px(6.))
            .child(
                div()
                    .row()
                    .gap(px(12.))
                    .child(
                        div()
                            .w(px(20.))
                            .flex()
                            .flex_none()
                            .justify_center()
                            .child(icon(Icon::Changes).size(px(size::ICON)).text_color(c.text_soft)),
                    )
                    .child(div().min_w_0().truncate().type_row().text_color(c.text).child(count))
                    .child(line_counts(self.added, self.removed, cx))
                    .child(div().fill())
                    .children(review),
            )
            .child(div().row().flex_wrap().gap(px(6.)).pl(px(32.)).children(self.chips))
    }
}

/// A changed file in a list: whether the user read it, its icon, its name, its folder, its comments and its size. A click
/// shows its diff.
#[derive(IntoElement)]
pub struct FileLine {
    id: ElementId,
    path: SharedString,
    added: u32,
    removed: u32,
    read: bool,
    comments: usize,
    on_click: Option<OnClick>,
}

impl FileLine {
    pub fn new(id: impl Into<ElementId>, path: impl Into<SharedString>, added: u32, removed: u32) -> Self {
        Self { id: id.into(), path: path.into(), added, removed, read: false, comments: 0, on_click: None }
    }

    pub fn read(mut self, read: bool) -> Self {
        self.read = read;
        self
    }

    pub fn comments(mut self, comments: usize) -> Self {
        self.comments = comments;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for FileLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (folder, name) = self.path.rsplit_once('/').unwrap_or(("", self.path.as_ref()));
        let (folder, name) = (folder.to_string(), name.to_string());
        let check = icon(Icon::Check).size(px(size::ICON_SMALL)).text_color(c.text_faint);
        let mark = div().w(px(size::ICON_SMALL)).flex_none().when(self.read, |el| el.child(check));
        let comments = (self.comments > 0).then(|| {
            div()
                .row()
                .gap(px(3.))
                .type_small()
                .text_color(c.text_faint)
                .child(icon(Icon::Message).size(px(12.)))
                .child(self.comments.to_string())
        });
        let said = if self.read { format!("{}, read", self.path) } else { self.path.to_string() };
        let row = Row::new(self.id)
            .name(said)
            .start(mark)
            .child(file_icon(FileIcon::of(&self.path), false))
            .child(div().flex_none().type_code().text_color(if self.read { c.text_soft } else { c.text }).child(name))
            .child(div().min_w_0().truncate().type_small().text_color(c.text_faint).child(folder))
            .end(div().row().gap(px(10.)).children(comments).child(line_counts(self.added, self.removed, cx)));
        match self.on_click {
            Some(action) => row.on_click(move |event, window, cx| action(event, window, cx)),
            None => row,
        }
    }
}
