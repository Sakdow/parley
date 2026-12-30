//! The fields of a ticket: the ones that the user changes, then the ones to read.

use super::{Avatar, Dot, OnClick, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Hsla, SharedString, Stateful, TestSupportExt as _, Window,
    accesskit::Role, base::ObservedElement, div, prelude::*, px,
};
use std::rc::Rc;

/// The fields that the user can change, in one card.
pub fn field_card(rows: impl IntoIterator<Item = impl IntoElement>, cx: &App) -> Div {
    let c = cx.colors();
    let card = div().col().p(px(4.)).rounded(px(size::RADIUS_CARD)).border_1().border_color(c.line).bg(c.raised);
    card.children(rows)
}

/// The place of a dot before the name of an item of a menu, on the first line of the item.
pub fn menu_dot(hue: Hsla) -> Div {
    div().row().justify_center().flex_none().w(px(size::ICON_SMALL)).h(px(20.)).child(Dot::hue(hue))
}

/// A menu with a search over its choices. `note` says what happens in place of the choices.
pub fn pick_menu(
    name: impl Into<SharedString>,
    search: impl IntoElement,
    rows: impl IntoIterator<Item = impl IntoElement>,
    note: Option<impl Into<SharedString>>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let note = note.map(|note| div().px(px(8.)).py(px(5.)).text_color(c.text_faint).child(note.into()));
    let rows = div().id("choices").role(Role::ListBox).aria_label(name).col().pt(px(4.)).children(rows).children(note);
    div().floating(cx).type_body().text_color(c.text).col().w(px(240.)).p(px(4.)).child(search).child(rows)
}

/// One choice of a [`pick_menu`].
#[derive(IntoElement)]
pub struct PickRow {
    id: ElementId,
    label: SharedString,
    face: bool,
    checked: bool,
    on_click: Option<OnClick>,
}

impl PickRow {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), label: label.into(), face: false, checked: false, on_click: None }
    }

    /// The choice is a person.
    pub fn face(mut self, face: bool) -> Self {
        self.face = face;
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for PickRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let face = div().row().justify_center().flex_none().size(px(18.));
        div()
            .id(self.id)
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(self.label.clone())
            .aria_selected(self.checked)
            .tab_index(0)
            .row()
            .gap(px(8.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .child(face.when(self.face, |el| el.child(Avatar::new(self.label.clone()).size(18.))))
            .child(div().fill().truncate().when(!self.face, |el| el.text_color(c.text_soft)).child(self.label))
            .when(self.checked, |el| el.child(icon(Icon::Check).size(px(size::ICON_SMALL))))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// A field of a form, then its buttons on the same line.
pub fn field_form(field: impl IntoElement, buttons: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().row().gap(px(8.)).child(div().fill().child(field)).children(buttons)
}

/// A group of fields to read.
pub fn field_group(rows: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().col().pt(px(16.)).pl(px(6.)).children(rows)
}

/// The column of the fields: the ones to change, the ones to read, then its foot.
pub fn field_column(
    own: impl IntoElement,
    groups: impl IntoIterator<Item = impl IntoElement>,
    foot: impl IntoElement,
) -> Div {
    div().col().child(own).children(groups).child(foot)
}

/// The line under the fields: when the ticket was read, and the way to its page in the tracker.
pub fn field_foot(links: impl IntoIterator<Item = impl IntoElement>, cx: &App) -> Div {
    let foot = div().flex().flex_wrap().items_center().gap_x(px(12.)).pt(px(16.)).pl(px(8.)).type_small();
    foot.text_color(cx.colors().text_faint).children(links)
}

/// A text that acts, in the words around it.
pub fn text_link(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    after: Option<Icon>,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let text = text.into();
    div()
        .id(id)
        .test_support()
        .role(Role::Link)
        .aria_label(text.clone())
        .tab_index(0)
        .row()
        .gap(px(5.))
        .cursor_pointer()
        .hover(move |s| s.text_color(c.text_strong))
        .focus_visible(move |s| s.text_color(c.link))
        .child(text)
        .children(after.map(|glyph| icon(glyph).size(px(11.))))
}

/// A field of the ticket: its name and its value. With a menu, the user can change it.
#[derive(IntoElement)]
pub struct FieldRow {
    id: SharedString,
    label: SharedString,
    value: SharedString,
    faint: bool,
    dot: Option<Hsla>,
    face: bool,
    menu: Option<AnyElement>,
    changes: bool,
    on_click: Option<OnClick>,
}

impl FieldRow {
    pub fn new(label: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self {
            id: format!("field-{label}").to_lowercase().into(),
            label,
            value: value.into(),
            faint: false,
            dot: None,
            face: false,
            menu: None,
            changes: false,
            on_click: None,
        }
    }

    /// The field has no value.
    pub fn faint(mut self, faint: bool) -> Self {
        self.faint = faint;
        self
    }

    pub fn dot(mut self, hue: Hsla) -> Self {
        self.dot = Some(hue);
        self
    }

    /// The value is a person.
    pub fn face(mut self, face: bool) -> Self {
        self.face = face;
        self
    }

    /// A click opens the menu of the field.
    pub fn menu(
        mut self,
        menu: Option<impl IntoElement>,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.menu = menu.map(IntoElement::into_any_element);
        self.changes = true;
        self.on_click = Some(Rc::new(action));
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for FieldRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let ink = match (self.faint, self.changes) {
            (true, _) => c.text_faint,
            (false, true) => c.text_strong,
            (false, false) => c.text,
        };
        let value = div()
            .flex()
            .items_center()
            .fill()
            .gap(px(8.))
            .pl(px(8.))
            .pr(px(4.))
            .py(px(4.))
            .text_color(ink)
            .children(self.dot.map(|hue| div().row().justify_center().flex_none().w(px(18.)).child(Dot::hue(hue))))
            .when(self.face, |el| el.child(Avatar::new(self.value.clone()).size(18.)))
            .child(div().fill().when(self.changes, |el| el.truncate()).child(self.value.clone()))
            .when(self.changes, |el| el.child(icon(Icon::ChevronDown).size(px(12.)).text_color(c.text_faint)));
        let label = div()
            .flex_none()
            .w(px(74.))
            .type_small()
            .text_color(if self.changes { c.text_soft } else { c.text_faint })
            .when(!self.changes, |el| el.pt(px(6.)))
            .child(self.label.clone());
        let row = div()
            .id(self.id)
            .test_support()
            .aria_label(SharedString::from(format!("{}: {}", self.label, self.value)))
            .flex()
            .w_full()
            .pl(px(8.))
            .rounded(px(size::RADIUS))
            .when_else(self.changes, |el| el.items_center().min_h(px(32.)), |el| el.min_h(px(29.)))
            .child(label)
            .child(value)
            .when_some(self.on_click, |el, action| {
                el.role(Role::Button)
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.hover))
                    .focus_visible(move |s| s.bg(c.hover))
                    .on_click(move |event, window, cx| action(event, window, cx))
            });
        div().relative().child(row).children(self.menu)
    }
}
