//! A pull request: its row in a list, what it waits for, and the facts beside its description.

use super::{Avatar, Dot, OnClick, Tone, Waves, board_row, icon, note::calm};
use crate::{Icon, Layout as _, Tokens as _, Type as _, motion, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, SharedString, TestSupportExt as _, Window, accesskit::Role, div,
    prelude::*, px,
};
use std::rc::Rc;

const ROW: f32 = 56.;
const FACE: f32 = 28.;
const SIZE: f32 = 170.;
const SIZE_NARROW: f32 = 150.;
const AGE: f32 = 48.;
const ACTION: f32 = 78.;
/// Under this width of the window a row loses its age.
const WIDE: f32 = 1180.;

/// The text of the page and the facts beside it.
const DOC: f32 = 660.;
const DOC_MIN: f32 = 320.;
const FACTS: f32 = 212.;
const PAIR: f32 = 1010.;

/// One pull request of a list: its title, then why it is there, in words.
#[derive(IntoElement)]
pub struct PullRow {
    id: SharedString,
    author: SharedString,
    title: SharedString,
    says: SharedString,
    asks: bool,
    works: bool,
    place: SharedString,
    inside: SharedString,
    size: Option<AnyElement>,
    age: SharedString,
    actions: Vec<AnyElement>,
    selected: bool,
    on_click: Option<OnClick>,
}

