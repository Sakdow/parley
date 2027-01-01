//! The rows of work: a ticket, a review or a conversation, who acts next on it, and the button that acts.

use super::{Avatar, OnClick, Waves, control::whole_hint, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, FocusHandle, SharedString, Stateful, TestSupportExt as _, Window,
    base::ObservedElement, div, prelude::*, px,
};
use std::rc::Rc;

/// The columns after the text: what the row holds, its age and its button.
const THIRD: f32 = 164.;
const AGE: f32 = 56.;
const ACTION: f32 = 92.;
/// The title of a row of one line. What the row says next starts at the same place in the whole list.
const TITLE: f32 = 320.;
/// Under this width of the window the rows keep their title, what they hold and their button.
const WIDE: f32 = 1180.;

/// The column of a page of lists, in the middle of the window.
pub fn board_column() -> Div {
    div().w_full().max_w(px(size::BOARD + 2. * size::BOARD_MARGIN)).mx_auto().px(px(size::BOARD_MARGIN))
}

/// A line of a list in the column of the page. A line of a list has no automatic margin, so the box around it
/// centers it.
pub fn board_line(content: impl IntoElement) -> Div {
    div().w_full().flex().justify_center().child(board_column().child(content))
}

/// A page of lists: all of it scrolls together, with its title.
pub fn board_page(
    id: &'static str,
    name: &'static str,
    focus: &FocusHandle,
    content: impl IntoElement,
) -> ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .test_support()
        .role(gpui_kit::accesskit::Role::Main)
        .aria_label(name)
        .track_focus(focus)
        .size_full()
        .pt(px(size::BOARD_MARGIN - 2.))
        .child(content)
}

/// The space under the last row.
pub fn board_end() -> Div {
    div().h(px(96.))
}

/// A page of lists without any row: its head, then why it is empty.
pub fn board_empty(head: impl IntoElement, empty: impl IntoElement) -> Div {
    div().col().child(head).child(div().pt(px(56.)).child(empty))
}

/// The button that shows the rows that the page keeps back.
pub fn board_more(button: impl IntoElement) -> Div {
    div().row().pt(px(16.)).pb(px(4.)).child(button)
}

/// The title of a page of lists, then its filters. What a page adds after them goes to the right.
pub fn board_head(title: impl Into<SharedString>, filters: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div()
        .row()
        .gap(px(20.))
        .min_h(px(34.))
        .px(px(12.))
        .child(BigTitle(title.into()))
        .children(filters)
        .child(div().flex_1())
}

/// The title of a page, at the size of its largest text.
#[derive(IntoElement)]
pub(super) struct BigTitle(pub(super) SharedString);

impl RenderOnce for BigTitle {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .id("page-title")
            .test_support()
            .role(gpui_kit::accesskit::Role::Heading)
            .aria_label(self.0.clone())
            .flex_none()
            .type_page()
            .text_color(cx.colors().text_strong)
            .child(self.0)
    }
}

/// The name of a group of rows and its count.
pub fn board_title(name: impl Into<SharedString>, count: Option<usize>, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .row()
        .gap(px(8.))
        .px(px(12.))
        .pt(px(22.))
        .pb(px(6.))
        .child(div().strong().text_color(c.text_strong).child(name.into()))
        .children(count.map(|count| div().text_color(c.text_faint).child(count.to_string())))
}

/// A button with the look of a field: it opens the place where the user writes.
#[derive(IntoElement)]
pub struct AskField {
    id: ElementId,
    icon: Icon,
    text: SharedString,
    key: SharedString,
    on_click: Option<OnClick>,
}

