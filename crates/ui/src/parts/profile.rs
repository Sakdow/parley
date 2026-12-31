//! The page of an agent or of a step: its face, its name, its prompt, then its choices.

use super::{AgentFace, FaceShape, On, OnClick, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size, style};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Entity, Focusable as _, SharedString, Stateful, TestSupportExt as _,
    Window,
    accesskit::Role,
    base::ObservedElement,
    component::input::{Input, InputState, TextareaState},
    div,
    prelude::*,
    px,
};
use std::rc::Rc;

const COLUMN: f32 = 660.;
/// The least space at the left and at the right of the column. The number of times of a list is in the first one.
const SIDES: (f32, f32) = (54., 26.);
/// Two choices of this width go beside each other.
const PAIR: f32 = 240.;

/// The scroll and the column of the page.
pub fn sheet_page(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    parts: impl IntoIterator<Item = AnyElement>,
) -> ObservedElement<Stateful<Div>> {
    let column = div().w(px(COLUMN)).min_w_0().col().pt(px(28.)).pb(px(48.)).children(parts);
    let side = |least: f32| div().flex_1().min_w(px(least));
    div()
        .id(id)
        .test_support()
        .role(Role::Group)
        .aria_label(name)
        .size_full()
        .overflow_y_scroll()
        .child(div().w_full().flex().child(side(SIDES.0)).child(column).child(side(SIDES.1)))
}

/// The sign of what the page shows, then its name and what it is for.
pub fn sheet_head(sign: impl IntoElement, name: impl IntoElement, detail: Option<AnyElement>) -> Div {
    let names = div().col().fill().child(name).children(detail);
    div().row().gap(px(16.)).child(div().flex_none().child(sign)).child(names)
}

/// The icon of a step on its square.
pub fn step_tile(glyph: Icon, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .row()
        .justify_center()
        .size(px(40.))
        .rounded(px(size::RADIUS_CARD))
        .bg(c.hover)
        .text_color(c.text_strong)
        .child(icon(glyph).size(px(20.)))
}

/// A field with what its text is for.
pub fn noted(field: impl IntoElement, note: impl Into<SharedString>, cx: &App) -> Div {
    div().col().gap(px(2.)).child(field).child(div().type_small().text_color(cx.colors().text_faint).child(note.into()))
}

/// A name that the user writes, at the size of a title.
pub fn name_field(state: &Entity<InputState>, name: impl Into<SharedString>, window: &Window, cx: &App) -> Div {
    line_field(state, name, (34., 22.), window, cx).type_page().text_color(cx.colors().text_strong)
}

/// What the thing is for, under its name.
pub fn detail_field(state: &Entity<InputState>, name: impl Into<SharedString>, window: &Window, cx: &App) -> Div {
    line_field(state, name, (24., 14.), window, cx).type_row().text_color(cx.colors().text_soft)
}

/// The text starts where the other texts of the page start, and its back shows when the user writes.
fn line_field(
    state: &Entity<InputState>,
    name: impl Into<SharedString>,
    (height, text): (f32, f32),
    window: &Window,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let focused = state.focus_handle(cx).is_focused(window);
    let input = Input::new(state).aria_label(name).appearance(false).p_0().text_size(style::text(text));
    div()
        .row()
        .h(px(height))
        .ml(px(-8.))
        .px(px(8.))
        .rounded(px(size::RADIUS))
        .when_else(focused, |el| el.bg(c.hover), |el| el.hover(move |s| s.bg(c.hover.opacity(0.5))))
        .child(input)
}

/// A name that the user cannot change.
pub fn sheet_name(name: impl Into<SharedString>, cx: &App) -> Div {
    div().type_page().text_color(cx.colors().text_strong).child(name.into())
}

/// A quiet line under the name.
pub fn sheet_sum(text: impl Into<SharedString>, cx: &App) -> Div {
    div().type_row().text_color(cx.colors().text_soft).child(text.into())
}

/// The title of a part of the page.
pub fn sheet_title(text: impl Into<SharedString>, end: Option<AnyElement>, cx: &App) -> Div {
    div().row().gap(px(8.)).mt(px(24.)).mb(px(6.)).text_color(cx.colors().text_soft).child(text.into()).children(end)
}