impl PullRow {
    pub fn new(
        id: impl Into<SharedString>,
        author: impl Into<SharedString>,
        title: impl Into<SharedString>,
        says: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            author: author.into(),
            title: title.into(),
            says: says.into(),
            asks: false,
            works: false,
            place: SharedString::default(),
            inside: SharedString::default(),
            size: None,
            age: SharedString::default(),
            actions: Vec::new(),
            selected: false,
            on_click: None,
        }
    }

    /// It waits for the user.
    pub fn asks(mut self, asks: bool) -> Self {
        self.asks = asks;
        self
    }

    /// Claude works on it now.
    pub fn works(mut self, works: bool) -> Self {
        self.works = works;
        self
    }

    /// Its repository and its number.
    pub fn place(mut self, place: impl Into<SharedString>) -> Self {
        self.place = place.into();
        self
    }

    /// The name of the work that it belongs to.
    pub fn inside(mut self, inside: impl Into<SharedString>) -> Self {
        self.inside = inside.into();
        self
    }

    pub fn size(mut self, size: impl IntoElement) -> Self {
        self.size = Some(size.into_any_element());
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

/// The button at the end of the row.
impl ParentElement for PullRow {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for PullRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let wide = f32::from(window.viewport_size().width) >= WIDE;
        let name = format!("{}, {}, {}", self.title, self.place, self.says);
        let faint = |text: SharedString| {
            (!text.is_empty()).then(|| div().ml(px(4.)).truncate().text_color(c.text_faint).child(text))
        };
        let says = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_color(if self.asks || self.works { c.text } else { c.text_soft })
            .when(self.asks, |el| el.child(Dot::new(Tone::Signal)))
            .when(self.works, |el| el.child(Waves::new().size(14.)))
            .child(div().flex_none().max_w_full().truncate().child(self.says))
            .children(faint(self.place).map(|el| el.flex_none()))
            .children(faint(self.inside).map(|el| el.min_w_0()));
        let title = div().type_title().truncate().text_color(c.text_strong).child(self.title);
        board_row(self.id, name, ROW, self.selected, cx)
            .child(div().row().flex_none().w(px(FACE)).justify_center().child(Avatar::new(self.author).size(26.)))
            .child(div().col().fill().child(title).child(says.overflow_hidden()))
            .child(
                div()
                    .flex_none()
                    .w(px(if wide { SIZE } else { SIZE_NARROW }))
                    .min_w_0()
                    .overflow_hidden()
                    .children(self.size),
            )
            .when(wide, |el| {
                let age = div().type_small().flex().justify_end().whitespace_nowrap().text_color(c.text_faint);
                el.child(age.flex_none().w(px(AGE)).child(self.age))
            })
            .child(div().row().flex_none().justify_end().w(px(ACTION)).children(self.actions))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer().on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// The tools at the right of the title of a list.
pub fn board_tools(tools: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().row().flex_none().gap(px(8.)).children(tools)
}

/// The field that searches a list.
pub fn board_search(field: impl IntoElement) -> Div {
    div().flex_none().w(px(320.)).child(field)
}

/// What a list says under its head when it has no row, and the way out.
pub fn board_nothing(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    action: Option<impl IntoElement>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let (title, detail) = (title.into(), detail.into());
    let title = (!title.is_empty()).then(|| div().strong().text_color(c.text_strong).child(title));
    div()
        .col()
        .items_center()
        .px(px(12.))
        .py(px(72.))
        .gap(px(2.))
        .type_row()
        .text_center()
        .children(title)
        .child(div().max_w(px(DOC_MIN * 1.25)).text_color(c.text_soft).child(detail))
        .children(action.map(|action| div().mt(px(12.)).child(action)))
}

/// What a list says when it has no row and nothing is wrong.
pub fn board_calm(title: impl Into<SharedString>, detail: impl Into<SharedString>, cx: &App) -> Div {
    let title = title.into();
    let owl = calm(&title);
    let text = board_nothing(title, detail, None::<Div>, cx).pt(px(14.));
    div().col().items_center().pt(px(56.)).child(owl).child(text)
}

/// A card of a list, with the margin of its rows.
fn board_notice(card: impl IntoElement) -> Div {
    div().px(px(12.)).pt(px(18.)).child(card)
}

enum Lead {
    None,
    Dot,
    Waves,
    Icon(Icon, Tone),
}

/// What a subject waits for and the way to do it, on one card at the top of its page.
#[derive(IntoElement)]
pub struct NowCard {
    id: ElementId,
    title: SharedString,
    detail: SharedString,
    lead: Lead,
    small: bool,
    quiet: bool,
    fails: bool,
    actions: Vec<AnyElement>,
}

impl NowCard {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            detail: SharedString::default(),
            lead: Lead::None,
            small: false,
            quiet: false,
            fails: false,
            actions: Vec::new(),
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = detail.into();
        self
    }

    /// It waits for the user.
    pub fn asks(mut self, asks: bool) -> Self {
        if asks {
            self.lead = Lead::Dot;
        }
        self
    }

    /// Someone works on it now.
    pub fn works(mut self) -> Self {
        self.lead = Lead::Waves;
        self
    }

    pub fn icon(mut self, icon: Icon, tone: Tone) -> Self {
        self.lead = Lead::Icon(icon, tone);
        self
    }

    /// A card between the rows of a list.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// A fact between the rows of a list, that asks nothing.
    pub fn quiet(mut self) -> Self {
        (self.small, self.quiet) = (true, true);
        self
    }

    /// Something refused the last action. The edge says it too.
    pub fn fails(mut self) -> Self {
        self.fails = true;
        self.lead = Lead::Icon(Icon::Alert, Tone::Bad);
        self
    }
}

impl ParentElement for NowCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for NowCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let about = [self.title.as_ref(), self.detail.as_ref()].join(" ").trim().to_string();
        let lead = match self.lead {
            Lead::None => None,
            Lead::Dot => Some(Dot::new(Tone::Signal).into_any_element()),
            Lead::Waves => Some(Waves::new().size(17.).into_any_element()),
            Lead::Icon(glyph, tone) => Some(icon(glyph).size(px(17.)).text_color(tone.color(cx)).into_any_element()),
        };
        // Under the title, not under its icon.
        let inset = if self.small && lead.is_some() { 27. } else { 0. };
        let title = div().row().gap(px(10.)).text_color(c.text_strong).children(lead);
        let title = match (self.quiet, self.small) {
            (true, _) => title.type_row().text_color(c.text_soft),
            (_, true) => title.type_title(),
            _ => title.type_message().strong(),
        };
        let edge = match (self.quiet, self.small) {
            (true, _) => 7.,
            (_, true) => 9.,
            _ => 13.,
        };
        let detail = (!self.detail.is_empty()).then(|| {
            let detail = div().pl(px(inset)).text_color(c.text_soft);
            let detail = if self.small { detail.type_body() } else { detail.type_row() };
            detail.child(self.detail)
        });
        let id = self.id.clone();
        let card = div()
            .id(self.id)
            .test_support()
            .role(if self.fails { Role::Alert } else { Role::Status })
            .aria_label(about)
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(20.))
            .gap_y(px(12.))
            .py(px(edge))
            .pl(px(if self.small { 13. } else { 17. }))
            .pr(px(edge))
            .rounded(px(size::RADIUS_CARD))
            .border_1()
            .border_color(if self.fails { c.removed } else { c.edge() })
            .bg(c.raised)
            .child(
                div()
                    .col()
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .flex_basis(px(260.))
                    .min_w_0()
                    .child(title.child(div().min_w_0().child(self.title)))
                    .children(detail),
            )
            .when(!self.actions.is_empty(), |el| el.child(div().row().flex_none().gap(px(6.)).children(self.actions)));
        motion::fade(card, SharedString::from(format!("in-{id:?}")), cx)
    }
}

