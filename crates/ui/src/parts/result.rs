//! The page of a work: a conversation at the left, and what the step gave at the right.

use super::{Button, On, OnClick, icon};
use crate::{
    Icon, Layout as _, Tokens as _, Type as _,
    pixel::{Points, TestFacts, TestSquares},
    size,
};
use gpui_kit::{
    AnyElement, App, Div, DragMoveEvent, ElementId, Empty, Hsla, IntoElement, SharedString, Stateful,
    TestSupportExt as _, Window, accesskit::Role, base::ObservedElement, div, prelude::*, px, relative,
};
use std::rc::Rc;

const LEFT_MIN: f32 = 340.;
const LEFT_MAX: f32 = 640.;
const RIGHT_MIN: f32 = 420.;
/// The widest line of a result.
const PAGE: f32 = 720.;
const HEAD: f32 = 46.;
/// The squares of more tests than this go under the line of their run.
const BESIDE: usize = 12;

/// The line between the two parts, while the user moves it.
struct Grip;

/// Two parts beside each other. The user moves the line between them.
#[derive(IntoElement)]
pub struct WorkSplit {
    /// The part of the width that the left takes.
    share: f32,
    left: AnyElement,
    right: AnyElement,
    on_move: Option<On<f32>>,
}

impl WorkSplit {
    pub fn new(share: f32, left: impl IntoElement, right: impl IntoElement) -> Self {
        Self { share, left: left.into_any_element(), right: right.into_any_element(), on_move: None }
    }

    pub fn on_move(mut self, action: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_move = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for WorkSplit {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let grip = div()
            .id("work-grip")
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(-3.))
            .w(px(6.))
            .cursor_col_resize()
            .hover(move |s| s.bg(c.line_strong))
            .on_drag(Grip, |_, _, _, cx| cx.new(|_| Empty));
        div()
            .flex()
            .size_full()
            .when_some(self.on_move, |el, action| {
                el.on_drag_move::<Grip>(move |event: &DragMoveEvent<Grip>, window, cx| {
                    let width = f32::from(event.bounds.size.width);
                    let wanted = f32::from(event.event.position.x - event.bounds.left());
                    let most = LEFT_MAX.min(width - RIGHT_MIN).max(LEFT_MIN);
                    action(wanted.clamp(LEFT_MIN, most) / width.max(1.), window, cx);
                })
            })
            .child(work_left(self.share).child(self.left))
            .child(div().relative().fill().h_full().border_l_1().border_color(c.line).child(self.right).child(grip))
    }
}

/// The page of a work, in the place that its parent gives.
pub fn work_page(split: impl IntoElement) -> Div {
    div().size_full().child(split)
}

/// The left part of a work alone, for a page that draws the right one.
pub fn work_left(share: f32) -> Div {
    div().col().flex_none().h_full().w(relative(share)).min_w(px(LEFT_MIN)).max_w(px(LEFT_MAX))
}

/// A column that fills its place: its first parts keep their height and the last one takes the rest.
pub fn work_column(heads: impl IntoIterator<Item = AnyElement>, body: impl IntoElement) -> Div {
    div().col().size_full().children(heads).child(div().flex_1().min_h_0().child(body))
}

/// What a step gave, to read from its top.
pub fn result_page(
    id: impl Into<ElementId>,
    parts: impl IntoIterator<Item = AnyElement>,
) -> ObservedElement<Stateful<Div>> {
    let page = div().col().max_w(px(PAGE)).px(px(24.)).pt(px(18.)).pb(px(40.)).children(parts);
    div().id(id).test_support().size_full().overflow_y_scroll().child(page)
}

/// Who gave the result, or what the user did with it.
pub fn result_note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_color(cx.colors().text_soft).child(text.into())
}

/// The answer under a question.
pub fn result_strong(text: impl Into<SharedString>, cx: &App) -> Div {
    div().type_row().strong().text_color(cx.colors().text).child(text.into())
}

/// A part under the note of its page.
pub fn result_part(content: impl IntoElement) -> Div {
    div().mt(px(12.)).child(content)
}

/// The title of a part of the result, with something at its end.
pub fn result_title(text: impl Into<SharedString>, end: Option<AnyElement>, cx: &App) -> Div {
    let text = text.into();
    div()
        .row()
        .justify_between()
        .mt(px(20.))
        .mb(px(4.))
        .min_h(px(24.))
        .type_title()
        .text_color(cx.colors().text_strong)
        .child(div().id(text.clone()).role(Role::Heading).child(text))
        .children(end)
}

/// The name of a list in the result, quieter than a title, with something at its end.
pub fn result_label(text: impl Into<SharedString>, end: Option<AnyElement>, cx: &App) -> Div {
    let text = text.into();
    div()
        .row()
        .justify_between()
        .mt(px(20.))
        .mb(px(1.))
        .min_h(px(20.))
        .text_color(cx.colors().text_soft)
        .child(div().id(text.clone()).role(Role::Heading).child(text))
        .children(end)
}

/// Words on one line, each with its own look.
pub fn result_words(words: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    div().flex().flex_wrap().gap_x(px(4.)).text_color(cx.colors().text_soft).children(words)
}

/// A name of the code among other words, such as a branch or a command.
pub fn code_word(text: impl Into<SharedString>) -> AnyElement {
    div().min_w_0().truncate().type_code().line_height(px(20.)).child(text.into()).into_any_element()
}

