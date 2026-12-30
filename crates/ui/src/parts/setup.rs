//! The page of what the app needs on the computer: one row for each part.

use super::{Dot, Tone, Waves, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, Div, ElementId, SharedString, Stateful, TestSupportExt as _, Window, div, prelude::*, px,
};

const COLUMN: f32 = 680.;
const ROW: f32 = 58.;
const MARK: f32 = 18.;
const GAP: f32 = 12.;

/// A column that scrolls. The caller gives it the keyboard.
pub fn setup_page(id: impl Into<ElementId>, parts: impl IntoIterator<Item = AnyElement>) -> Stateful<Div> {
    let column = div().col().w_full().max_w(px(COLUMN)).mx_auto().pt(px(26.)).pb(px(48.)).children(parts);
    div().id(id.into()).size_full().overflow_y_scroll().px(px(28.)).child(column)
}

/// The title, what it can do at its right, and where the setup is, under it.
pub fn setup_head(
    title: impl Into<SharedString>,
    say: impl Into<SharedString>,
    action: impl IntoElement,
    cx: &App,
) -> Div {
    let say = say.into();
    let title = div()
        .row()
        .min_h(px(size::BUTTON_TEXT))
        .child(div().fill().type_page().text_color(cx.colors().text_strong).child(title.into()));
    let say = div()
        .id("setup-status")
        .test_support()
        .role(gpui_kit::accesskit::Role::Status)
        .aria_label(say.clone())
        .type_row()
        .text_color(cx.colors().text_soft)
        .child(say);
    div().col().pb(px(16.)).child(title.child(action)).child(say)
}

/// Claude or the engine works on it now.
pub fn setup_wait(text: impl Into<SharedString>, cx: &App) -> Div {
    div().row().gap(px(9.)).type_body().text_color(cx.colors().text_soft).child(Waves::new()).child(text.into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupMark {
    Ready,
    /// It waits for the user.
    Asks,
    /// The user put it off.
    Later,
    /// The app does not work without it.
    Needed,
}

/// One part: its mark, its name, what is missing without it, and what the user can do. Its children come under it.
#[derive(IntoElement)]
pub struct SetupRow {
    id: ElementId,
    mark: SetupMark,
    name: SharedString,
    detail: SharedString,
    actions: Vec<AnyElement>,
    below: Vec<AnyElement>,
}

impl SetupRow {
    pub fn new(
        id: impl Into<ElementId>,
        mark: SetupMark,
        name: impl Into<SharedString>,
        detail: impl Into<SharedString>,
    ) -> Self {
        Self { id: id.into(), mark, name: name.into(), detail: detail.into(), actions: Vec::new(), below: Vec::new() }
    }

    pub fn actions(mut self, actions: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.actions.extend(actions.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl ParentElement for SetupRow {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.below.extend(elements);
    }
}

impl RenderOnce for SetupRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let mark = match self.mark {
            SetupMark::Ready => icon(Icon::Check).size(px(15.)).text_color(c.added).into_any_element(),
            SetupMark::Asks => Dot::new(Tone::Signal).into_any_element(),
            SetupMark::Later => Dot::new(Tone::Faint).hollow().into_any_element(),
            SetupMark::Needed => icon(Icon::Warning).text_color(c.removed).into_any_element(),
        };
        let text = div()
            .col()
            .fill()
            .child(div().type_row().strong().text_color(c.text_strong).child(self.name.clone()))
            .child(div().type_body().text_color(c.text_soft).child(self.detail));
        let line = div()
            .row()
            .gap(px(GAP))
            .min_h(px(ROW))
            .py(px(7.))
            .child(div().row().justify_center().flex_none().w(px(MARK)).child(mark))
            .child(text)
            .child(div().row().flex_none().gap(px(6.)).children(self.actions));
        let below = (!self.below.is_empty())
            .then(|| div().col().gap(px(8.)).pl(px(MARK + GAP)).pb(px(14.)).children(self.below));
        div()
            .id(self.id)
            .test_support()
            .aria_label(self.name)
            .col()
            .border_t_1()
            .border_color(c.line)
            .child(line)
            .children(below)
    }
}

/// The button that shows the parts that are ready. Its icon is on the edge of the column.
pub fn setup_more(button: impl IntoElement) -> Div {
    div().flex().pt(px(10.)).pb(px(6.)).ml(px(-11.)).child(button)
}

/// The end of the page: what works now, and the way to it.
pub fn setup_end(text: impl Into<SharedString>, action: impl IntoElement, cx: &App) -> Div {
    let c = cx.colors();
    let text = div().fill().type_body().text_color(c.text_soft).child(text.into());
    div().row().gap(px(16.)).mt(px(14.)).pt(px(14.)).border_t_1().border_color(c.line).child(text).child(action)
}

/// Fields on one line with their button, then what they do, or what is wrong. Each field has an id for the pointer.
pub fn setup_form(
    fields: impl IntoIterator<Item = (&'static str, AnyElement)>,
    button: impl IntoElement,
    help: impl Into<SharedString>,
    wrong: Option<(&'static str, &'static str)>,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let fields = fields.into_iter().map(|(id, field)| div().id(id).test_support().w(px(220.)).child(field));
    let wrong = wrong.map(|(id, text)| div().id(id).test_support().text_color(c.signal_text).child(text));
    let help = div().text_color(c.text_faint).child(help.into());
    let line = div().row().flex_wrap().gap(px(8.)).children(fields).child(button);
    div().col().gap(px(6.)).type_body().child(line).children(wrong).child(help)
}