/// The shapes of a face, then its hues. The chosen shape has the look of a pressed button.
#[derive(IntoElement)]
pub struct FacePicker {
    shape: FaceShape,
    hue: Option<usize>,
    on_shape: Option<On<FaceShape>>,
    on_hue: Option<On<Option<usize>>>,
}

impl FacePicker {
    pub fn new(shape: FaceShape, hue: Option<usize>) -> Self {
        Self { shape, hue, on_shape: None, on_hue: None }
    }

    pub fn on_shape(mut self, action: impl Fn(FaceShape, &mut Window, &mut App) + 'static) -> Self {
        self.on_shape = Some(Rc::new(action));
        self
    }

    /// `None` is the grey of the app.
    pub fn on_hue(mut self, action: impl Fn(Option<usize>, &mut Window, &mut App) + 'static) -> Self {
        self.on_hue = Some(Rc::new(action));
        self
    }
}

fn choice(id: ElementId, name: SharedString, on: bool, width: f32, cx: &App) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    div()
        .id(id)
        .test_support()
        .role(Role::RadioButton)
        .aria_label(name)
        .aria_toggled(on.into())
        .tab_index(0)
        .row()
        .justify_center()
        .w(px(width))
        .h(px(30.))
        .rounded(px(size::RADIUS))
        .border_1()
        .border_color(c.line.opacity(0.))
        .cursor_pointer()
        .when_else(on, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover)))
        .focus_visible(move |s| s.border_color(c.text_strong))
}

impl RenderOnce for FacePicker {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        const HUES: [&str; 5] = ["Blue", "Violet", "Rose", "Amber", "Sage"];
        let c = *cx.colors();
        let shapes = FaceShape::ALL.into_iter().enumerate().map(|(at, shape)| {
            let on = shape == self.shape;
            let action = self.on_shape.clone();
            let color = if on { c.text_strong } else { c.text_faint };
            choice(("shape", at).into(), shape.name().into(), on, 30., cx)
                .child(shape.drawing(18., color))
                .when_some(action, |el, action| el.on_click(move |_, window, cx| action(shape, window, cx)))
        });
        let hues = std::iter::once(None).chain((0..HUES.len()).map(Some)).enumerate().map(|(at, hue)| {
            let on = hue == self.hue;
            let action = self.on_hue.clone();
            let name = hue.map_or("No color", |hue| HUES[hue]);
            let color = hue.map_or(c.face, |hue| c.hues.at(hue));
            let dot = div().size(px(14.)).rounded_full().bg(color);
            let ring = div()
                .row()
                .justify_center()
                .size(px(20.))
                .rounded_full()
                .border_1()
                .border_color(if on { c.text_strong } else { c.line.opacity(0.) })
                .child(dot);
            choice(("hue", at).into(), name.into(), on, 26., cx)
                .child(ring)
                .when_some(action, |el, action| el.on_click(move |_, window, cx| action(hue, window, cx)))
        });
        div()
            .row()
            .flex_wrap()
            .gap(px(14.))
            .mt(px(14.))
            .child(div().row().gap(px(2.)).ml(px(-4.)).children(shapes))
            .child(div().row().gap(px(2.)).children(hues))
    }
}

/// The icons that the user can give to a step.
pub fn icon_picker(
    signs: impl IntoIterator<Item = (Icon, SharedString, bool)>,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let on_pick = Rc::new(on_pick);
    div().row().flex_wrap().gap(px(2.)).ml(px(-6.)).children(signs.into_iter().enumerate().map(
        |(at, (glyph, name, on))| {
            let action = on_pick.clone();
            choice(("sign", at).into(), name, on, 30., cx)
                .text_color(if on { c.text_strong } else { c.text_faint })
                .child(icon(glyph).size(px(size::ICON)))
                .on_click(move |_, window, cx| action(at, window, cx))
        },
    ))
}

/// The box of a prompt.
pub fn prompt_box(state: &Entity<TextareaState>, name: impl Into<SharedString>, window: &Window, cx: &App) -> Div {
    let c = cx.colors();
    let focused = state.focus_handle(cx).is_focused(window);
    div()
        .w_full()
        .px(px(13.))
        .py(px(11.))
        .rounded(px(size::RADIUS_FIELD))
        .bg(c.field())
        .border_1()
        .border_color(if focused { c.text_faint } else { c.line_strong })
        .child(super::text_area(state, name))
}

