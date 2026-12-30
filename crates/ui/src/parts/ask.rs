//! A question of Claude in a list: what it asks, the answer, and the choices when it is open.

use super::{OnClick, WorkMark, icon, key_hint};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Entity, FocusHandle, Focusable as _, SharedString, Stateful,
    TestSupportExt as _, Window, accesskit::Role, base::ObservedElement, component::input::TextareaState, div,
    prelude::*, px,
};
use std::rc::Rc;

/// The place of the question, beside its answer.
const PLACE: f32 = 260.;
/// The text of an open question starts under the text of its line.
const INSIDE: f32 = 42.;
const ANSWER: f32 = 560.;

/// A list of questions beside a conversation, on all the width that it has.
pub fn side_list(
    id: &'static str,
    name: &'static str,
    focus: &FocusHandle,
    content: impl IntoElement,
) -> ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .test_support()
        .role(Role::Group)
        .aria_label(name)
        .track_focus(focus)
        .size_full()
        .pt(px(6.))
        .child(content)
}

pub fn side_line(content: impl IntoElement) -> Div {
    div().w_full().px(px(6.)).child(content)
}

/// One question. Its children show under it when it is open.
#[derive(IntoElement)]
pub struct QuestionRow {
    id: SharedString,
    text: SharedString,
    waits: bool,
    open: bool,
    selected: bool,
    parted: bool,
    answer: Option<(SharedString, bool)>,
    place: Option<(WorkMark, SharedString)>,
    at: SharedString,
    on_click: Option<OnClick>,
    children: Vec<AnyElement>,
}

impl QuestionRow {
    pub fn new(id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            waits: false,
            open: false,
            selected: false,
            parted: false,
            answer: None,
            place: None,
            at: SharedString::default(),
            on_click: None,
            children: Vec::new(),
        }
    }

    /// It waits for the answer of the user.
    pub fn waits(mut self, waits: bool) -> Self {
        self.waits = waits;
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// A line divides it from the question above.
    pub fn parted(mut self, parted: bool) -> Self {
        self.parted = parted;
        self
    }

    /// `given` is false when the user gave no answer.
    pub fn answer(mut self, answer: impl Into<SharedString>, given: bool) -> Self {
        self.answer = Some((answer.into(), given));
        self
    }

    /// The work, the review or the thread where Claude asks.
    pub fn place(mut self, mark: WorkMark, title: impl Into<SharedString>) -> Self {
        self.place = Some((mark, title.into()));
        self
    }

    pub fn at(mut self, at: impl Into<SharedString>) -> Self {
        self.at = at.into();
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl ParentElement for QuestionRow {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for QuestionRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let mark = if self.waits {
            div().m(px(4.)).size(px(8.)).rounded_full().bg(c.signal)
        } else {
            div().child(icon(Icon::Check).size(px(16.)).text_color(c.text_faint))
        };
        let answered = self.answer.is_some();
        let answer = self.answer.map(|(answer, given)| {
            div().fill().type_row().truncate().text_color(if given { c.text } else { c.text_faint }).child(answer)
        });
        let place = self.place.map(|(mark, title)| {
            div()
                .row()
                .gap(px(7.))
                .min_w_0()
                .map(|el| if answered { el.flex_none().w(px(PLACE)) } else { el.fill() })
                .text_color(c.text_faint)
                .child(mark.size(16.))
                .child(div().fill().truncate().child(title))
        });
        let text = div()
            .col()
            .fill()
            .child(div().type_title().text_color(c.text_strong).child(self.text.clone()))
            .child(div().row().gap(px(18.)).children(answer).children(place));
        let arrow = if self.open { Icon::ChevronUp } else { Icon::ChevronDown };
        let line = div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(self.text)
            .aria_expanded(self.open)
            .aria_selected(self.selected)
            .tab_index(0)
            .flex()
            .items_start()
            .gap(px(14.))
            .px(px(11.))
            .py(px(8.))
            .rounded(px(size::RADIUS_FIELD))
            .border_1()
            .border_color(c.line.opacity(0.))
            .when_else(self.selected, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover)))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .child(div().flex_none().mt(px(2.)).child(mark))
            .child(text)
            .child(div().flex_none().type_small().mt(px(2.)).text_color(c.text_faint).child(self.at))
            .child(icon(arrow).size(px(13.)).mt(px(4.)).text_color(c.text_faint))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer().on_click(move |event, window, cx| action(event, window, cx))
            });
        let inside = div().col().items_start().gap(px(6.)).pl(px(INSIDE)).pr(px(12.)).pt(px(4.)).pb(px(14.));
        div()
            .col()
            .when(self.parted, |el| el.border_t_1().border_color(c.line))
            .child(line)
            .when(self.open, |el| el.child(inside.children(self.children)))
    }
}

