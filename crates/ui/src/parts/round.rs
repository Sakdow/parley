//! The review of a pull request, in three steps: Claude reads, the user chooses, the user sends.

use super::{Dot, On, Tone, Waves, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, motion};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, ListState, SharedString, TestSupportExt as _, Window, accesskit::Role,
    div, list, prelude::*, px,
};
use std::rc::Rc;

pub(super) const COLUMN: f32 = 660.;
pub(super) const EDGE: f32 = 28.;
const NUMBER: f32 = 20.;
/// The room at each side of the text of a small button. A quiet one at the end of a line goes out by this much, so its
/// text ends with the line.
const BUTTON_EDGE: f32 = 12.;

/// A part of the page of the review, in its column.
pub fn round_line(content: impl IntoElement) -> Div {
    let column = div().w_full().max_w(px(COLUMN)).min_w_0().child(content);
    div().flex().justify_center().w_full().px(px(EDGE)).child(column)
}

/// A page of the review that scrolls as a whole.
pub fn round_page(id: impl Into<ElementId>, parts: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    let parts = div().col().w_full().children(parts);
    div()
        .id(id)
        .size_full()
        .overflow_y_scroll()
        .child(div().pt(px(22.)).pb(px(48.)).child(round_line(parts)))
        .into_any_element()
}

/// The comments of the review, one row at a time. Each row is a `round_line`.
pub fn round_list(
    id: &'static str,
    state: ListState,
    row: impl FnMut(usize, &mut Window, &mut App) -> AnyElement + 'static,
) -> AnyElement {
    let list = list(state, row).size_full().pt(px(22.)).pb(px(48.));
    div().id(id).test_support().size_full().child(list).into_any_element()
}

/// The room over the first comment.
pub fn round_space() -> Div {
    div().h(px(10.))
}

pub fn round_row(row: impl IntoElement) -> Div {
    div().pb(px(2.)).child(row)
}

/// What the last pass said, over the comments of the one before.
pub fn round_said(text: impl Into<SharedString>, cx: &App) -> Div {
    let c = cx.colors();
    let check = icon(Icon::Check).size(px(15.)).text_color(c.added);
    div().row().mt(px(20.)).gap(px(9.)).type_row().text_color(c.text).child(check).child(text.into())
}

#[derive(Clone, Copy, PartialEq)]
pub enum TrackMark {
    Number(usize),
    /// Claude is at it.
    Works,
    Done,
}

/// One step of the review.
pub struct TrackStep {
    name: SharedString,
    detail: SharedString,
    mark: TrackMark,
    waits: bool,
}

impl TrackStep {
    pub fn new(name: impl Into<SharedString>, detail: impl Into<SharedString>, mark: TrackMark) -> Self {
        Self { name: name.into(), detail: detail.into(), mark, waits: false }
    }

    /// The user is the next to act here.
    pub fn waits(mut self, waits: bool) -> Self {
        self.waits = waits;
        self
    }
}

/// The steps of the review at the top of its page. A click opens one.
#[derive(IntoElement)]
pub struct RoundTrack {
    id: SharedString,
    selected: Option<usize>,
    steps: Vec<TrackStep>,
    on_pick: Option<On<usize>>,
}

impl RoundTrack {
    pub fn new(id: impl Into<SharedString>, selected: Option<usize>) -> Self {
        Self { id: id.into(), selected, steps: Vec::new(), on_pick: None }
    }

    pub fn step(mut self, step: TrackStep) -> Self {
        self.steps.push(step);
        self
    }

