//! What a turn changed, in one line of the chat. The diff itself is in the panel.

use super::{Button, OnClick, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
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
            .gap(px(10.))
            .pt(px(12.))
            .border_t_1()
            .border_color(c.line)
            .child(
                div()
                    .row()
                    .gap(px(8.))
                    .text_color(c.text_soft)
                    .child(icon(Icon::Changes).size(px(size::ICON_SMALL)).text_color(c.text_faint))
                    .child(div().min_w_0().truncate().child(count))
                    .child(line_counts(self.added, self.removed, cx))
                    .child(div().fill())
                    .children(review),
            )
            .child(div().row().flex_wrap().gap(px(6.)).children(self.chips))
    }
}
