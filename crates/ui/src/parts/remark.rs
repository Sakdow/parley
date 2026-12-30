//! A comment of a review: one line when it is closed, and a card with its code when the user reads it.

use super::{Dot, OnClick, Tone, icon};
use crate::{
    Icon, Layout as _, Tokens as _, Type as _,
    code::{LineKind, Runs, styled},
    motion, size,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Hsla, SharedString, Stateful, StyledText, TestSupportExt as _, Window,
    accesskit::Role, base::ObservedElement, div, prelude::*, px,
};
use std::rc::Rc;

const LINE: f32 = 38.;
const NUMBER: f32 = 44.;

/// A comment in one line: its kind, its title, its place and what happens to it.
#[derive(IntoElement)]
pub struct RemarkRow {
    id: SharedString,
    mark: (Icon, Hsla),
    title: SharedString,
    place: SharedString,
    state: SharedString,
    waits: bool,
    out: bool,
    on_click: Option<OnClick>,
}

impl RemarkRow {
    pub fn new(id: impl Into<SharedString>, mark: (Icon, Hsla), title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            mark,
            title: title.into(),
            place: SharedString::default(),
            state: SharedString::default(),
            waits: false,
            out: false,
            on_click: None,
        }
    }

    pub fn place(mut self, place: impl Into<SharedString>) -> Self {
        self.place = place.into();
        self
    }

    pub fn state(mut self, state: impl Into<SharedString>) -> Self {
        self.state = state.into();
        self
    }

    /// The user did not read it.
    pub fn waits(mut self, waits: bool) -> Self {
        self.waits = waits;
        self
    }

    /// The user left it out.
    pub fn out(mut self, out: bool) -> Self {
        self.out = out;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for RemarkRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let ink = if self.out { c.text_faint } else { c.text_strong };
        let hue = if self.out { c.text_faint } else { self.mark.1 };
        let state = div()
            .row()
            .flex_none()
            .gap(px(7.))
            .when(self.waits, |el| el.child(Dot::new(Tone::Signal)))
            .when(!self.state.is_empty(), |el| {
                el.child(div().type_small().text_color(c.text_soft).child(self.state.clone()))
            });
        let words = [self.title.as_ref(), self.place.as_ref(), if self.waits { "Not read" } else { &self.state }];
        let name = words.into_iter().filter(|word| !word.is_empty()).collect::<Vec<_>>().join(", ");
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(name)
            .aria_expanded(false)
            .tab_index(0)
            .row()
            .w_full()
            .min_h(px(LINE))
            .gap(px(12.))
            .px(px(14.))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .child(icon(self.mark.0).size(px(16.)).text_color(hue))
            .child(
                div()
                    .fill()
                    .truncate()
                    .type_row()
                    .text_color(ink)
                    .when(self.out, |el| el.line_through())
                    .child(self.title),
            )
            .child(div().flex_none().type_code().type_small().text_color(c.text_faint).child(self.place))
            .child(state)
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// A line of the code that a comment is about.
#[derive(Clone)]
pub struct ExcerptLine {
    pub number: Option<u32>,
    pub kind: LineKind,
    pub text: SharedString,
    pub runs: Option<Runs>,
    /// The comment is on this line.
    pub here: bool,
}

fn excerpt(lines: Vec<ExcerptLine>, hue: Hsla, cx: &App) -> Div {
    let c = *cx.colors();
    let line = move |line: ExcerptLine| {
        let back = match line.kind {
            LineKind::Same => None,
            LineKind::Added => Some(c.added_back),
            LineKind::Removed => Some(c.removed_back),
        };
        let text = StyledText::new(line.text);
        let text = match &line.runs {
            Some(runs) => text.with_highlights(styled(runs)),
            None => text,
        };
        let number = div().flex_none().w(px(NUMBER - 3.)).pr(px(12.)).text_right().text_color(c.text_faint);
        div()
            .flex()
            .when_some(back, |el, back| el.bg(back))
            .child(div().flex_none().w(px(3.)).when(line.here, |el| el.bg(hue)))
            .child(number.children(line.number.map(|number| number.to_string())))
            .child(div().fill().pr(px(14.)).whitespace_normal().text_color(c.text).child(text))
    };
    div()
        .col()
        .py(px(6.))
        .type_code()
        .bg(c.window)
        .border_t_1()
        .border_b_1()
        .border_color(c.line)
        .children(lines.into_iter().map(line))
}

/// A comment that the user reads: its code, its text, then what to do with it.
#[derive(IntoElement)]
pub struct RemarkCard {
    id: SharedString,
    name: SharedString,
    hue: Hsla,
    place: Option<(SharedString, OnClick)>,
    fold: Option<OnClick>,
    code: Vec<ExcerptLine>,
    kind: Option<AnyElement>,
    state: SharedString,
    title: SharedString,
    parts: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    more: Option<AnyElement>,
}

impl RemarkCard {
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>, hue: Hsla) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            hue,
            place: None,
            fold: None,
            code: Vec::new(),
            kind: None,
            state: SharedString::default(),
            title: SharedString::default(),
            parts: Vec::new(),
            actions: Vec::new(),
            more: None,
        }
    }

    /// The file and the line, over the code. A click opens the file.
    pub fn place(
        mut self,
        place: impl Into<SharedString>,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.place = Some((place.into(), Rc::new(action)));
        self
    }

    pub fn on_fold(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.fold = Some(Rc::new(action));
        self
    }

    pub fn code(mut self, code: Vec<ExcerptLine>) -> Self {
        self.code = code;
        self
    }

    /// The button that says the kind of the comment and changes it.
    pub fn kind(mut self, kind: impl IntoElement) -> Self {
        self.kind = Some(kind.into_any_element());
        self
    }

    pub fn state(mut self, state: impl Into<SharedString>) -> Self {
        self.state = state.into();
        self
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// The button of the rare actions, at the right end.
    pub fn more(mut self, more: impl IntoElement) -> Self {
        self.more = Some(more.into_any_element());
        self
    }
}

