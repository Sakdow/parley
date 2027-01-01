//! The page of the todos: the box where the user writes one, the rows, the row that the user opens and the calendar.

use super::{On, OnClick, board::BigTitle, button::Button, icon, tip};
use crate::{
    Icon, Layout as _, Tokens as _, Type as _,
    pixel::{Points, owl, tick::Tick},
    size,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, FocusHandle, MouseButton, SharedString, Stateful, TestSupportExt as _,
    Window, accesskit::Role, base::ObservedElement, div, prelude::*, px,
};
use std::rc::Rc;

/// The part of a row that a click ticks. It is larger than its box.
const TARGET: f32 = 28.;
const BOX: f32 = 16.;
/// The box, and the space before the text.
const INDENT: f32 = BOX + 14.;
const CELL: f32 = 42.;
/// The lines that a row shows of a long title or of a long text. The open row shows all of them.
const LINES: usize = 3;

/// A line of the page, in a column that the user can read.
pub fn todo_line(content: impl IntoElement) -> Div {
    let column = div().w_full().max_w(px(size::READING + 2. * size::BOARD_MARGIN)).px(px(size::BOARD_MARGIN));
    div().w_full().flex().justify_center().child(column.child(content))
}

/// The title of the page and what the list is.
pub fn todo_head(title: impl Into<SharedString>, says: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex()
        .items_end()
        .gap(px(12.))
        .px(px(12.))
        .pb(px(16.))
        .child(BigTitle(title.into()))
        .child(div().fill().truncate().pb(px(3.)).text_color(cx.colors().text_faint).child(says.into()))
}

/// The head of the page over the box of a new todo.
pub fn todo_top(head: impl IntoElement, new: impl IntoElement) -> Div {
    div().col().child(head).child(new)
}

/// The box of a new todo: the text and its foot, then the calendar, so what opened it stays under the mouse.
pub fn todo_box(
    area: impl IntoElement,
    foot: impl IntoElement,
    calendar: Option<impl IntoElement>,
    focused: bool,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = cx.colors();
    div()
        .id("todo-box")
        .test_support()
        .col()
        .mx(px(12.))
        .pt(px(12.))
        .pr(px(13.))
        .pb(px(9.))
        .pl(px(15.))
        .rounded(px(size::RADIUS_CARD))
        .bg(c.field())
        .border_1()
        .border_color(if focused { c.text_faint } else { c.line_strong })
        .child(area)
        .child(foot)
        .children(calendar)
}

/// The foot of the box: the day on the left, what adds the todo on the right.
pub fn todo_foot(
    day: impl IntoIterator<Item = AnyElement>,
    hint: impl Into<SharedString>,
    add: impl IntoElement,
    cx: &App,
) -> Div {
    div()
        .row()
        .gap(px(6.))
        .mt(px(12.))
        .ml(px(-4.))
        .children(day)
        .child(div().type_small().fill().truncate().text_right().text_color(cx.colors().text_faint).child(hint.into()))
        .child(div().flex_none().ml(px(6.)).child(add))
}

/// A day that the user can take, or the one that a todo has.
#[derive(IntoElement)]
pub struct DayChip {
    id: ElementId,
    name: SharedString,
    icon: Option<Icon>,
    on: bool,
    on_click: Option<OnClick>,
}

impl DayChip {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool) -> Self {
        Self { id: id.into(), name: name.into(), icon: None, on, on_click: None }
    }

    /// The chip that opens the calendar. It is larger than a choice.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for DayChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (on, large) = (self.on, self.icon.is_some());
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(self.name.clone())
            .aria_selected(on)
            .tab_index(0)
            .row()
            .flex_none()
            .gap(px(7.))
            .h(px(if large { size::BUTTON_SMALL } else { 24. }))
            .px(px(if large { 9. } else { 7. }))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line_strong)
            .whitespace_nowrap()
            .when(!large, |el| el.type_small())
            .text_color(if on { c.text_strong } else { c.text_soft })
            .when(on, |el| el.bg(c.active))
            .cursor_pointer()
            .hover(move |s| s.bg(if on { c.active } else { c.hover }).text_color(c.text_strong))
            .active(|s| s.opacity(0.75))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .children(self.icon.map(|glyph| icon(glyph).size(px(size::ICON_SMALL))))
            .child(self.name)
            .when_some(self.on_click, |el, action| {
                el.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    action(event, window, cx);
                })
            })
    }
}

