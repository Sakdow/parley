//! The files of a pull request, under the name of their folder.

use super::{ChangeLetter, FileChange, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    App, ClickEvent, Div, ElementId, SharedString, Stateful, TestSupportExt as _, Window, accesskit::Role, div,
    prelude::*, px,
};

fn line(id: impl Into<ElementId>, height: f32, cx: &App) -> Stateful<Div> {
    let c = *cx.colors();
    div()
        .id(id.into())
        .role(Role::TreeItem)
        .row()
        .w_full()
        .h(px(height))
        .gap(px(8.))
        .pr(px(10.))
        .rounded(px(size::RADIUS))
        .type_body()
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover))
}

/// How many files the user read.
pub fn tree_head(text: impl Into<SharedString>, cx: &App) -> Div {
    let text = text.into();
    div().px(px(18.)).pt(px(12.)).pb(px(6.)).type_small().text_color(cx.colors().text_faint).child(text)
}

pub fn tree_folder(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    open: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let name = name.into();
    let chevron = if open { Icon::ChevronDown } else { Icon::ChevronRight };
    let folder = line(id, 26., cx)
        .aria_label(name.clone())
        .aria_expanded(open)
        .pl(px(10.))
        .type_small()
        .text_color(cx.colors().text_faint)
        .child(icon(chevron).size(px(11.)))
        .child(div().fill().truncate().child(name))
        .on_click(on_click)
        .test_support();
    div().px(px(8.)).child(folder)
}

/// A file in its folder: the kind of its change, its comments, and if the user read it.
pub struct TreeFile {
    pub path: SharedString,
    pub change: FileChange,
    pub notes: usize,
    pub is_read: bool,
    pub is_open: bool,
}

impl TreeFile {
    pub fn draw(
        self,
        id: impl Into<ElementId>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Div {
        let c = *cx.colors();
        let name = self.path.rsplit('/').next().unwrap_or_default().to_string();
        let notes = (self.notes > 0).then(|| {
            let mark = icon(Icon::Message).size(px(12.));
            div().row().flex_none().gap(px(3.)).type_small().child(mark).child(self.notes.to_string())
        });
        let is_gone = self.change == FileChange::Deleted;
        let file = line(id, 28., cx)
            .aria_label(self.path.clone())
            .aria_selected(self.is_open)
            .pl(px(26.))
            .text_color(if self.is_open { c.text_strong } else { c.text_soft })
            .when(self.is_open, |el| el.bg(c.active))
            .child(ChangeLetter::new(self.change))
            .child(div().fill().truncate().when(is_gone, |el| el.line_through()).child(name))
            .children(notes)
            .when(self.is_read, |el| el.child(icon(Icon::Check).size(px(13.)).flex_none().text_color(c.added)))
            .tooltip(super::tip(self.path))
            .on_click(on_click)
            .test_support();
        div().px(px(8.)).child(file)
    }
}
