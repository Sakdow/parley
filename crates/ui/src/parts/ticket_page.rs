//! The page of one ticket: its text at the left, its fields at the right, its story under the text, and the box that
//! starts the work at the bottom.

use super::{Avatar, Dot, OnClick, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, Waves, size};
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Div, ElementId, FocusHandle, Hsla, Pixels, SharedString, Stateful,
    TestSupportExt as _, Window, accesskit::Role, base::ObservedElement, canvas, div, linear_color_stop,
    linear_gradient, prelude::*, px,
};
use std::rc::Rc;

/// Under this width of the page the fields of a ticket go above its text.
const WIDE: f32 = 690.;
/// The width of the page of a ticket with its margins, and of its text.
const PAGE: f32 = 1010.;
pub(super) const TEXT: f32 = 660.;
const TEXT_MIN: f32 = 320.;
const SIDE: f32 = 224.;
/// The box at the bottom goes out of the text by the space inside it, so the words line up.
const DOCK_OUT: f32 = 14.;
/// A long comment shows this much.
const CLAMP: f32 = 190.;
/// Under this width the words of the steps leave the line, and the icons stay.
const TRACK_TEXT: f32 = 60.;

/// The fields of a ticket have their column beside the text.
pub fn ticket_has_side(width: f32) -> bool {
    width >= WIDE
}

/// The two columns of a page of this width. The line of the text and the column of the fields use the same, so they line up.
fn columns(text: Div, side: Option<Div>, width: f32) -> Div {
    let gap = (width * 0.0375).clamp(26., 44.);
    let text = text.flex_basis(px(TEXT_MIN)).flex_grow(999.).flex_shrink(1.).min_w_0().max_w(px(TEXT));
    let page = div().w_full().max_w(px(PAGE)).px(px(size::BOARD_MARGIN)).flex().justify_center().gap(px(gap));
    let side = side.map(|side| side.flex_basis(px(SIDE)).flex_grow(1.).flex_shrink(1.).min_w_0().ml(px(-8.)));
    div().w_full().flex().justify_center().child(page.child(text).children(side))
}

/// A line of the page of a ticket, in the column of its text.
pub fn ticket_line(content: impl IntoElement, width: f32) -> Div {
    columns(div().child(content), ticket_has_side(width).then(div), width)
}

/// A line with the width of the page, from the left of its text.
pub(super) fn wide_line(content: impl IntoElement, width: f32) -> Div {
    let page = div().w_full().max_w(px(PAGE)).px(px(size::BOARD_MARGIN));
    let start = div().w_full().when(!ticket_has_side(width), |el| el.max_w(px(TEXT))).child(content);
    div().w_full().flex().justify_center().child(page.flex().justify_center().child(start))
}

/// The fields of the ticket, at the right of its text. They stay in place while the text scrolls.
pub fn ticket_side(fields: impl IntoElement, width: f32) -> Div {
    let fields = div()
        .id("ticket-fields")
        .test_support()
        .role(Role::Complementary)
        .aria_label("Fields of the ticket")
        .max_h_full()
        .overflow_y_scroll()
        .pt(px(24.))
        .pb(px(24.))
        .child(fields);
    div().absolute().inset_0().child(columns(div(), Some(div().h_full().child(fields)), width).h_full())
}

/// Put it in a part to hear its width when it is not `width` any more.
pub fn hear_width(width: f32, on_width: impl FnOnce(f32, &mut Window, &mut App) + 'static) -> impl IntoElement {
    let measure = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let now = f32::from(bounds.size.width);
        if (now - width).abs() > 0.5 {
            window.defer(cx, move |window, cx| on_width(now, window, cx));
        }
    };
    canvas(measure, |_, (), _, _| {}).absolute().top_0().left_0().size_full()
}

/// The page of a ticket: its text, and its fields over it. `on_width` hears the width of the page when it changes.
pub fn ticket_page(
    list: impl IntoElement,
    side: Option<impl IntoElement>,
    width: f32,
    on_width: impl FnOnce(f32, &mut Window, &mut App) + 'static,
) -> Div {
    div().relative().flex_1().min_h_0().child(list).child(hear_width(width, on_width)).children(side)
}

/// The whole page of a ticket: its head, its tabs, then what the open tab holds.
pub fn ticket_root(
    id: &'static str,
    name: impl Into<SharedString>,
    focus: &FocusHandle,
) -> ObservedElement<Stateful<Div>> {
    div().id(id).test_support().role(Role::Main).aria_label(name.into()).track_focus(focus).size_full().col()
}

/// The conversation at the left, with its own width, then the ticket.
pub fn ticket_beside(left: impl IntoElement, right: impl IntoElement, cx: &App) -> Div {
    let right = div().col().fill().h_full().border_l_1().border_color(cx.colors().line).child(right);
    div().flex().flex_1().min_h_0().child(left).child(right)
}