/// One run of the tests: its mark, when, its name and the counts.
pub fn run_line(
    id: impl Into<ElementId>,
    mark: impl IntoElement,
    time: impl Into<SharedString>,
    name: impl Into<SharedString>,
    counts: impl Into<SharedString>,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    run_row(id, mark, time, name, counts, None, cx)
}

/// One run with a square for each of its tests.
pub fn run_tests(
    id: impl Into<ElementId>,
    mark: impl IntoElement,
    time: impl Into<SharedString>,
    name: impl Into<SharedString>,
    counts: impl Into<SharedString>,
    tests: TestFacts,
    cx: &App,
) -> AnyElement {
    let count = tests.passed.len();
    let squares = (count > 0).then(|| Points::<TestSquares>::new("squares", tests).into_any_element());
    if count <= BESIDE {
        return run_row(id, mark, time, name, counts, squares, cx).into_any_element();
    }
    let under = div().id(("run-squares", count)).pl(px(size::ICON + 42. + 20.)).pt(px(2.)).pb(px(8.));
    let id = id.into();
    let line = run_row(id.clone(), mark, time, name, counts, None, cx);
    div().id((id, "squares")).col().child(line).child(under.children(squares)).into_any_element()
}

fn run_row(
    id: impl Into<ElementId>,
    mark: impl IntoElement,
    time: impl Into<SharedString>,
    name: impl Into<SharedString>,
    counts: impl Into<SharedString>,
    squares: Option<AnyElement>,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = cx.colors();
    let (name, counts) = (name.into(), counts.into());
    div()
        .id(id)
        .test_support()
        .aria_label(format!("{name}, {counts}"))
        .row()
        .gap(px(10.))
        .min_h(px(31.))
        .child(div().row().justify_center().flex_none().w(px(size::ICON)).h(px(20.)).child(mark))
        .child(div().flex_none().w(px(42.)).type_small().text_color(c.text_faint).child(time.into()))
        .child(div().fill().truncate().type_row().strong().text_color(c.text_strong).child(name))
        .children(squares.map(|squares| div().flex_none().child(squares)))
        .child(div().flex_none().text_color(c.text_soft).child(counts))
}

/// Words of a result between its lists.
pub fn result_text(text: impl IntoElement) -> Div {
    div().type_page_text().py(px(6.)).child(text)
}

/// Why there is nothing to read.
pub fn result_none(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let text = text.into();
    div()
        .id(id)
        .test_support()
        .aria_label(text.clone())
        .px(px(24.))
        .py(px(18.))
        .max_w(px(PAGE))
        .type_row()
        .text_color(cx.colors().text_soft)
        .child(text)
}

/// A line above a result: what it shows, and its actions.
pub fn result_bar(text: impl Into<SharedString>, actions: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .row()
        .flex_none()
        .justify_between()
        .gap(px(12.))
        .h(px(HEAD))
        .pl(px(18.))
        .pr(px(12.))
        .border_b_1()
        .border_color(c.line)
        .child(div().min_w_0().truncate().text_color(c.text_soft).child(text.into()))
        .child(div().row().flex_none().gap(px(4.)).children(actions))
}

/// A step of a plan: its number, what changes, and the files. The button shows when the pointer is on the line.
pub fn plan_step(at: usize, text: impl Into<SharedString>, files: &[String], write: Button, cx: &App) -> Stateful<Div> {
    let c = cx.colors();
    let names = files.iter().map(|file| div().type_code().type_small().text_color(c.text_faint).child(file.clone()));
    let names = (!files.is_empty()).then(|| div().flex().flex_wrap().gap(px(14.)).children(names));
    div()
        .id(("plan-step", at))
        .group("plan-step")
        .flex()
        .items_start()
        .gap(px(12.))
        .py(px(8.))
        .type_row()
        .child(div().flex_none().w(px(12.)).text_color(c.text_faint).child(at.to_string()))
        .child(div().col().fill().gap(px(4.)).child(div().text_color(c.text_strong).child(text.into())).children(names))
        .child(div().flex_none().opacity(0.).group_hover("plan-step", |s| s.opacity(1.)).child(write))
}

/// A fact of a result on one line, with the icon that says if it is good.
pub fn result_fact(glyph: Icon, hue: Hsla, text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .row()
        .gap(px(11.))
        .min_h(px(30.))
        .type_row()
        .text_color(cx.colors().text)
        .child(icon(glyph).size(px(size::ICON)).text_color(hue))
        .child(div().fill().child(text.into()))
}

/// A place in a file, under a line of a result.
pub fn file_place(place: impl Into<SharedString>, cx: &App) -> Div {
    div().type_code().type_small().text_color(cx.colors().text_faint).child(place.into())
}

/// The profile that does a step. A click opens its page.
pub fn step_by(
    face: impl IntoElement,
    name: impl Into<SharedString>,
    open: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let (name, open): (SharedString, OnClick) = (name.into(), Rc::new(open));
    div()
        .id("step-by")
        .test_support()
        .role(Role::Button)
        .aria_label(format!("{name}, open the profile"))
        .tab_index(0)
        .row()
        .min_w_0()
        .gap(px(9.))
        .h(px(size::BUTTON_TEXT))
        .px(px(4.))
        .rounded(px(size::RADIUS))
        .text_color(c.text_soft)
        .cursor_pointer()
        .hover(move |s| s.text_color(c.text_strong))
        .focus_visible(move |s| s.bg(c.hover))
        .child(face)
        .child(div().min_w_0().truncate().child(name))
        .on_click(move |event, window, cx| open(event, window, cx))
}