    pub fn on_pick(mut self, action: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for RoundTrack {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (id, selected, on_pick) = (self.id.clone(), self.selected, self.on_pick);
        let steps = self.steps.into_iter().enumerate().map(move |(index, step)| {
            let on = selected == Some(index);
            let action = on_pick.clone();
            let mark = match step.mark {
                TrackMark::Works => Waves::new().size(13.).into_any_element(),
                TrackMark::Done => icon(Icon::Check).size(px(12.)).into_any_element(),
                TrackMark::Number(number) => div().type_small().strong().child(number.to_string()).into_any_element(),
            };
            let mark = div()
                .row()
                .flex_none()
                .justify_center()
                .size(px(NUMBER))
                .mt(px(1.))
                .rounded_full()
                .border_1()
                .border_color(c.line_strong)
                .child(mark);
            let name = div()
                .row()
                .gap(px(7.))
                .when(on, |el| el.strong())
                .child(div().min_w_0().truncate().child(step.name.clone()))
                .when(step.waits, |el| el.child(Dot::new(Tone::Signal)));
            div()
                .id(ElementId::NamedInteger(id.clone(), index as u64))
                .test_support()
                .role(Role::Tab)
                .aria_label(format!("{}, {}", step.name, step.detail))
                .aria_selected(on)
                .tab_index(0)
                .flex()
                .flex_1()
                .min_w_0()
                .gap(px(10.))
                .pt(px(8.))
                .pr(px(8.))
                .pb(px(8.))
                .border_t_2()
                .border_color(if on { c.text_strong } else { c.line_strong })
                .type_body()
                .text_color(if on { c.text_strong } else { c.text_soft })
                .cursor_pointer()
                .hover(move |s| s.text_color(c.text_strong))
                .focus_visible(move |s| s.border_color(c.text_strong))
                .child(mark)
                .child(
                    div()
                        .col()
                        .fill()
                        .child(name)
                        .child(div().type_small().truncate().text_color(c.text_faint).child(step.detail)),
                )
                .when_some(action, |el, action| el.on_click(move |_, window, cx| action(index, window, cx)))
        });
        let steps = steps.collect::<Vec<_>>();
        div().id(self.id).role(Role::TabList).flex().w_full().gap(px(8.)).children(steps)
    }
}

/// A card of the review: what Claude does, or what the user can start.
#[derive(IntoElement)]
pub struct RoundCard {
    id: ElementId,
    title: SharedString,
    detail: SharedString,
    works: bool,
    time: SharedString,
    actions: Vec<AnyElement>,
    parts: Vec<AnyElement>,
}

impl RoundCard {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            detail: SharedString::default(),
            works: false,
            time: SharedString::default(),
            actions: Vec::new(),
            parts: Vec::new(),
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = detail.into();
        self
    }

    /// Claude is at work, since a time.
    pub fn works(mut self, time: impl Into<SharedString>) -> Self {
        self.works = true;
        self.time = time.into();
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl ParentElement for RoundCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.parts.extend(elements);
    }
}

impl RenderOnce for RoundCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let title = div().fill().type_message().strong().text_color(c.text_strong).child(self.title.clone());
        let head = div()
            .row()
            .gap(px(12.))
            .when(self.works, |el| el.child(claude_disc(ClaudeDisc::Works, cx)))
            .child(title)
            .when(!self.time.is_empty(), |el| {
                el.child(div().flex_none().type_row().text_color(c.text_faint).child(self.time))
            })
            .children(self.actions);
        let detail = (!self.detail.is_empty()).then(|| div().type_row().text_color(c.text_soft).child(self.detail));
        let parts = div().col().when(self.works, |el| el.pl(px(44.))).children(self.parts);
        let id = self.id.clone();
        let card = div()
            .id(self.id)
            .test_support()
            .role(Role::Group)
            .aria_label(self.title)
            .card(cx)
            .border_color(c.edge())
            .bg(c.raised)
            .col()
            .mt(px(24.))
            .px(px(20.))
            .py(px(18.))
            .child(head)
            .children(detail)
            .child(parts);
        motion::fade(card, SharedString::from(format!("in-{id:?}")), cx)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaudeDisc {
    Works,
    /// The user did not read all that Claude proposes.
    Proposes,
    Rests,
}

/// The waves of Claude in a circle. They have their color while Claude works.
pub fn claude_disc(state: ClaudeDisc, cx: &App) -> Div {
    let c = cx.colors();
    let works = state == ClaudeDisc::Works;
    let back = if works { c.claude.opacity(0.16) } else { c.hover };
    let waves = Waves::new().size(17.);
    div().row().flex_none().justify_center().size(px(32.)).rounded_full().bg(back).child(if works {
        waves.into_any_element()
    } else {
        waves.quiet(if state == ClaudeDisc::Proposes { c.claude } else { c.text_soft }).into_any_element()
    })
}

/// What Claude did, line by line. The last one goes on.
pub fn round_steps(steps: impl IntoIterator<Item = (SharedString, bool)>, cx: &App) -> Div {
    let green = cx.colors().added;
    let line = move |(text, goes_on): (SharedString, bool)| {
        let mark = match goes_on {
            true => Waves::new().size(14.).into_any_element(),
            false => icon(Icon::Check).size(px(14.)).text_color(green).into_any_element(),
        };
        div()
            .row()
            .gap(px(9.))
            .type_row()
            .child(div().flex_none().child(mark))
            .child(div().min_w_0().truncate().child(text))
    };
    div().col().mt(px(14.)).gap(px(7.)).children(steps.into_iter().map(line))
}