/// The text of a subject and its facts beside it. In a narrow place the facts go above the text: they come first in the
/// reversed row.
pub fn subject_body(doc: impl IntoElement, facts: impl IntoElement) -> Div {
    let doc = div().flex_grow(999.).flex_shrink(1.).flex_basis(px(DOC_MIN)).min_w_0().max_w(px(DOC)).child(doc);
    let facts = div().flex_grow(1.).flex_shrink(1.).flex_basis(px(FACTS)).min_w_0().max_w(px(DOC)).child(facts);
    div()
        .flex()
        .flex_row_reverse()
        .flex_wrap()
        .items_start()
        .justify_center()
        .gap_x(px(44.))
        .gap_y(px(28.))
        .w_full()
        .max_w(px(PAIR))
        .mx_auto()
        .px(px(28.))
        .pt(px(24.))
        .pb(px(56.))
        .child(facts)
        .child(doc)
}

/// What people wrote about a subject, in the size of a message.
pub fn subject_text(text: impl IntoElement, cx: &App) -> Div {
    div().type_message().text_color(cx.colors().text).child(text)
}

/// The card at the top of the text of a subject.
pub fn subject_now(card: impl IntoElement) -> Div {
    div().mb(px(24.)).child(card)
}

/// The title of a part of the text of a subject, under a line.
pub fn subject_section(title: impl Into<SharedString>, end: Option<impl IntoElement>, cx: &App) -> Div {
    let c = cx.colors();
    let title = div().type_title().font_weight(gpui_kit::FontWeight::SEMIBOLD).fill().child(title.into());
    div()
        .row()
        .gap(px(9.))
        .mt(px(32.))
        .pt(px(18.))
        .border_t_1()
        .border_color(c.line)
        .text_color(c.text_strong)
        .child(title)
        .children(end)
}

/// A count that waits for the user, beside a title.
pub fn waits_label(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .row()
        .flex_none()
        .gap(px(7.))
        .type_body()
        .text_color(cx.colors().text_strong)
        .child(Dot::new(Tone::Signal))
        .child(text.into())
}

/// The facts of a subject, by group.
pub fn props(groups: impl IntoIterator<Item = impl IntoElement>) -> Div {
    let group = |group| div().flex_grow(1.).flex_shrink(1.).flex_basis(px(200.)).min_w_0().child(group);
    div().flex().flex_wrap().items_start().gap_x(px(32.)).gap_y(px(14.)).children(groups.into_iter().map(group))
}

/// A group of facts: its name, a button that adds one, then its rows.
pub fn prop_group(
    name: impl Into<SharedString>,
    add: Option<impl IntoElement>,
    rows: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> Div {
    let name = div().fill().type_small().text_color(cx.colors().text_faint).child(name.into());
    // The icon of the button ends with the rows.
    let add = add.map(|add| div().flex_none().mr(px(-4.)).child(add));
    div().col().child(div().row().min_h(px(24.)).child(name).children(add)).children(rows)
}

/// The tags of a group of facts.
pub fn prop_tags(tags: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().flex().flex_wrap().gap(px(4.)).py(px(2.)).children(tags)
}

/// A small tag that the user can click.
pub fn tag_button(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let c = *cx.colors();
    let text = text.into();
    div()
        .id(id.into())
        .test_support()
        .role(Role::Button)
        .aria_label(text.clone())
        .tab_index(0)
        .row()
        .h(px(22.))
        .px(px(5.))
        .rounded(px(size::RADIUS_SMALL))
        .border_1()
        .border_color(c.line_strong)
        .type_small()
        .text_color(c.text_soft)
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover).text_color(c.text_strong))
        .focus_visible(move |s| s.border_color(c.text_strong))
        .child(text)
        .on_click(on_click)
        .into_any_element()
}