/// One day of the calendar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayCell {
    pub number: u32,
    /// The whole date, for a screen reader.
    pub name: SharedString,
    pub chosen: bool,
    pub today: bool,
    /// It is in the past or in another month.
    pub faint: bool,
    /// The keyboard is on it.
    pub here: bool,
}

/// A month where the user takes a day. The choices over it are the days that people take most.
#[derive(IntoElement)]
pub struct DayPicker {
    focus: FocusHandle,
    quick: Vec<(SharedString, bool)>,
    month: SharedString,
    is_first: bool,
    days: Vec<DayCell>,
    on_quick: Option<On<usize>>,
    on_day: Option<On<usize>>,
    on_month: Option<On<i32>>,
}

impl DayPicker {
    pub fn new(focus: &FocusHandle, month: impl Into<SharedString>, days: Vec<DayCell>) -> Self {
        Self {
            focus: focus.clone(),
            quick: Vec::new(),
            month: month.into(),
            is_first: false,
            days,
            on_quick: None,
            on_day: None,
            on_month: None,
        }
    }

    /// The names over the month, and if the todo has this day. The action gets the index.
    pub fn quick(
        mut self,
        quick: Vec<(SharedString, bool)>,
        action: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.quick = quick;
        self.on_quick = Some(Rc::new(action));
        self
    }

    /// The month of today: there is no way before it.
    pub fn first(mut self, is_first: bool) -> Self {
        self.is_first = is_first;
        self
    }

    /// Gets the index of the day.
    pub fn on_day(mut self, action: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_day = Some(Rc::new(action));
        self
    }

    /// Gets -1 for the month before and 1 for the one after.
    pub fn on_month(mut self, action: impl Fn(i32, &mut Window, &mut App) + 'static) -> Self {
        self.on_month = Some(Rc::new(action));
        self
    }
}

const WEEK: [&str; 7] = ["M", "T", "W", "T", "F", "S", "S"];

impl RenderOnce for DayPicker {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let quick = self.quick.into_iter().enumerate().map(|(at, (name, on))| {
            let action = self.on_quick.clone();
            DayChip::new(("todo-quick", at), name, on).on_click(move |_, window, cx| {
                if let Some(action) = &action {
                    action(at, window, cx);
                }
            })
        });
        let way = |id: &'static str, glyph: Icon, name: &'static str, by: i32| {
            let action = self.on_month.clone();
            Button::icon(id, glyph, name).small().on_click(move |_, window, cx| {
                if let Some(action) = &action {
                    action(by, window, cx);
                }
            })
        };
        let names = WEEK.map(|name| cell().h(px(22.)).type_small().text_color(c.text_faint).child(name));
        let days: Vec<_> = self.days.iter().enumerate().map(|(at, day)| day_cell(at, day, &self.on_day, cx)).collect();
        let weeks = days.into_iter().fold(Vec::<Div>::new(), |mut weeks, (at, day)| {
            match weeks.pop() {
                Some(week) if at % 7 != 0 => weeks.push(week.child(day)),
                last => weeks.extend(last.into_iter().chain([div().flex().child(day)])),
            }
            weeks
        });
        div()
            .id("todo-calendar")
            .test_support()
            .role(Role::Group)
            .aria_label("Day")
            .track_focus(&self.focus)
            .col()
            .pt(px(8.))
            .child(div().flex().flex_wrap().gap(px(5.)).pb(px(6.)).children(quick))
            .child(
                div()
                    .row()
                    .h(px(28.))
                    .w(px(7. * CELL))
                    .child(div().fill().strong().text_color(c.text_strong).child(self.month))
                    .child(way("todo-month-before", Icon::ChevronLeft, "Month before", -1).disabled(self.is_first))
                    .child(way("todo-month-after", Icon::ChevronRight, "Month after", 1)),
            )
            .child(div().flex().children(names))
            .children(weeks)
    }
}

fn cell() -> Div {
    div().flex().flex_none().items_center().justify_center().w(px(CELL))
}