/// A quiet line at the end of a card.
pub fn round_note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().mt(px(14.)).type_row().text_color(cx.colors().text_faint).child(text.into())
}

/// Why something is as it is, under what it explains.
pub fn round_why(text: impl Into<SharedString>, cx: &App) -> Div {
    round_quiet(text, cx).mt(px(10.))
}

/// A text of the user or of Claude, in the size of a message.
pub fn round_text(text: impl Into<SharedString>, cx: &App) -> Div {
    div().type_message().text_color(cx.colors().text_strong).child(text.into())
}

/// A line of a list that Claude gives.
pub fn round_item(text: impl Into<SharedString>, cx: &App) -> Div {
    div().type_row().text_color(cx.colors().text).child(text.into())
}

pub fn round_quiet(text: impl Into<SharedString>, cx: &App) -> Div {
    div().type_row().text_color(cx.colors().text_soft).child(text.into())
}

/// The rows of a group, one under the other.
pub fn round_rows(rows: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().col().mt(px(22.)).children(rows)
}

/// The last line of a reading: when it was, then what can come after.
pub fn round_end(text: impl Into<SharedString>, action: Option<impl IntoElement>, cx: &App) -> Div {
    let text = div().type_body().text_color(cx.colors().text_faint).child(text.into());
    div().row().mt(px(22.)).min_h(px(30.)).gap(px(10.)).child(text).children(action)
}

/// A title over a part of the page.
pub fn round_label(name: impl Into<SharedString>, cx: &App) -> Div {
    div().type_body().text_color(cx.colors().text_soft).child(name.into())
}

/// The title of a group of comments, with the action on all of them.
pub fn round_group(name: impl Into<SharedString>, all: Option<impl IntoElement>, cx: &App) -> Div {
    let all = all.map(|all| div().flex_none().mr(px(-BUTTON_EDGE)).child(all));
    div().row().mt(px(10.)).min_h(px(30.)).child(round_label(name, cx).fill()).children(all)
}

/// The comments of the check that go to the same place, under their title.
pub fn round_batch(
    name: impl Into<SharedString>,
    all: Option<impl IntoElement>,
    rows: impl IntoIterator<Item = impl IntoElement>,
    cx: &App,
) -> Div {
    div().col().mt(px(12.)).child(round_group(name, all, cx)).children(rows)
}

/// A title with its content under it.
pub fn round_part(name: impl Into<SharedString>, content: impl IntoElement, cx: &App) -> Div {
    round_named(name, content, cx).mt(px(22.))
}

/// The same over a text box, which has an edge.
pub fn round_box(name: impl Into<SharedString>, field: impl IntoElement, cx: &App) -> Div {
    div().col().mt(px(24.)).gap(px(6.)).child(round_label(name, cx)).child(field)
}

/// The same without the space over it, for a group of `round_pair`.
pub fn round_named(name: impl Into<SharedString>, content: impl IntoElement, cx: &App) -> Div {
    div().col().gap(px(2.)).child(round_label(name, cx)).child(content)
}

/// Two groups side by side, or one under the other in a narrow place.
pub fn round_pair(groups: impl IntoIterator<Item = impl IntoElement>) -> Div {
    let group = |group| div().flex_1().flex_basis(px(210.)).min_w_0().child(group);
    div()
        .flex()
        .flex_wrap()
        .items_start()
        .mt(px(18.))
        .gap_x(px(36.))
        .gap_y(px(20.))
        .children(groups.into_iter().map(group))
}

/// The text boxes of a card, under its title.
pub fn round_fields(fields: impl IntoIterator<Item = AnyElement>) -> Div {
    div().col().mt(px(14.)).gap(px(8.)).children(fields)
}

/// A choice of the user in a card, with what it does under its name.
pub fn round_choice(
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    on: bool,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let name = name.into();
    let text = div()
        .col()
        .fill()
        .type_row()
        .text_color(c.text)
        .child(name.clone())
        .child(div().type_body().text_color(c.text_soft).child(detail.into()));
    let switch = super::Switch::new(id.into(), name, on).on_toggle(on_toggle);
    div().row().mt(px(14.)).gap(px(12.)).child(text).child(switch)
}

