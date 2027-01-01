//! The errors of the app: the list at the left, the error that the user reads at the right.

use super::{OnClick, Waves, line_counts};
use crate::{
    Layout as _, Tokens as _, Type as _,
    pixel::{Creature, CreatureFacts, CreatureMood, Points, spot},
    size,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, ScrollHandle, SharedString, TestSupportExt as _, Window,
    accesskit::Role, div, prelude::*, px, relative,
};
use std::rc::Rc;

/// The list takes a part of the page between these two widths.
const LIST: (f32, f32, f32) = (340., 0.31, 470.);
const ROW: f32 = 48.;
const COLUMN: f32 = 640.;
/// The names of the facts of an error have one width, so their values line up.
const FACT: f32 = 112.;

/// Two columns. The list scrolls under its head.
pub fn fault_page(list: impl IntoElement, open: Option<AnyElement>, cx: &App) -> Div {
    let (least, part, most) = LIST;
    let list = div().col().flex_none().w(relative(part)).min_w(px(least)).max_w(px(most)).h_full().child(list);
    div()
        .flex()
        .size_full()
        .child(list.border_r_1().border_color(cx.colors().line))
        .child(div().col().fill().h_full().children(open))
}

/// The title of the list and what it is linked to. `say` is why nobody reads the errors now.
pub fn fault_list(
    title: impl Into<SharedString>,
    action: impl IntoElement,
    say: Option<impl Into<SharedString>>,
    rows: impl IntoElement,
    cx: &App,
) -> Div {
    let say = say.map(|say| {
        div().flex_none().px(px(20.)).pb(px(4.)).type_small().text_color(cx.colors().text_faint).child(say.into())
    });
    let head = div().row().flex_none().pt(px(20.)).pb(px(6.)).pl(px(20.)).pr(px(12.));
    let title = div().fill().type_page().text_color(cx.colors().text_strong).child(title.into());
    let rows = div().flex_1().min_h_0().px(px(8.)).child(rows);
    div().col().size_full().child(head.child(title).child(action)).children(say).child(rows)
}

/// The name of a group of errors and their count.
pub fn fault_group(name: impl Into<SharedString>, count: usize, cx: &App) -> Div {
    let c = cx.colors();
    let count = div().text_color(c.text_faint).child(count.to_string());
    let name = div().strong().text_color(c.text_strong).child(name.into());
    div().row().type_body().gap(px(8.)).px(px(12.)).pt(px(16.)).pb(px(5.)).child(name).child(count)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultMark {
    None,
    /// A fix waits for the user.
    Asks,
    Works,
    /// The error is corrected, ignored, or not from the app.
    Closed,
}

impl FaultMark {
    fn mood(self) -> CreatureMood {
        match self {
            Self::None => CreatureMood::Waits,
            Self::Asks => CreatureMood::Asks,
            Self::Works => CreatureMood::Works,
            Self::Closed => CreatureMood::Closed,
        }
    }

    /// The creature of an error with this title.
    pub fn creature(self, title: impl Into<SharedString>, large: bool) -> CreatureFacts {
        CreatureFacts { title: title.into(), mood: self.mood(), large }
    }
}

/// The name of the place of a creature: the one of a row, by the id of this row, or the one over the open error.
pub fn creature_of(row: Option<&str>) -> SharedString {
    row.map_or_else(|| "creature".into(), |row| format!("creature-{row}").into())
}

/// The creature of the open error, over its title.
pub fn fault_creature(mark: FaultMark, title: impl Into<SharedString>) -> Div {
    let creature = Points::<Creature>::new("creature", mark.creature(title, true));
    div().flex().pb(px(18.)).child(div().relative().child(spot(creature_of(None))).child(creature))
}

/// An error in the list: its title, where it is, and when it came last.
#[derive(IntoElement)]
pub struct FaultRow {
    id: ElementId,
    mark: FaultMark,
    title: SharedString,
    state: SharedString,
    when: SharedString,
    selected: bool,
    on_click: Option<OnClick>,
}

impl FaultRow {
    pub fn new(
        id: impl Into<ElementId>,
        mark: FaultMark,
        title: impl Into<SharedString>,
        state: impl Into<SharedString>,
        when: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            mark,
            title: title.into(),
            state: state.into(),
            when: when.into(),
            selected: false,
            on_click: None,
        }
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

impl RenderOnce for FaultRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let place = spot(creature_of(Some(&self.id.to_string())));
        let mark = Points::<Creature>::new("creature", self.mark.creature(self.title.clone(), false));
        let small = |text: SharedString| div().type_small().text_color(c.text_faint).child(text);
        let text = div()
            .col()
            .fill()
            .child(div().type_row().truncate().text_color(c.text_strong).child(self.title.clone()))
            .child(small(self.state.clone()).truncate());
        div()
            .id(self.id)
            .test_support()
            .role(Role::ListItem)
            .aria_label(format!("{}, {}, {}", self.title, self.when, self.state))
            .aria_selected(self.selected)
            .row()
            .w_full()
            .h(px(ROW))
            .px(px(12.))
            .gap(px(12.))
            .rounded(px(size::RADIUS_FIELD))
            .cursor_pointer()
            .when_else(self.selected, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover)))
            .child(div().relative().flex_none().child(place).child(mark))
            .child(text)
            .child(small(self.when).flex_none())
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// The place of the error when there is none.
pub fn fault_blank(empty: impl IntoElement) -> Div {
    div().size_full().child(empty)
}