/// A fact in one line: a face or an icon, its name, then its state at the end.
#[derive(IntoElement)]
pub struct PropRow {
    id: ElementId,
    text: SharedString,
    face: Option<SharedString>,
    glyph: Option<(Icon, Tone)>,
    side: Option<(SharedString, Tone)>,
    soft: bool,
    detail: SharedString,
    why: SharedString,
    tip: Option<SharedString>,
    on_click: Option<OnClick>,
}

impl PropRow {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            face: None,
            glyph: None,
            side: None,
            soft: false,
            detail: SharedString::default(),
            why: SharedString::default(),
            tip: None,
            on_click: None,
        }
    }

    pub fn face(mut self, login: impl Into<SharedString>) -> Self {
        self.face = Some(login.into());
        self
    }

    pub fn icon(mut self, icon: Icon, tone: Tone) -> Self {
        self.glyph = Some((icon, tone));
        self
    }

    pub fn side(mut self, text: impl Into<SharedString>, tone: Tone) -> Self {
        self.side = Some((text.into(), tone));
        self
    }

    /// An action, not a fact.
    pub fn soft(mut self) -> Self {
        self.soft = true;
        self
    }

    /// The value of a fact that has a name, such as a number or a date.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = detail.into();
        self
    }

    /// What the reader must know about the state, under it.
    pub fn why(mut self, why: impl Into<SharedString>) -> Self {
        self.why = why.into();
        self
    }

    pub fn tip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tip = Some(tip.into());
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for PropRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let side = self.side.as_ref().map(|(text, _)| text.clone()).filter(|text| !text.is_empty());
        let has_detail = !self.detail.is_empty();
        let said = [self.text.clone(), self.detail.clone()].into_iter().chain(side).chain([self.why.clone()]);
        let name = said.filter(|word| !word.is_empty()).collect::<Vec<_>>().join(", ");
        let ink = match (has_detail, self.soft) {
            (true, _) => c.text_faint,
            (_, true) => c.text_soft,
            _ => c.text,
        };
        let mark = |mark: AnyElement| div().row().flex_none().justify_center().w(px(20.)).child(mark);
        let is_link = self.on_click.is_some();
        div()
            .id(self.id)
            .test_support()
            .role(if is_link { Role::Button } else { Role::ListItem })
            .aria_label(name)
            .row()
            .w_full()
            .min_h(px(28.))
            .gap(px(8.))
            .type_body()
            .rounded(px(size::RADIUS))
            .text_color(ink)
            .children(self.face.map(|face| mark(Avatar::new(face).size(20.).into_any_element())))
            .children(
                self.glyph
                    .map(|(glyph, tone)| mark(icon(glyph).size(px(15.)).text_color(tone.color(cx)).into_any_element())),
            )
            .child(div().fill().truncate().child(self.text))
            .when(has_detail, |el| el.child(div().min_w_0().truncate().text_color(c.text_soft).child(self.detail)))
            .children(self.side.map(|(text, tone)| {
                let why = (!self.why.is_empty()).then(|| div().text_color(c.text_faint).child(self.why));
                let said = div().col().flex_none().items_end().type_small().text_color(tone.color(cx)).child(text);
                said.when(why.is_some(), |el| el.py(px(4.))).children(why)
            }))
            .when(is_link, |el| {
                el.tab_index(0)
                    .cursor_pointer()
                    .hover(move |s| s.text_color(c.text_strong))
                    .focus_visible(move |s| s.bg(c.hover))
            })
            .when_some(self.tip, |el, text| el.tooltip(super::tip(text)))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// A page of a list whose head stays at the top, so the field of the search keeps the keys.
pub fn board_under(head: impl IntoElement, list: impl IntoElement) -> Div {
    let head = div().flex_none().child(super::board_line(head));
    div().col().size_full().child(head).child(div().flex_1().min_h_0().child(list))
}

/// The head of a list, then the cards that say what happens to all of it.
pub fn board_heads(head: impl IntoElement, cards: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().col().child(head).children(cards.into_iter().map(board_notice))
}
