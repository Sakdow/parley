use super::OnClick;
use crate::{Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, SharedString, StyleRefinement, Styled, TestSupportExt as _, Window,
    div, prelude::*, px,
};
use std::rc::Rc;

/// One line of a list that the user can pick. All the lists of the app use it.
#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    name: Option<SharedString>,
    start: Option<AnyElement>,
    children: Vec<AnyElement>,
    end: Option<AnyElement>,
    selected: bool,
    style: StyleRefinement,
    on_click: Option<OnClick>,
}

impl Row {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            name: None,
            start: None,
            children: Vec::new(),
            end: None,
            selected: false,
            style: StyleRefinement::default(),
            on_click: None,
        }
    }

    /// What a screen reader says. Give it if the row has more than one text.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn start(mut self, element: impl IntoElement) -> Self {
        self.start = Some(element.into_any_element());
        self
    }

    pub fn end(mut self, element: impl IntoElement) -> Self {
        self.end = Some(element.into_any_element());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl Styled for Row {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for Row {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Row {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let mut row = div()
            .id(self.id)
            .test_support()
            .role(gpui_kit::accesskit::Role::ListItem)
            .when_some(self.name, |el, name| el.aria_label(name))
            .aria_selected(self.selected)
            .row()
            .gap(px(8.))
            .w_full()
            .min_h(px(size::NAV_ROW))
            .px(px(8.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line.opacity(0.))
            .when(self.selected, |el| el.bg(c.active))
            .children(self.start)
            .child(div().row().fill().gap(px(8.)).children(self.children))
            .children(self.end)
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer()
                    .tab_index(0)
                    .focus_visible(move |s| s.border_color(c.text_strong))
                    .when(!self.selected, |el| el.hover(move |s| s.bg(c.hover)))
                    .on_click(move |event, window, cx| action(event, window, cx))
            });
        row.style().refine(&self.style);
        row
    }
}

/// Rows one under the other, without a card, such as the files of a pull request.
pub fn plain_rows<E: IntoElement>(rows: impl IntoIterator<Item = E>) -> Div {
    div().col().gap(px(2.)).children(rows)
}

/// A title and a line of help under it.
pub fn two_lines(title: impl IntoElement, detail: impl IntoElement, cx: &App) -> Div {
    div()
        .col()
        .fill()
        .child(div().truncate().child(title))
        .child(div().type_small().text_color(cx.colors().text_faint).truncate().child(detail))
}

/// A card with one line between its rows. The border of a `Row` is for the keyboard focus, so the
/// line is on a box around it.
pub fn card_rows<E: IntoElement>(rows: impl IntoIterator<Item = E>, cx: &App) -> Div {
    let line = cx.colors().line;
    div().card(cx).children(
        rows.into_iter().enumerate().map(move |(index, row)| {
            div().w_full().when(index > 0, |el| el.border_t_1().border_color(line)).child(row)
        }),
    )
}