fn day_cell(at: usize, day: &DayCell, on_day: &Option<On<usize>>, cx: &App) -> (usize, AnyElement) {
    let c = *cx.colors();
    let action = on_day.clone();
    let chosen = day.chosen;
    let edge = match (day.here, day.today && !chosen) {
        (true, _) => c.text_strong,
        (_, true) => c.line_strong,
        _ => c.line.opacity(0.),
    };
    let color = match (chosen, day.faint) {
        (true, _) => c.on_inverse,
        (_, true) => c.text_faint,
        _ => c.text,
    };
    let el = cell()
        .id(("todo-day", at))
        .test_support()
        .role(Role::Button)
        .aria_label(day.name.clone())
        .aria_selected(chosen)
        .h(px(26.))
        .rounded(px(size::RADIUS))
        .border_1()
        .border_color(edge)
        .text_color(color)
        .when(chosen, |el| el.bg(c.inverse).strong())
        .cursor_pointer()
        .when(!chosen, |el| el.hover(move |s| s.bg(c.hover)))
        .child(day.number.to_string())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            if let Some(action) = &action {
                action(at, window, cx);
            }
        });
    (at, el.into_any_element())
}

/// The name of a group and its count.
pub fn todo_group(name: impl Into<SharedString>, count: usize, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .flex()
        .items_end()
        .gap(px(9.))
        .min_h(px(28.))
        .px(px(12.))
        .pt(px(18.))
        .pb(px(4.))
        .child(div().strong().text_color(c.text_strong).child(name.into()))
        .child(div().text_color(c.text_faint).child(count.to_string()))
}

/// The done todos, behind their count. `clear` shows when they are open.
#[derive(IntoElement)]
pub struct TodoFold {
    name: SharedString,
    count: usize,
    open: bool,
    clear: Option<AnyElement>,
    on_click: Option<OnClick>,
}

impl TodoFold {
    pub fn new(name: impl Into<SharedString>, count: usize, open: bool) -> Self {
        Self { name: name.into(), count, open, clear: None, on_click: None }
    }

    pub fn clear(mut self, clear: impl IntoElement) -> Self {
        self.clear = Some(clear.into_any_element());
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for TodoFold {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let glyph = if self.open { Icon::ChevronDown } else { Icon::ChevronRight };
        let fold = div()
            .id("todo-done")
            .test_support()
            .role(Role::Button)
            .aria_label(SharedString::from(format!("{} {}", self.name, self.count)))
            .aria_expanded(self.open)
            .tab_index(0)
            .row()
            .flex_none()
            .h(px(size::BUTTON_SMALL))
            .gap(px(9.))
            .pl(px(5.))
            .pr(px(9.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line.opacity(0.))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .child(icon(glyph).size(px(size::ICON_SMALL)).text_color(c.text_soft))
            .child(div().strong().text_color(c.text_strong).child(self.name))
            .child(div().text_color(c.text_faint).child(self.count.to_string()))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)));
        div().row().pt(px(14.)).pb(px(2.)).px(px(6.)).child(fold).child(div().flex_1()).children(self.clear)
    }
}

/// The box that the user ticks.
fn tick(id: &SharedString, name: &str, done: bool, on_tick: Option<OnClick>, cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let label = SharedString::from(format!("Done, {name}"));
    let around = px((BOX - TARGET) / 2.);
    div()
        .id(SharedString::from(format!("{id}-tick")))
        .test_support()
        .role(Role::CheckBox)
        .aria_label(label)
        .aria_toggled(done.into())
        .tab_index(0)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(TARGET))
        .m(around)
        .mt(around + px(2.))
        .rounded(px(size::RADIUS))
        .border_1()
        .border_color(c.line.opacity(0.))
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover))
        .focus_visible(move |s| s.border_color(c.text_strong))
        .tooltip(tip(if done { "Not done" } else { "Done" }))
        // The press must not reach the row, whose click opens it.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when_some(on_tick, |el, action| {
            el.on_click(move |event, window, cx| {
                cx.stop_propagation();
                action(event, window, cx);
            })
        })
        .child(Points::<Tick>::new(SharedString::from(format!("{id}-box")), done))
}

/// The two forms of a row have the same edges, so the text does not move when the row opens.
fn frame(id: SharedString, name: SharedString, cx: &App) -> ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .test_support()
        .role(Role::ListItem)
        .aria_label(name)
        .flex()
        .items_start()
        .w_full()
        .gap(px(INDENT - BOX))
        .pt(px(9.))
        .pr(px(11.))
        .pb(px(9.))
        .pl(px(15.))
        .rounded(px(size::RADIUS_FIELD))
        .border_1()
        .border_color(cx.colors().line.opacity(0.))
}