/// Under the prompt: who reads it, and its file.
pub fn prompt_foot(text: impl IntoElement, file: impl Into<SharedString>, cx: &App) -> Div {
    let c = cx.colors();
    let file = div().min_w_0().truncate().type_code().type_small().child(file.into());
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(16.))
        .mt(px(6.))
        .type_small()
        .text_color(c.text_faint)
        .child(div().flex_1().min_w(px(PAIR)).child(text))
        .child(file)
}

/// The choices of the page, two beside each other when there is the place.
pub fn choice_grid(choices: impl IntoIterator<Item = impl IntoElement>) -> Div {
    let choices = choices.into_iter().map(|choice| div().flex_1().min_w(px(PAIR)).child(choice));
    // The empty one keeps the last choice at the width of the others.
    div().flex().flex_wrap().gap_x(px(32.)).children(choices).child(div().flex_1().min_w(px(PAIR)))
}

/// The choices that follow a text or a title.
pub fn sheet_choices(choices: impl IntoElement) -> Div {
    div().mt(px(12.)).child(choices)
}

/// The lines go over the edges of the column, so their texts start where the others do.
pub fn sheet_lines(lines: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().col().mx(px(-10.)).children(lines)
}

pub fn sheet_chips(chips: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().row().flex_wrap().gap(px(6.)).children(chips)
}

/// One value that the user picks in a menu.
pub fn choice_line(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    now: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let (name, now) = (name.into(), now.into());
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(SharedString::from(format!("{name}, {now}")))
        .tab_index(0)
        .row()
        .gap(px(6.))
        .h(px(32.))
        .cursor_pointer()
        .text_color(c.text)
        .hover(move |s| s.text_color(c.text_strong))
        .focus_visible(move |s| s.text_color(c.link))
        .child(div().flex_none().text_color(c.text_soft).child(name))
        .child(div().fill().flex().justify_end().child(div().min_w_0().truncate().child(now)))
        .child(icon(Icon::ChevronDown).size(px(11.)))
        .on_click(on_click)
}

/// One thing that is on or off, on the whole line. The caller can give the line another color.
pub fn switch_line(
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    on: bool,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let name = name.into();
    let switch = super::Switch::new(id.into(), name.clone(), on).on_toggle(on_toggle);
    let line = div().row().gap(px(12.)).h(px(32.)).text_color(cx.colors().text);
    line.child(div().fill().child(name)).child(switch)
}

/// The lists that can hold a step: a check for the ones that have it.
#[derive(IntoElement)]
pub struct ListChip {
    id: ElementId,
    name: SharedString,
    on: bool,
    on_click: Option<OnClick>,
}

impl ListChip {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool) -> Self {
        Self { id: id.into(), name: name.into(), on, on_click: None }
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for ListChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let on = self.on;
        div()
            .id(self.id)
            .test_support()
            .role(Role::CheckBox)
            .aria_label(self.name.clone())
            .aria_toggled(on.into())
            .tab_index(0)
            .row()
            .gap(px(6.))
            .h(px(size::BUTTON))
            .px(px(10.))
            .rounded(px(size::RADIUS_FIELD))
            .border_1()
            .border_color(c.line_strong)
            .text_color(if on { c.text_strong } else { c.text_soft })
            .when(on, |el| el.bg(c.active))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover).text_color(c.text_strong))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .child(icon(if on { Icon::Check } else { Icon::Plus }).size(px(13.)))
            .child(self.name)
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// The actions on what the page shows. The ones that remove something are at the right.
pub fn sheet_foot(
    actions: impl IntoIterator<Item = AnyElement>,
    ends: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> Div {
    div()
        .row()
        .flex_wrap()
        .gap(px(6.))
        .mt(px(24.))
        .pt(px(14.))
        .border_t_1()
        .border_color(cx.colors().line)
        .children(actions)
        .child(div().flex_1())
        .children(ends)
}

/// The face at the size of a title.
pub fn sheet_face(face: AgentFace) -> AgentFace {
    face.size(56.)
}
