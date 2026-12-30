//! The card at the right of the map: the changes, the part that the user picked, or the way to a comment.

use super::{Dot, ExcerptLine, MapInk, OnClick, Tone, icon, map::map_sample, text_link};
use crate::{
    Icon, Layout as _, Tokens as _, Type as _,
    code::{LineKind, styled},
    motion, size, style,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, FontWeight, HighlightStyle, Hsla, MouseButton, SharedString,
    StyledText, TestSupportExt as _, Window, accesskit::Role, div, prelude::*, px,
};
use std::rc::Rc;

const WIDTH: f32 = 328.;
const LABEL: f32 = 62.;

/// The card over the map. It scrolls when it is too long, and `low` stays free under it.
pub fn map_card(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    low: f32,
    content: impl IntoElement,
    cx: &App,
) -> Div {
    let card = div()
        .id(id)
        .test_support()
        .role(Role::Region)
        .aria_label(name.into())
        .occlude()
        .w_full()
        .max_h_full()
        .overflow_y_scroll()
        .floating(cx)
        .type_body()
        .text_color(cx.colors().text)
        .cursor_default()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(content);
    div().absolute().right(px(16.)).top(px(14.)).bottom(px(low)).w(px(WIDTH)).child(card)
}

/// The button that stands for the card on a small surface.
pub fn map_folded(button: impl IntoElement, cx: &App) -> Div {
    let button = div()
        .rounded(px(size::RADIUS))
        .bg(cx.colors().raised)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(button);
    div().absolute().right(px(16.)).top(px(14.)).child(button)
}