/// The buttons at the bottom of a card, then a faint text at its end.
pub fn round_foot(actions: impl IntoIterator<Item = AnyElement>, end: impl Into<SharedString>, cx: &App) -> Div {
    let end = end.into();
    let end = div()
        .id("round-foot")
        .test_support()
        .aria_label(end.clone())
        .fill()
        .type_body()
        .text_right()
        .truncate()
        .text_color(cx.colors().text_faint)
        .child(end);
    div().row().mt(px(16.)).gap(px(8.)).children(actions).child(end)
}

/// A line that holds, or that Claude takes into account.
pub fn round_check(text: impl Into<SharedString>, faint: bool, cx: &App) -> Div {
    let c = cx.colors();
    let mark = icon(Icon::Check).size(px(if faint { 14. } else { 15. }));
    div()
        .flex()
        .gap(px(10.))
        .py(px(3.))
        .type_row()
        .text_color(if faint { c.text_soft } else { c.text })
        .child(div().row().flex_none().h(px(20.)).child(mark.text_color(if faint { c.text_soft } else { c.added })))
        .child(div().min_w_0().child(text.into()))
}

/// A line that opens on the details of what Claude did.
pub fn round_fold(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    open: bool,
    lines: impl IntoIterator<Item = SharedString>,
    code: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let name = name.into();
    let head = div()
        .id(id.into())
        .test_support()
        .role(Role::Button)
        .aria_label(name.clone())
        .aria_expanded(open)
        .tab_index(0)
        .flex()
        .items_center()
        .gap(px(8.))
        .min_h(px(28.))
        .type_row()
        .cursor_pointer()
        .hover(move |s| s.text_color(c.text_strong))
        .focus_visible(move |s| s.text_color(c.link))
        .child(name)
        .child(icon(if open { Icon::ChevronDown } else { Icon::ChevronRight }).size(px(12.)).text_color(c.text_faint))
        .on_click(on_click);
    let line = move |text: SharedString| {
        let line = div().py(px(2.)).child(text);
        if code { line.type_code() } else { line.type_body() }
    };
    let lines = open.then(|| {
        div()
            .col()
            .mb(px(6.))
            .ml(px(1.))
            .pl(px(12.))
            .border_l_1()
            .border_color(c.line_strong)
            .text_color(c.text_soft)
            .children(lines.into_iter().map(line))
    });
    div().col().child(div().flex().child(head)).children(lines)
}

/// The line over the comments: what Claude proposes and why.
pub fn round_top(
    disc: Option<impl IntoElement>,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    end: Option<impl IntoElement>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let detail = detail.into();
    let text = div()
        .col()
        .fill()
        .child(div().type_message().strong().text_color(c.text_strong).child(title.into()))
        .when(!detail.is_empty(), |el| el.child(div().type_body().text_color(c.text_soft).child(detail)));
    let end = end.map(|end| div().flex_none().mr(px(-BUTTON_EDGE)).child(end));
    div().row().mt(px(24.)).gap(px(12.)).children(disc).child(text).children(end)
}

/// What a step says when it has nothing to show, with what to do next.
pub fn round_nothing(
    id: impl Into<ElementId>,
    good: bool,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    actions: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> AnyElement {
    let c = cx.colors();
    let (id, title, detail) = (id.into(), title.into(), detail.into());
    let actions: Vec<AnyElement> = actions.into_iter().collect();
    let mark = good.then(|| {
        let check = icon(Icon::Check).size(px(18.)).text_color(c.added);
        div().row().flex_none().h(px(23.)).child(check)
    });
    let text = div()
        .col()
        .fill()
        .child(div().type_message().strong().text_color(c.text_strong).child(title.clone()))
        .when(!detail.is_empty(), |el| el.child(div().type_row().text_color(c.text_soft).child(detail)))
        .when(!actions.is_empty(), |el| el.child(div().row().mt(px(12.)).gap(px(6.)).children(actions)));
    let nothing = div()
        .id(id.clone())
        .test_support()
        .role(Role::Status)
        .aria_label(title)
        .flex()
        .mt(px(26.))
        .gap(px(12.))
        .children(mark)
        .child(text);
    motion::fade(nothing, SharedString::from(format!("in-{id:?}")), cx)
}