impl ParentElement for RemarkCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.parts.extend(elements);
    }
}

impl RenderOnce for RemarkCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (id, hue) = (self.id.clone(), self.hue);
        let has_place = self.place.is_some();
        let mut fold = self.fold.map(|fold| {
            let name = SharedString::from(format!("fold-{id}"));
            let button = super::Button::icon(name, Icon::ChevronUp, "Fold this comment").quiet();
            let button = if has_place { button } else { button.small() };
            button.on_click(move |event, window, cx| fold(event, window, cx))
        });
        let head = self.place.map(|(place, view)| {
            let place =
                remark_place(format!("place-{id}"), place, move |event, window, cx| view(event, window, cx), cx);
            let fold = fold.take();
            let line = div().row().pt(px(8.)).pb(px(6.)).pl(px(14.)).pr(px(8.)).child(place).child(div().fill());
            let code = (!self.code.is_empty()).then(|| excerpt(self.code, hue, cx));
            div().col().child(line.children(fold)).children(code)
        });
        let state = div().flex_none().type_body().text_color(c.text_soft).child(self.state);
        let kind = div().row().min_h(px(26.)).gap(px(10.)).children(self.kind).child(div().fill()).child(state);
        let kind = kind.children(fold);
        let title = (!self.title.is_empty())
            .then(|| div().pt(px(2.)).type_message().strong().text_color(c.text_strong).child(self.title));
        let has_foot = !self.actions.is_empty() || self.more.is_some();
        let foot = div().row().mt(px(12.)).gap(px(6.)).children(self.actions).child(div().fill()).children(self.more);
        let body = div()
            .col()
            .px(px(14.))
            .py(px(12.))
            .child(kind)
            .children(title)
            .children(self.parts)
            .when(has_foot, |el| el.child(foot));
        let card = div()
            .id(self.id)
            .test_support()
            .role(Role::Article)
            .aria_label(self.name)
            .card(cx)
            .border_color(c.edge())
            .bg(c.raised)
            .col()
            .children(head)
            .child(body);
        motion::fade(card, SharedString::from(format!("in-{id}")), cx)
    }
}

/// The file and the line of a comment. A click opens them.
pub fn remark_place(
    id: impl Into<SharedString>,
    place: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let place = place.into();
    div()
        .id(id.into())
        .test_support()
        .role(Role::Link)
        .aria_label(place.clone())
        .tab_index(0)
        .min_w_0()
        .truncate()
        .type_code()
        .type_small()
        .text_color(c.text_soft)
        .cursor_pointer()
        .hover(move |s| s.text_color(c.text_strong))
        .focus_visible(move |s| s.text_color(c.link))
        .child(place)
        .on_click(on_click)
}

/// The button of the kind of a comment.
pub fn remark_kind(
    id: impl Into<ElementId>,
    mark: (Icon, Hsla),
    name: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let name = name.into();
    div()
        .id(id.into())
        .test_support()
        .role(Role::Button)
        .aria_label(format!("Kind: {name}"))
        .tab_index(0)
        .row()
        .h(px(26.))
        .ml(px(-7.))
        .px(px(7.))
        .gap(px(6.))
        .rounded(px(size::RADIUS))
        .type_body()
        .strong()
        .text_color(mark.1)
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover))
        .focus_visible(move |s| s.bg(c.hover))
        .child(icon(mark.0).size(px(15.)))
        .child(name)
        .child(icon(Icon::ChevronDown).size(px(11.)))
        .on_click(on_click)
}

/// The kind of a comment that does not change any more.
pub fn remark_kind_still(mark: (Icon, Hsla), name: impl Into<SharedString>) -> Div {
    let name = div().type_body().strong().child(name.into());
    div().row().h(px(26.)).gap(px(6.)).text_color(mark.1).child(icon(mark.0).size(px(15.))).child(name)
}

/// The text of a comment that the user cannot change.
pub fn remark_text(text: impl IntoElement) -> Div {
    div().mt(px(4.)).type_message().child(text)
}