/// One of the choices of a question. A ring takes one of them, and a square takes many.
#[derive(IntoElement)]
pub struct ChoiceRow {
    id: ElementId,
    label: SharedString,
    detail: SharedString,
    on: bool,
    many: bool,
    advised: bool,
    number: Option<(usize, bool)>,
    key: SharedString,
    on_click: Option<OnClick>,
}

impl ChoiceRow {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            detail: SharedString::default(),
            on,
            many: false,
            advised: false,
            number: None,
            key: SharedString::default(),
            on_click: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = detail.into();
        self
    }

    /// The user can take more than one.
    pub fn many(mut self, many: bool) -> Self {
        self.many = many;
        self
    }

    /// The key that takes this choice, at its end.
    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = key.into();
        self
    }

    /// The key that takes this choice, in its ring. It is quiet while the keys write a text.
    pub fn number(mut self, number: usize, quiet: bool) -> Self {
        self.number = Some((number, quiet));
        self
    }

    /// Claude would take this one.
    pub fn advised(mut self, advised: bool) -> Self {
        self.advised = advised;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for ChoiceRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let on = self.on;
        let ring = |size: f32| div().row().justify_center().flex_none().size(px(size)).rounded_full().border_1();
        let mark = match self.number {
            Some(_) if on => ring(20.)
                .border_color(c.text_strong)
                .bg(c.text_strong)
                .child(icon(Icon::Check).size(px(12.)).text_color(c.window)),
            Some((number, quiet)) => ring(20.)
                .border_color(c.line_strong)
                .type_small()
                .strong()
                .text_color(if quiet { c.text_faint } else { c.text })
                .child(number.to_string()),
            None if self.many => super::check::check_box(on, cx).mt(px(2.)),
            None => ring(16.)
                .mt(px(2.))
                .border_color(if on { c.text_strong } else { c.line_strong })
                .when(on, |el| el.child(div().size(px(8.)).rounded_full().bg(c.text_strong))),
        };
        let detail = (!self.detail.is_empty()).then(|| div().text_color(c.text_soft).child(self.detail));
        let label = div().type_title().text_color(c.text_strong).child(self.label.clone());
        div()
            .id(self.id)
            .test_support()
            .role(if self.many { Role::CheckBox } else { Role::RadioButton })
            .aria_label(self.label)
            .aria_toggled(on.into())
            .tab_index(0)
            .flex()
            .items_start()
            .w_full()
            .gap(px(12.))
            .px(px(9.))
            .py(px(6.))
            .rounded(px(size::RADIUS_FIELD))
            .border_1()
            .border_color(c.line.opacity(0.))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .hover(move |s| s.bg(c.hover))
            .child(mark)
            .child(div().col().fill().child(label).children(detail))
            .when(self.advised, |el| el.child(advised(cx).line_height(px(20.))))
            .when(!self.key.is_empty(), |el| el.child(key_hint(self.key, cx).mt(px(2.))))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer().on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// The words beside the choice that Claude would take.
pub fn advised(cx: &App) -> Div {
    div().flex_none().type_small().text_color(cx.colors().text_soft).child("Claude would do this")
}

/// The choices of an open question. Their marks start a little before its text.
pub fn choice_list(name: impl Into<SharedString>, choices: impl IntoIterator<Item = ChoiceRow>) -> impl IntoElement {
    let name = name.into();
    div()
        .id(SharedString::from(format!("choices-{name}")))
        .role(Role::RadioGroup)
        .aria_label(name)
        .col()
        .self_stretch()
        .ml(px(-9.))
        .children(choices)
}

/// A box where the user writes a text of some lines, with its edge.
pub fn answer_box(
    id: impl Into<ElementId>,
    state: &Entity<TextareaState>,
    name: impl Into<SharedString>,
    window: &Window,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = cx.colors();
    let focused = state.focus_handle(cx).is_focused(window);
    div()
        .id(id)
        .test_support()
        .w_full()
        .max_w(px(ANSWER))
        .px(px(11.))
        .py(px(6.))
        .rounded(px(size::RADIUS_FIELD))
        .bg(c.field())
        .border_1()
        .border_color(if focused { c.text_faint } else { c.line_strong })
        .child(super::text_area(state, name))
}

/// A quiet sentence under the choices, such as what a new answer costs.
pub fn answer_note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_color(cx.colors().text_faint).child(text.into())
}

/// The search of a page, at the end of its head.
pub fn head_search(field: super::Field) -> Div {
    div().flex_shrink_1().w(px(320.)).min_w(px(160.)).child(field)
}

/// Buttons under a text, from the left.
pub fn button_line(buttons: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().row().flex_wrap().gap(px(8.)).pt(px(4.)).children(buttons)
}