/// A todo in the list. A click opens it.
#[derive(IntoElement)]
pub struct TodoRow {
    id: SharedString,
    title: SharedString,
    text: SharedString,
    day: SharedString,
    due: bool,
    done: bool,
    selected: bool,
    end: Option<AnyElement>,
    on_tick: Option<OnClick>,
    on_click: Option<OnClick>,
}

impl TodoRow {
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            text: text.into(),
            day: SharedString::default(),
            due: false,
            done: false,
            selected: false,
            end: None,
            on_tick: None,
            on_click: None,
        }
    }

    /// `due` says that the day is here, so the todo waits for the user.
    pub fn day(mut self, day: impl Into<SharedString>, due: bool) -> Self {
        (self.day, self.due) = (day.into(), due);
        self
    }

    pub fn done(mut self, done: bool) -> Self {
        self.done = done;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Before the day, such as the way to the conversation.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end = Some(end.into_any_element());
        self
    }

    pub fn on_tick(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_tick = Some(Rc::new(action));
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for TodoRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let done = self.done;
        let name = if self.title.is_empty() { self.text.clone() } else { self.title.clone() };
        let said = [&name, &self.day].into_iter().filter(|part| !part.is_empty());
        let said = said.map(ToString::to_string).collect::<Vec<_>>().join(", ");
        let title = (!self.title.is_empty()).then(|| {
            div()
                .type_row()
                .line_clamp(LINES)
                .text_ellipsis()
                .text_color(if done { c.text_faint } else { c.text_strong })
                .when(done, |el| el.line_through())
                .child(self.title)
        });
        let alone = title.is_none();
        let text = (!self.text.is_empty()).then(|| {
            div()
                .line_clamp(LINES)
                .text_ellipsis()
                .when(!alone, |el| el.mt(px(1.)))
                .text_color(if done { c.text_faint } else { c.text_soft })
                .when(done && alone, |el| el.line_through())
                .child(self.text)
        });
        let day = div().type_small().line_height(px(20.)).whitespace_nowrap();
        let day = day.text_color(if self.due { c.signal_text } else { c.text_faint }).child(self.day);
        frame(self.id.clone(), said.into(), cx)
            .aria_selected(self.selected)
            .tab_index(0)
            .cursor_pointer()
            .when_else(self.selected, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover)))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .child(tick(&self.id, &name, done, self.on_tick, cx))
            .child(div().col().fill().overflow_hidden().children(title).children(text))
            .child(div().row().flex_none().gap(px(6.)).h(px(20.)).children(self.end).child(day))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// The todo that the user changes, at its place in the list.
#[derive(IntoElement)]
pub struct TodoCard {
    id: SharedString,
    name: SharedString,
    done: bool,
    focus: FocusHandle,
    on_tick: Option<OnClick>,
    parts: Vec<AnyElement>,
}

impl TodoCard {
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>, done: bool, focus: &FocusHandle) -> Self {
        Self { id: id.into(), name: name.into(), done, focus: focus.clone(), on_tick: None, parts: Vec::new() }
    }

    pub fn on_tick(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_tick = Some(Rc::new(action));
        self
    }
}

/// The fields, the calendar and the foot.
impl ParentElement for TodoCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.parts.extend(elements);
    }
}

impl RenderOnce for TodoCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        frame(self.id.clone(), self.name.clone(), cx)
            .track_focus(&self.focus)
            .bg(c.field())
            .border_color(c.line_strong)
            .child(tick(&self.id, &self.name, self.done, self.on_tick, cx))
            .child(div().col().fill().children(self.parts))
    }
}

/// The text of an open todo, under its title.
pub fn todo_text(area: impl IntoElement) -> Div {
    div().pt(px(1.)).child(area)
}

/// The buttons of an open todo.
pub fn todo_tools(
    left: impl IntoIterator<Item = impl IntoElement>,
    right: impl IntoIterator<Item = impl IntoElement>,
) -> Div {
    div().row().gap(px(4.)).mt(px(8.)).ml(px(-9.)).children(left).child(div().flex_1()).children(right)
}

/// The list has nothing to do: the owl looks at the mouse, then it sleeps.
pub fn todo_none(cx: &App) -> Div {
    div()
        .col()
        .items_center()
        .gap(px(22.))
        .py(px(64.))
        .child(Points::<owl::Calm>::new("todo-owl", ()))
        .child(div().text_color(cx.colors().text_faint).child("Nothing to do."))
}