/// A faint line under the text, with an action in it.
pub fn remark_note(text: impl Into<SharedString>, action: Option<impl IntoElement>, cx: &App) -> Div {
    let line = div().row().mt(px(4.)).gap(px(5.)).type_body().text_color(cx.colors().text_faint);
    line.child(text.into()).children(action)
}

/// Something that Claude asks about the comment: a shorter text, or to take it back.
pub fn remark_offer(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    text: impl Into<SharedString>,
    asks: bool,
    actions: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> AnyElement {
    let c = cx.colors();
    let (id, title, text) = (id.into(), title.into(), text.into());
    let buttons = div().row().flex_none().gap(px(6.)).children(actions);
    let words = div()
        .col()
        .fill()
        .child(div().type_body().text_color(if asks { c.text } else { c.text_soft }).child(title.clone()))
        .when(!text.is_empty(), |el| el.child(div().type_row().child(text)));
    let offer = div()
        .id(id.clone())
        .test_support()
        .role(Role::Group)
        .aria_label(title)
        .mt(px(10.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(size::RADIUS_FIELD))
        .bg(c.window);
    let offer = match asks {
        true => offer.row().gap(px(10.)).child(Dot::new(Tone::Signal)).child(words).child(buttons),
        false => offer.col().gap(px(8.)).child(words).child(buttons),
    };
    motion::fade(offer, SharedString::from(format!("in-{id:?}")), cx)
}

/// What is wrong with the comment, in red only for its mark.
pub fn remark_wrong(text: impl Into<SharedString>, cx: &App) -> Div {
    let c = cx.colors();
    let mark = div().row().flex_none().h(px(20.)).child(icon(Icon::Alert).size(px(14.)).text_color(c.removed));
    div()
        .flex()
        .mt(px(10.))
        .gap(px(9.))
        .type_body()
        .text_color(c.text_soft)
        .child(mark)
        .child(div().min_w_0().child(text.into()))
}

/// What proves the comment. It opens on the code that Claude read.
#[derive(IntoElement)]
pub struct RemarkProof {
    id: SharedString,
    mark: (Icon, Tone),
    text: SharedString,
    says: SharedString,
    open: bool,
    place: SharedString,
    code: SharedString,
    on_toggle: Option<OnClick>,
    on_open: Option<OnClick>,
}

impl RemarkProof {
    pub fn new(id: impl Into<SharedString>, text: impl Into<SharedString>, open: bool) -> Self {
        Self {
            id: id.into(),
            mark: (Icon::Check, Tone::Good),
            text: text.into(),
            says: SharedString::default(),
            open,
            place: SharedString::default(),
            code: SharedString::default(),
            on_toggle: None,
            on_open: None,
        }
    }

    /// How sure it is.
    pub fn mark(mut self, mark: (Icon, Tone)) -> Self {
        self.mark = mark;
        self
    }

    /// What Claude saw, over the code.
    pub fn says(mut self, says: impl Into<SharedString>) -> Self {
        self.says = says.into();
        self
    }

    pub fn code(mut self, place: impl Into<SharedString>, code: impl Into<SharedString>) -> Self {
        (self.place, self.code) = (place.into(), code.into());
        self
    }

    pub fn on_toggle(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(action));
        self
    }

    /// Opens the file. Without this action, the file is not on this computer.
    pub fn on_open(mut self, action: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>) -> Self {
        self.on_open = action.map(|action| Rc::new(action) as OnClick);
        self
    }
}

impl RenderOnce for RemarkProof {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let head = div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Button)
            .aria_label(self.text.clone())
            .aria_expanded(self.open)
            .tab_index(0)
            .row()
            .gap(px(7.))
            .type_body()
            .text_color(c.text_soft)
            .cursor_pointer()
            .hover(move |s| s.text_color(c.text_strong))
            .focus_visible(move |s| s.text_color(c.link))
            .child(icon(self.mark.0).size(px(14.)).text_color(self.mark.1.color(cx)))
            .child(self.text)
            .child(icon(if self.open { Icon::ChevronUp } else { Icon::ChevronDown }).size(px(12.)))
            .when_some(self.on_toggle, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)));
        let body = self.open.then(|| {
            let place = match self.on_open {
                Some(open) => {
                    let id = format!("open-{}", self.id);
                    let place = remark_place(id, self.place, move |event, window, cx| open(event, window, cx), cx);
                    let mark = icon(Icon::External).size(px(11.)).text_color(c.text_soft);
                    div().row().gap(px(6.)).child(place).child(mark)
                }
                None => div().type_code().type_small().text_color(c.text_soft).child(self.place),
            };
            div()
                .col()
                .mt(px(6.))
                .py(px(2.))
                .pl(px(14.))
                .border_l_1()
                .border_color(c.line_strong)
                .when(!self.says.is_empty(), |el| {
                    el.child(div().pb(px(4.)).type_body().text_color(c.text_soft).child(self.says))
                })
                .child(place)
                .child(div().type_code().whitespace_normal().text_color(c.text).child(self.code))
        });
        div().col().mt(px(10.)).child(div().flex().child(head)).children(body)
    }
}