/// What takes the page under the tabs.
pub fn ticket_rest(content: impl IntoElement) -> Div {
    div().flex_1().min_h_0().child(content)
}

/// The first thing of a page that has no column for the fields.
pub fn ticket_top(content: impl IntoElement) -> Div {
    div().pt(px(24.)).child(content)
}

/// The facts of a ticket on one line, then a button at the right.
pub fn ticket_facts(facts: impl IntoIterator<Item = impl IntoElement>, end: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .pt(px(24.))
        .pb(px(14.))
        .child(div().fill().flex().flex_wrap().gap_x(px(16.)).gap_y(px(2.)).children(facts))
        .child(end)
}

/// A part of the page: its title, then its lines.
pub fn ticket_section(title: impl Into<SharedString>, cx: &App) -> Div {
    let title = title.into();
    let head = div()
        .id(SharedString::from(format!("section-{title}")))
        .test_support()
        .role(Role::Heading)
        .aria_label(title.clone())
        .row()
        .min_h(px(30.))
        .type_title()
        .text_color(cx.colors().text_strong)
        .child(title);
    div().col().pt(px(30.)).child(head)
}

/// The closed questions of the ticket, with a line between them.
pub fn ticket_answers(rows: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    let line = cx.colors().line;
    let rows = rows.into_iter().enumerate();
    div().col().pb(px(14.)).children(rows.map(|(at, row)| {
        div().mx(px(-10.)).px(px(10.)).py(px(2.)).when(at > 0, |el| el.border_t_1().border_color(line)).child(row)
    }))
}

/// The lines of a section that the pointer lights. They go out of the text by their inside space.
pub fn ticket_rows(rows: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().col().mx(px(-8.)).children(rows)
}

/// The title of a part that opens and closes, with what it holds in few words.
pub fn ticket_fold(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    open: bool,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let title = title.into();
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(title.clone())
        .aria_expanded(open)
        .tab_index(0)
        .row()
        .gap(px(8.))
        .mt(px(30.))
        .min_h(px(30.))
        .cursor_pointer()
        .text_color(c.text_strong)
        .focus_visible(move |s| s.text_color(c.link))
        .child(div().type_title().child(title))
        .child(div().text_color(c.text_faint).child(detail.into()))
        .child(icon(if open { Icon::ChevronDown } else { Icon::ChevronRight }).size(px(12.)))
}

/// Another ticket, a pull request or a file that the ticket names.
#[derive(IntoElement)]
pub struct TicketLinkRow {
    id: ElementId,
    lead: Option<(SharedString, SharedString)>,
    icon: Option<Icon>,
    title: SharedString,
    end: SharedString,
    hue: Option<Hsla>,
    on_click: Option<OnClick>,
}

