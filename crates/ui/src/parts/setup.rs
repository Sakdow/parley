//! The page of what the app needs on the computer: one row for each part.

use super::{Dot, Tone, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _};
use gpui_kit::{
    AnyElement, App, Div, ElementId, SharedString, TestSupportExt as _, Window, accesskit::Role, div, prelude::*, px,
};

const ROW: f32 = 52.;
const MARK: f32 = 18.;
const GAP: f32 = 12.;

/// Where the setup is, in one or two sentences.
pub fn setup_status(say: impl Into<SharedString>, cx: &App) -> AnyElement {
    let say = say.into();
    div()
        .id("setup-status")
        .test_support()
        .role(Role::Status)
        .aria_label(say.clone())
        .type_row()
        .text_color(cx.colors().text_soft)
        .child(say)
        .into_any_element()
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
            .child(div().type_row().text_color(c.text_strong).child(self.name.clone()))
            .child(div().type_body().text_color(c.text_faint).child(self.detail));
        let line = div()
            .row()
            .gap(px(GAP))
            .min_h(px(ROW))
            .py(px(6.))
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
            .border_b_1()
            .border_color(c.line)
            .child(line)
            .children(below)
    }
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