impl AskField {
    pub fn new(id: impl Into<ElementId>, icon: Icon, text: impl Into<SharedString>) -> Self {
        Self { id: id.into(), icon, text: text.into(), key: SharedString::default(), on_click: None }
    }

    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = key.into();
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for AskField {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        div()
            .id(self.id)
            .test_support()
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(self.text.clone())
            .tab_index(0)
            .row()
            .flex_shrink_1()
            .w(px(320.))
            .min_w(px(150.))
            .h(px(34.))
            .gap(px(10.))
            .px(px(11.))
            .rounded(px(size::RADIUS_FIELD))
            .border_1()
            .border_color(c.line_strong)
            .bg(c.field())
            .text_color(c.text_faint)
            .cursor_pointer()
            .hover(move |s| s.border_color(c.text_faint))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .child(icon(self.icon).size(px(15.)).text_color(c.text_soft))
            .child(div().min_w_0().truncate().child(self.text))
            .child(whole_hint(self.key, cx))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

#[derive(Clone)]
enum Kind {
    Square(Icon, SharedString),
    Face(SharedString),
    Bubble,
}

/// What a row is, without a word: a tinted square for a ticket, the letter of the author for a review, a bubble for a
/// conversation. The three shapes tell the kinds apart when they are in one list.
#[derive(IntoElement, Clone)]
pub struct WorkMark {
    kind: Kind,
    size: f32,
}

impl WorkMark {
    /// A ticket. The icon says its type, and the hue comes from the name of its project.
    pub fn ticket(glyph: Icon, project: impl Into<SharedString>) -> Self {
        Self { kind: Kind::Square(glyph, project.into()), size: 28. }
    }

    /// A review, by the name of the author.
    pub fn review(author: impl Into<SharedString>) -> Self {
        Self { kind: Kind::Face(author.into()), size: 28. }
    }

    pub fn thread() -> Self {
        Self { kind: Kind::Bubble, size: 28. }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for WorkMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        // In a line, a circle and a bubble look larger than a square of the same size.
        let is_head = self.size >= 32.;
        let bubble = self.size - if is_head { 4. } else { 2. };
        let face = if is_head { self.size } else { bubble };
        let mark = match self.kind {
            Kind::Square(glyph, project) => {
                let hue = c.hues.of(&project);
                div()
                    .row()
                    .justify_center()
                    .size(px(self.size))
                    .rounded(px((self.size * 0.29).round()))
                    .bg(c.hues.behind(hue))
                    .text_color(hue)
                    .child(icon(glyph).size(px((self.size * 0.57).round())))
            }
            Kind::Face(author) => div().child(Avatar::new(author).size(face)),
            Kind::Bubble => {
                div().row().justify_center().child(icon(Icon::Message).size(px(bubble * 0.95)).text_color(c.text_soft))
            }
        };
        div().row().justify_center().flex_none().size(px(self.size)).child(mark)
    }
}

/// A comma between the thousands: 12,000.
pub fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::with_capacity(digits.len() + 4);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// The size of a change: its files, then its lines.
pub fn change_size(files: impl Into<SharedString>, added: u32, removed: u32, cx: &App) -> Div {
    let c = cx.colors();
    let lines = |sign: &str, count: u32| (count > 0).then(|| format!("{sign}{}", thousands(count.into())));
    div()
        .row()
        .type_small()
        .whitespace_nowrap()
        .overflow_hidden()
        .text_color(c.text_faint)
        .child(files.into())
        .children(lines("+", added).map(|text| div().ml(px(8.)).text_color(c.added).child(text)))
        .children(lines("−", removed).map(|text| div().ml(px(5.)).text_color(c.removed).child(text)))
}

/// One work of a list. With a question it has two lines: what it is, then what the user must decide. Without one it has
/// one line: what it is, then what happens.
#[derive(IntoElement)]
pub struct WorkRow {
    id: SharedString,
    mark: WorkMark,
    title: SharedString,
    place: SharedString,
    question: Option<SharedString>,
    says: SharedString,
    works: bool,
    third: Option<AnyElement>,
    age: SharedString,
    actions: Vec<AnyElement>,
    selected: bool,
    on_click: Option<OnClick>,
}

impl WorkRow {
    pub fn new(id: impl Into<SharedString>, mark: WorkMark, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            mark,
            title: title.into(),
            place: SharedString::default(),
            question: None,
            says: SharedString::default(),
            works: false,
            third: None,
            age: SharedString::default(),
            actions: Vec::new(),
            selected: false,
            on_click: None,
        }
    }

    /// Where it is, such as its key and its repository. A row of one line does not show it.
    pub fn place(mut self, place: impl Into<SharedString>) -> Self {
        self.place = place.into();
        self
    }

    /// What the user must decide.
    pub fn question(mut self, question: impl Into<SharedString>) -> Self {
        self.question = Some(question.into());
        self
    }

    /// What happens, in a row of one line.
    pub fn says(mut self, says: impl Into<SharedString>) -> Self {
        self.says = says.into();
        self
    }

    /// Claude works on it now.
    pub fn works(mut self, works: bool) -> Self {
        self.works = works;
        self
    }

    /// What it holds, such as its steps or the size of its change.
    pub fn third(mut self, third: impl IntoElement) -> Self {
        self.third = Some(third.into_any_element());
        self
    }

    pub fn age(mut self, age: impl Into<SharedString>) -> Self {
        self.age = age.into();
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

/// The buttons at the end of the row.
impl ParentElement for WorkRow {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for WorkRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let wide = f32::from(window.viewport_size().width) >= WIDE;
        let said = self.question.clone().unwrap_or_else(|| self.says.clone());
        let name = [&self.title, &self.place, &said].into_iter().filter(|part| !part.is_empty());
        let name = name.map(ToString::to_string).collect::<Vec<_>>().join(", ");
        let two = self.question.is_some();
        let row = board_row(self.id, name, if two { size::ROW_TWO } else { size::ROW_ONE }, self.selected, cx);
        let row = match self.question {
            Some(question) => {
                let first = div()
                    .flex()
                    .gap(px(10.))
                    .text_color(c.text_soft)
                    .child(div().min_w_0().truncate().child(self.title))
                    .child(
                        div()
                            .flex_none()
                            .max_w(gpui_kit::relative(0.5))
                            .truncate()
                            .text_color(c.text_faint)
                            .child(self.place),
                    );
                let second = div().type_title().truncate().text_color(c.text_strong).child(question);
                row.child(self.mark).child(div().col().fill().child(first).child(second))
            }
            None => {
                let title = div().type_row().truncate().text_color(c.text_strong).child(self.title);
                let says = div()
                    .row()
                    .fill()
                    .gap(px(8.))
                    .text_color(if self.works { c.text } else { c.text_soft })
                    .when(self.works, |el| el.child(Waves::new()))
                    .child(div().fill().truncate().child(self.says));
                let mark = div().row().justify_center().flex_none().w(px(28.)).child(self.mark.size(24.));
                row.child(mark)
                    .child(title.map(|el| if wide { el.flex_none().w(px(TITLE)) } else { el.fill() }))
                    .when(wide, |el| el.child(says))
            }
        };
        row.child(div().flex_none().w(px(THIRD)).min_w_0().overflow_hidden().children(self.third))
            .when(wide, |el| {
                let age = div().type_small().flex().justify_end().whitespace_nowrap().text_color(c.text_faint);
                el.child(age.flex_none().w(px(AGE)).child(self.age))
            })
            .child(div().row().flex_none().justify_end().gap(px(6.)).min_w(px(ACTION)).children(self.actions))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer().on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// The line of a list of a page: its height, its hover and its focus. A page with other columns starts from it.
pub fn board_row(
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    height: f32,
    selected: bool,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    div()
        .id(id.into())
        .test_support()
        .role(gpui_kit::accesskit::Role::ListItem)
        .aria_label(name.into())
        .aria_selected(selected)
        .tab_index(0)
        .row()
        .w_full()
        .h(px(height))
        .gap(px(16.))
        .px(px(11.))
        .rounded(px(size::RADIUS_FIELD))
        .border_1()
        .border_color(c.line.opacity(0.))
        .when_else(selected, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover)))
        .focus_visible(move |s| s.border_color(c.text_strong))
}