impl TicketLinkRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, end: impl Into<SharedString>) -> Self {
        Self { id: id.into(), lead: None, icon: None, title: title.into(), end: end.into(), hue: None, on_click: None }
    }

    /// How it is linked, then its key.
    pub fn lead(mut self, how: impl Into<SharedString>, key: impl Into<SharedString>) -> Self {
        self.lead = Some((how.into(), key.into()));
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The color of its state.
    pub fn hue(mut self, hue: Hsla) -> Self {
        self.hue = Some(hue);
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for TicketLinkRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let word = |width: f32, color: Hsla, text: SharedString| {
            div().type_small().flex_none().w(px(width)).truncate().text_color(color).child(text)
        };
        let lead = self.lead.map(|(how, key)| [word(96., c.text_faint, how), word(88., c.text_soft, key)]).into_iter();
        div()
            .id(self.id)
            .test_support()
            .role(Role::Link)
            .aria_label(self.title.clone())
            .tab_index(0)
            .row()
            .gap(px(10.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .children(lead.flatten())
            .children(self.icon.map(|glyph| icon(glyph).size(px(15.)).text_color(c.text_soft)))
            .child(div().fill().truncate().text_color(c.text_strong).child(self.title))
            .child(
                div()
                    .row()
                    .flex_none()
                    .max_w(px(200.))
                    .gap(px(7.))
                    .type_small()
                    .text_color(if self.hue.is_some() { c.text_soft } else { c.text_faint })
                    .children(self.hue.map(Dot::hue))
                    .child(div().min_w_0().truncate().child(self.end)),
            )
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// The name of a group of the checklist.
pub fn check_title(name: impl Into<SharedString>, cx: &App) -> Div {
    div().type_small().pt(px(8.)).text_color(cx.colors().text_faint).child(name.into())
}

/// A line of the checklist, to read.
pub fn check_line(done: bool, text: impl Into<SharedString>, cx: &App) -> Div {
    let c = cx.colors();
    let mark = match done {
        true => icon(Icon::Check).size(px(13.)).text_color(c.text_faint).into_any_element(),
        false => div().size(px(5.)).rounded_full().bg(c.text_faint).into_any_element(),
    };
    div()
        .flex()
        .gap(px(10.))
        .py(px(4.))
        .child(div().row().justify_center().flex_none().size(px(14.)).mt(px(3.)).child(mark))
        .child(div().fill().text_color(if done { c.text_soft } else { c.text }).child(text.into()))
}

/// One comment. Its children come under its text, such as the button that takes it back.
#[derive(IntoElement)]
pub struct TicketTalk {
    id: SharedString,
    author: SharedString,
    at: SharedString,
    body: AnyElement,
    clamped: bool,
    reply: Option<AnyElement>,
    under: Vec<AnyElement>,
}

impl TicketTalk {
    pub fn new(
        id: impl Into<SharedString>,
        author: impl Into<SharedString>,
        at: impl Into<SharedString>,
        body: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            author: author.into(),
            at: at.into(),
            body: body.into_any_element(),
            clamped: false,
            reply: None,
            under: Vec::new(),
        }
    }

    /// Only the start of the text shows.
    pub fn clamped(mut self, clamped: bool) -> Self {
        self.clamped = clamped;
        self
    }

    /// The button that answers. It shows when the pointer is on the comment.
    pub fn reply(mut self, button: impl IntoElement) -> Self {
        self.reply = Some(button.into_any_element());
        self
    }
}

impl ParentElement for TicketTalk {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.under.extend(elements);
    }
}

impl RenderOnce for TicketTalk {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let head = div()
            .row()
            .min_h(px(26.))
            .gap(px(8.))
            .text_color(c.text_faint)
            .child(div().text_color(c.text_strong).child(self.author.clone()))
            .child(div().fill().truncate().child(self.at))
            .children(self.reply.map(|reply| div().opacity(0.).group_hover("talk", |s| s.opacity(1.)).child(reply)));
        let body = div().relative().type_row().line_height(px(22.)).child(self.body).when(self.clamped, |el| {
            let fade = linear_gradient(180., linear_color_stop(c.pane.opacity(0.), 0.), linear_color_stop(c.pane, 1.));
            let shade = div().absolute().left_0().right_0().bottom_0().h(px(CLAMP * 0.4)).bg(fade);
            el.max_h(px(CLAMP)).overflow_hidden().child(shade)
        });
        let under = div().col().items_start().gap(px(4.)).children(self.under);
        div()
            .id(self.id)
            .test_support()
            .role(Role::Article)
            .aria_label(SharedString::from(format!("Comment of {}", self.author)))
            .group("talk")
            .flex()
            .gap(px(12.))
            .pt(px(16.))
            .child(div().flex_none().child(Avatar::new(self.author).size(26.)))
            .child(div().col().fill().child(head).child(body).child(under))
    }
}

/// What happens to a comment that did not leave, or to a change that failed, with its button.
pub fn talk_state(text: impl Into<SharedString>, wrong: bool, button: impl IntoElement, cx: &App) -> Div {
    let color = if wrong { cx.colors().removed } else { cx.colors().text_soft };
    div().row().pt(px(4.)).gap(px(10.)).text_color(color).child(text.into()).child(button)
}

/// One change of one field: who, what, and the values before and after. A field without values only says that it changed.
pub fn ticket_event(
    author: impl Into<SharedString>,
    what: impl Into<SharedString>,
    values: Option<(SharedString, SharedString)>,
    at: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let author = author.into();
    let values = values.into_iter().flat_map(|(from, to)| {
        [
            div().text_color(c.text_soft).child(from),
            div().text_color(c.text_faint).child("→"),
            div().text_color(c.text_strong).child(to),
        ]
    });
    let words = div()
        .fill()
        .flex()
        .flex_wrap()
        .gap_x(px(6.))
        .child(div().text_color(c.text_strong).child(author.clone()))
        .child(div().text_color(c.text_soft).child(what.into()))
        .children(values);
    div()
        .flex()
        .gap(px(12.))
        .py(px(6.))
        .child(div().row().justify_center().flex_none().w(px(26.)).child(Avatar::new(author).size(20.)))
        .child(words)
        .child(div().flex_none().type_small().pt(px(2.)).text_color(c.text_faint).child(at.into()))
}

/// A field of several lines with its edge, then the buttons that show when it has a text.
pub fn write_box(area: impl IntoElement, focused: bool, foot: Option<impl IntoElement>, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .col()
        .w_full()
        .gap(px(8.))
        .px(px(11.))
        .py(px(7.))
        .rounded(px(size::RADIUS_FIELD))
        .bg(c.field())
        .border_1()
        .border_color(if focused { c.text_faint } else { c.line_strong })
        .child(area)
        .children(foot)
}

/// The description of a ticket.
pub fn ticket_text(text: impl IntoElement) -> Div {
    div().type_page_text().child(text)
}

/// A quiet line, such as why a part of the page is empty.
pub fn ticket_quiet(text: impl Into<SharedString>, cx: &App) -> Div {
    div().py(px(8.)).text_color(cx.colors().text_faint).child(text.into())
}

/// The choice between the comments and the history, over them.
pub fn story_bar(choice: impl IntoElement) -> Div {
    div().row().pt(px(30.)).min_h(px(60.)).child(choice)
}

/// The box of the comment, at the end of the page.
pub fn write_end(content: impl IntoElement) -> Div {
    div().pt(px(14.)).pb(px(56.)).child(content)
}

/// Lines under each other.
pub fn plain_lines(first: impl IntoIterator<Item = AnyElement>, lines: impl IntoIterator<Item = Div>) -> Div {
    div().col().children(first).children(lines)
}

/// Buttons at the two ends of a line.
pub fn ends(start: impl IntoElement, end: impl IntoElement) -> Div {
    div().row().justify_between().gap(px(8.)).child(start).child(end)
}

/// The questions that the ticket leaves, in one card with the button that copies them.
pub fn question_card(
    title: impl Into<SharedString>,
    copy: impl IntoElement,
    questions: impl IntoIterator<Item = impl IntoElement>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let head = div()
        .row()
        .gap(px(10.))
        .child(Waves::new().size(15.))
        .child(div().fill().type_title().text_color(c.text_strong).child(title.into()))
        .child(copy);
    div()
        .col()
        .mb(px(24.))
        .pt(px(12.))
        .pb(px(14.))
        .pl(px(16.))
        .pr(px(14.))
        .rounded(px(size::RADIUS_CARD))
        .border_1()
        .border_color(c.line)
        .bg(c.raised)
        .child(head)
        .children(questions)
}

/// One question of the card: its words, the field of the answer and a button at its right. A click on the words goes
/// in the field.
pub fn question_line(
    at: usize,
    text: impl Into<SharedString>,
    field: impl IntoElement,
    end: Option<impl IntoElement>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let answer = div().flex().items_center().gap(px(6.)).child(div().fill().child(field)).children(end);
    let text = div().id(("question", at)).test_support().type_row().child(text.into()).on_click(on_click);
    div().col().pt(px(10.)).gap(px(5.)).child(text).child(answer)
}

/// The bottom of the page of a ticket. The text fades before it.
pub fn ticket_dock(content: impl IntoElement, width: f32, cx: &App) -> Div {
    let c = cx.colors();
    let fade = linear_gradient(180., linear_color_stop(c.pane.opacity(0.), 0.), linear_color_stop(c.pane, 1.));
    let shade = div().absolute().left_0().right_0().top(px(-24.)).h(px(24.)).bg(fade);
    div().flex_none().relative().pb(px(14.)).child(shade).child(ticket_line(content, width))
}

/// The box that starts the work: what the user adds to the ticket, then a line of actions.
pub fn dock_box(
    area: impl IntoElement,
    focused: bool,
    start: impl IntoElement,
    ends: impl IntoIterator<Item = impl IntoElement>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let foot = div()
        .row()
        .gap(px(12.))
        .pt(px(6.))
        .pb(px(8.))
        .pl(px(DOCK_OUT))
        .pr(px(8.))
        .child(div().fill().child(start))
        .children(ends);
    div()
        .col()
        .mx(px(-DOCK_OUT))
        .rounded(px(size::RADIUS_CARD))
        .bg(c.raised)
        .border_1()
        .border_color(if focused { c.text_faint } else { c.line_strong })
        .child(div().px(px(DOCK_OUT)).pt(px(12.)).pb(px(4.)).child(area))
        .child(foot)
}

/// The steps of a work in one line: their icons, then what they do together. A click opens them.
pub fn track_line(
    id: impl Into<ElementId>,
    icons: impl IntoIterator<Item = Icon>,
    text: impl Into<SharedString>,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let text = text.into();
    let icons = icons.into_iter().map(|glyph| icon(glyph).size(px(size::ICON_SMALL)));
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(text.clone())
        .tab_index(0)
        .flex()
        .flex_wrap()
        .items_center()
        .content_start()
        .h(px(20.))
        .overflow_hidden()
        .gap_x(px(12.))
        .text_color(c.text_soft)
        .cursor_pointer()
        .hover(move |s| s.text_color(c.text_strong))
        .focus_visible(move |s| s.text_color(c.link))
        .child(div().row().flex_none().h(px(20.)).gap(px(9.)).children(icons))
        .child(div().flex_1().min_w(px(TRACK_TEXT)).truncate().child(text))
}