/// The changes, under how many they are.
pub fn map_changes(
    title: impl Into<SharedString>,
    fold: Option<AnyElement>,
    rows: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> Div {
    let title = div().fill().px(px(10.)).pt(px(3.)).type_small().text_color(cx.colors().text_faint).child(title.into());
    div().col().p(px(5.)).child(div().row().min_h(px(28.)).child(title).children(fold)).children(rows)
}

/// A change: what its line looks like and its title. Open, it shows the code.
#[derive(IntoElement)]
pub struct MapChange {
    id: ElementId,
    ink: MapInk,
    title: SharedString,
    detail: SharedString,
    is_open: bool,
    children: Vec<AnyElement>,
    on_click: Option<OnClick>,
}

impl MapChange {
    pub fn new(id: impl Into<ElementId>, ink: MapInk, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            ink,
            title: title.into(),
            detail: SharedString::default(),
            is_open: false,
            children: Vec::new(),
            on_click: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn open(mut self, is_open: bool) -> Self {
        self.is_open = is_open;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl ParentElement for MapChange {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for MapChange {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let head = div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(self.title.clone())
            .aria_expanded(self.is_open)
            .tab_index(0)
            .flex()
            .items_start()
            .gap(px(11.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(size::RADIUS))
            .type_row()
            .text_color(if self.is_open { c.text_strong } else { c.text })
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .child(map_sample(self.ink, 14., cx).mt(px(9.)))
            .child(div().fill().whitespace_normal().child(self.title))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)));
        let body = self.is_open.then(|| {
            div()
                .col()
                .gap(px(6.))
                .pl(px(35.))
                .pr(px(10.))
                .pb(px(10.))
                .child(div().text_color(c.text_soft).whitespace_normal().child(self.detail))
                .children(self.children)
        });
        div().col().child(head).children(body)
    }
}

fn code(line: &ExcerptLine) -> StyledText {
    let shown = line.text.trim();
    let cut = line.text.len() - line.text.trim_start().len();
    let text = StyledText::new(shown.to_string());
    let Some(runs) = &line.runs else { return text };
    let runs: Vec<_> = runs.iter().filter_map(|run| run.after(cut)).collect();
    let end = shown.len();
    text.with_highlights(styled(&runs).into_iter().filter(move |(range, _)| range.end <= end))
}

/// The line of code of a change. A removed line has the color of the removed lines.
pub fn map_code(line: &ExcerptLine, cx: &App) -> Div {
    let c = cx.colors();
    let back = if line.kind == LineKind::Removed { c.removed_back } else { c.window };
    div()
        .px(px(10.))
        .py(px(6.))
        .rounded(px(7.))
        .bg(back)
        .type_code()
        .text_color(c.text)
        .whitespace_normal()
        .child(code(line))
}

/// `split.py:42`, which opens the code there.
pub fn map_place(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let link = text_link(id, text, None, cx).on_click(on_click);
    div()
        .flex()
        .type_small()
        .font_family(style::mono())
        .text_color(cx.colors().text_faint)
        .overflow_hidden()
        .child(link)
}

/// A line of another repository that reads the code. A click opens it, if the repository is here.
#[derive(IntoElement)]
pub struct MapReader {
    id: ElementId,
    place: SharedString,
    code: SharedString,
    on_click: Option<OnClick>,
}

impl MapReader {
    pub fn new(id: impl Into<ElementId>, place: impl Into<SharedString>, code: impl Into<SharedString>) -> Self {
        Self { id: id.into(), place: place.into(), code: code.into(), on_click: None }
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for MapReader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let place = div().type_small().font_family(style::mono()).text_color(c.text_faint).truncate();
        div()
            .id(self.id)
            .test_support()
            .aria_label(self.place.clone())
            .col()
            .mx(px(-10.))
            .px(px(10.))
            .py(px(4.))
            .rounded(px(7.))
            .child(place.child(self.place))
            .child(div().type_code().text_color(c.text_soft).truncate().child(self.code))
            .when_some(self.on_click, |el, action| {
                el.role(Role::Link)
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.hover))
                    .focus_visible(move |s| s.bg(c.hover))
                    .on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// The part that the user picked.
pub fn map_picked(key: SharedString, parts: impl IntoIterator<Item = AnyElement>, cx: &App) -> AnyElement {
    let card = div().col().pt(px(12.)).pb(px(13.)).px(px(16.)).children(parts);
    motion::fade(card, key, cx)
}

/// The name of a part, its place, and what its code says about itself.
pub fn map_title(
    name: impl Into<SharedString>,
    place: impl Into<SharedString>,
    about: impl Into<SharedString>,
    close: impl IntoElement,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let about = about.into();
    let name = div().fill().truncate().type_message().strong().text_color(c.text_strong).child(name.into());
    div()
        .col()
        .child(div().row().gap(px(8.)).child(name).child(div().flex_none().mr(px(-8.)).child(close)))
        .child(div().type_small().text_color(c.text_faint).truncate().child(place.into()))
        .when(!about.is_empty(), |el| el.child(div().mt(px(8.)).type_row().whitespace_normal().child(about)))
}

/// A comment on the part. The dot says that the user did not read it.
#[derive(IntoElement)]
pub struct MapComment {
    id: ElementId,
    mark: (Icon, Hsla),
    title: SharedString,
    waits: bool,
    on_click: OnClick,
}

impl MapComment {
    pub fn new(
        id: impl Into<ElementId>,
        mark: (Icon, Hsla),
        title: impl Into<SharedString>,
        waits: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), mark, title: title.into(), waits, on_click: Rc::new(on_click) }
    }
}

impl RenderOnce for MapComment {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (glyph, hue) = self.mark;
        let action = self.on_click;
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(self.title.clone())
            .tab_index(0)
            .row()
            .gap(px(10.))
            .mx(px(-8.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .child(icon(glyph).size(px(15.)).text_color(hue))
            .child(div().fill().whitespace_normal().child(self.title))
            .when(self.waits, |el| el.child(Dot::new(Tone::Signal)))
            .on_click(move |event, window, cx| action(event, window, cx))
    }
}

/// `Read by` or `Reads`, then the names of the parts.
pub fn map_reads(label: &'static str, names: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .flex()
        .child(div().flex_none().w(px(LABEL)).text_color(c.text_faint).child(label))
        .child(div().fill().flex().flex_wrap().gap_x(px(12.)).children(names))
}

/// A group of the card, with the space above it.
pub fn map_group(children: impl IntoIterator<Item = AnyElement>) -> Div {
    div().col().mt(px(8.)).children(children)
}

pub fn map_actions(buttons: impl IntoIterator<Item = AnyElement>) -> Div {
    div().flex().flex_wrap().gap(px(4.)).mt(px(12.)).children(buttons)
}

/// The way to a comment: its kind, its title, its steps and its actions.
pub fn map_way(
    key: SharedString,
    kind: (Icon, Hsla, &'static str),
    title: impl Into<SharedString>,
    tools: impl IntoIterator<Item = AnyElement>,
    parts: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> AnyElement {
    let c = cx.colors();
    let (glyph, hue, name) = kind;
    let kind = div().row().fill().gap(px(7.)).text_color(hue).child(icon(glyph).size(px(14.))).child(name);
    let head = div().row().pl(px(8.)).type_small().text_color(c.text_faint).child(kind).children(tools);
    let title = div()
        .px(px(8.))
        .pt(px(2.))
        .pb(px(8.))
        .type_message()
        .strong()
        .text_color(c.text_strong)
        .whitespace_normal()
        .child(title.into());
    let card = div().col().px(px(7.)).pt(px(10.)).pb(px(12.)).child(head).child(title).children(parts);
    motion::fade(card, key, cx)
}

/// A step of the way: a function, and what it does there.
#[derive(IntoElement)]
pub struct MapStep {
    id: ElementId,
    number: usize,
    who: SharedString,
    says: SharedString,
    place: SharedString,
    code: Option<ExcerptLine>,
    is_here: bool,
    on_click: Option<OnClick>,
}

impl MapStep {
    pub fn new(
        id: impl Into<ElementId>,
        number: usize,
        who: impl Into<SharedString>,
        says: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            number,
            who: who.into(),
            says: says.into(),
            place: SharedString::default(),
            code: None,
            is_here: false,
            on_click: None,
        }
    }

    pub fn place(mut self, place: impl Into<SharedString>) -> Self {
        self.place = place.into();
        self
    }

    /// The step on the screen shows its line of code.
    pub fn here(mut self, code: Option<ExcerptLine>) -> Self {
        (self.is_here, self.code) = (true, code);
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for MapStep {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let says = format!("{} {}", self.who, self.says);
        let name = HighlightStyle {
            color: Some(c.text_strong),
            font_weight: Some(FontWeight::MEDIUM),
            ..HighlightStyle::default()
        };
        let text = StyledText::new(says.clone()).with_highlights([(0..self.who.len(), name)]);
        let number = div()
            .row()
            .flex_none()
            .justify_center()
            .size(px(20.))
            .mr(px(2.))
            .rounded_full()
            .type_small()
            .strong()
            .map(|el| match self.is_here {
                true => el.bg(c.inverse).text_color(c.on_inverse),
                false => el.border_1().border_color(c.line_strong).text_color(c.text_strong),
            })
            .child(self.number.to_string());
        let place = div().type_small().font_family(style::mono()).text_color(c.text_faint).truncate().child(self.place);
        let line = self.code.map(|line| div().mt(px(3.)).type_code().whitespace_normal().child(code(&line)));
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(says)
            .aria_selected(self.is_here)
            .tab_index(0)
            .flex()
            .items_start()
            .gap(px(10.))
            .p(px(8.))
            .rounded(px(size::RADIUS_FIELD))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .when(self.is_here, |el| el.bg(c.hover))
            .child(number)
            .child(
                div()
                    .col()
                    .fill()
                    .child(div().type_row().whitespace_normal().child(text))
                    .children(line)
                    .child(place.mt(px(1.))),
            )
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}