/// The error that the user reads. Its parts scroll in one column.
pub fn fault_open(scroll: &ScrollHandle, parts: Vec<AnyElement>) -> AnyElement {
    let column = div().col().w_full().max_w(px(COLUMN)).mx_auto().pt(px(34.)).pb(px(48.)).children(parts);
    div()
        .id("fault")
        .test_support()
        .role(Role::Article)
        .size_full()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .px(px(32.))
        .child(column)
        .into_any_element()
}

/// The title of the error, how many times it came and its place, then what the system said. The screen reader also
/// hears its state, which the list shows.
pub fn fault_title(
    title: impl Into<SharedString>,
    seen: impl Into<SharedString>,
    state: &str,
    place: impl IntoElement,
    text: &str,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let seen = seen.into();
    let text = (!text.is_empty())
        .then(|| div().pt(px(16.)).type_message().text_color(c.text).child(SharedString::from(text.to_string())));
    let seen = div()
        .id("state")
        .test_support()
        .role(Role::Status)
        .aria_label(format!("{state}, {seen}"))
        .flex_none()
        .child(seen);
    div()
        .col()
        .child(div().type_page().text_color(c.text_strong).child(title.into()))
        .child(div().row().gap(px(12.)).pt(px(4.)).type_body().text_color(c.text_faint).child(seen).child(place))
        .children(text)
}

/// A part of the error under its small name.
pub fn fault_part(name: impl Into<SharedString>, cx: &App) -> Div {
    let name = div().type_body().text_color(cx.colors().text_soft).child(name.into());
    div().col().pt(px(22.)).type_row().text_color(cx.colors().text).child(name)
}

/// What the program wrote, one line under the other.
pub fn fault_log(lines: impl IntoIterator<Item = impl Into<SharedString>>, cx: &App) -> Div {
    let lines = lines.into_iter().map(|line| div().child(line.into()));
    let log = div().col().mt(px(4.)).px(px(12.)).py(px(10.)).rounded(px(size::RADIUS_FIELD)).bg(cx.colors().window);
    log.type_code().children(lines)
}

/// What the user can do with the error.
pub fn fault_actions(actions: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().row().flex_wrap().gap(px(8.)).pt(px(22.)).children(actions)
}

/// A second line under a text, for a detail that the user can skip.
pub fn fault_note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().type_body().text_color(cx.colors().text_faint).child(text.into())
}

/// A text and what stands at its right, such as the counts of a change or a button.
pub fn fault_line(text: impl IntoElement, end: Option<AnyElement>) -> Div {
    div().row().gap(px(9.)).child(div().min_w_0().child(text)).children(end)
}

/// What Claude does for the error at this moment.
pub fn fault_work(text: impl Into<SharedString>) -> Div {
    div().row().gap(px(9.)).child(Waves::new().size(15.)).child(div().min_w_0().child(text.into()))
}

/// The name of a fact and its value.
pub fn fault_fact(name: impl Into<SharedString>, value: impl IntoElement, cx: &App) -> Div {
    let name = div().flex_none().w(px(FACT)).text_color(cx.colors().text_faint).child(name.into());
    div().flex().type_body().gap(px(12.)).pt(px(4.)).child(name).child(div().fill().child(value))
}

/// A call of the stack and its place. A call of the app is in front, and a click opens its line.
pub fn fault_call(
    at: usize,
    call: impl Into<SharedString>,
    place: Option<SharedString>,
    is_own: bool,
    open: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    cx: &App,
) -> AnyElement {
    let c = *cx.colors();
    let end = place.clone().map(|place| {
        let color = if is_own { c.text_soft } else { c.text_faint };
        div().max_w(relative(0.55)).truncate().text_color(color).child(place)
    });
    let row = div()
        .id(("frame", at))
        .test_support()
        .row()
        .gap(px(16.))
        .h(px(size::TREE_ROW))
        .px(px(7.))
        .mx(px(-8.))
        .rounded(px(size::RADIUS))
        .border_1()
        .border_color(c.line.opacity(0.))
        .type_code()
        .text_color(if is_own { c.text } else { c.text_faint })
        .child(div().fill().truncate().child(call.into()))
        .children(end);
    let Some(open) = open else { return row.into_any_element() };
    row.role(Role::Link)
        .aria_label(format!("Open {}", place.unwrap_or_default()))
        .tab_index(0)
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover))
        .focus_visible(move |s| s.border_color(c.text_strong))
        .on_click(open)
        .into_any_element()
}

/// A file of the correction and its lines. A click on its name opens it.
pub fn fault_file(
    at: usize,
    path: &str,
    (added, removed): (u32, u32),
    open: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    lines: impl IntoElement,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let head = div()
        .id(("diff-file", at))
        .test_support()
        .row()
        .gap(px(8.))
        .h(px(34.))
        .px(px(12.))
        .border_b_1()
        .border_color(c.line)
        .child(div().fill().truncate().type_code().child(SharedString::from(path.to_string())))
        .child(line_counts(added, removed, cx));
    let head = match open {
        Some(open) => head
            .role(Role::Link)
            .aria_label(format!("Open {path} in Code"))
            .tab_index(0)
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .on_click(open),
        None => head,
    };
    div().card(cx).mt(px(8.)).child(head).child(lines)
}
