//! The panel on the right that tells what Claude has in mind: a bar with its parts, then groups of short lines.

use super::{Button, OnClick, section_title};
use crate::{Icon, Layout as _, Palette, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, FocusHandle, Hsla, IntoElement, ScrollHandle, SharedString, Stateful,
    TestSupportExt as _, Window, base::ObservedElement, canvas, div, fill, linear_color_stop, linear_gradient,
    prelude::*, px, relative,
};

const WIDTH: f32 = 372.;
const LINE: f32 = 26.;
const TOOL: f32 = 44.;

/// The panel itself. Its content scrolls below its title.
pub fn side_panel(
    id: &'static str,
    title: &'static str,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    content: impl IntoElement,
    cx: &App,
) -> Stateful<Div> {
    let c = *cx.colors();
    let close = Button::icon("close", Icon::Close, "Close").key("Esc").on_click(on_close);
    let title = div().fill().type_title().text_color(c.text_strong).child(title);
    let head = div().row().flex_none().pt(px(10.)).pb(px(4.)).pl(px(18.)).pr(px(10.)).child(title).child(close);
    div()
        .id(id)
        .floating(cx)
        .type_body()
        .text_color(c.text)
        .w(px(WIDTH))
        .h_full()
        .col()
        .overflow_hidden()
        .child(head)
        .child(div().flex_1().min_h_0().child(content))
}

/// A group of lines of the panel. `end` acts on all of them.
pub fn panel_group(title: &'static str, end: Option<AnyElement>, lines: Vec<AnyElement>, cx: &App) -> Div {
    let title = section_title(title, div().children(end), cx).px(px(8.)).pb(px(4.));
    div().col().w_full().px(px(10.)).pt(px(16.)).child(title).children(lines)
}

/// The three greys of the bar, from the part that a new thread removes to the ones that always stay.
fn grey(at: usize, c: &Palette) -> Hsla {
    match at {
        0 => c.text_strong,
        1 => c.text_soft,
        _ => c.text_faint,
    }
}

/// A part of the context: its name, and its share from 0 to 1.
pub struct ContextPart {
    pub name: &'static str,
    pub share: f32,
    /// Its share in words, such as `14%`.
    pub words: SharedString,
    /// What it holds. It shows when the pointer stays on the line.
    pub detail: SharedString,
}

/// How full the context is: one bar, then one line for each part.
pub fn context_bar(parts: Vec<ContextPart>, end: impl IntoElement, cx: &App) -> Div {
    let c = *cx.colors();
    let fill = |(at, part): (usize, &ContextPart)| div().h_full().w(relative(part.share)).bg(grey(at, &c));
    let bar = div().flex().gap(px(1.)).h(px(6.)).rounded_full().overflow_hidden().bg(c.line_strong);
    let bar = bar.children(parts.iter().enumerate().map(fill));
    let line = |(at, part): (usize, ContextPart)| {
        div()
            .id(("context-part", at))
            .test_support()
            .aria_label(format!("{}, {}", part.name, part.words))
            .row()
            .gap(px(9.))
            .h(px(LINE))
            .tooltip(super::tip(part.detail))
            .child(div().size(px(8.)).rounded(px(2.)).bg(grey(at, &c)))
            .child(div().fill().child(part.name))
            .child(div().text_color(c.text_faint).child(part.words))
    };
    div()
        .col()
        .w_full()
        .px(px(18.))
        .pt(px(8.))
        .child(bar)
        .child(div().col().pt(px(6.)).children(parts.into_iter().enumerate().map(line)))
        .child(div().flex().pt(px(8.)).child(end))
}

/// One line of a group: what it is, and where it comes from at the end.
#[derive(IntoElement)]
pub struct PanelLine {
    id: ElementId,
    name: SharedString,
    end: SharedString,
    spoken: Option<SharedString>,
    detail: Option<SharedString>,
    start: Option<AnyElement>,
    chevron: Option<Icon>,
    selected: bool,
    faint: bool,
    on_click: Option<OnClick>,
}

impl PanelLine {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            end: SharedString::default(),
            spoken: None,
            detail: None,
            start: None,
            chevron: None,
            selected: false,
            faint: false,
            on_click: None,
        }
    }

    pub fn end(mut self, end: impl Into<SharedString>) -> Self {
        self.end = end.into();
        self
    }

    /// What a screen reader says, if it is more than the two texts.
    pub fn spoken(mut self, name: impl Into<SharedString>) -> Self {
        self.spoken = Some(name.into());
        self
    }

    /// Shows when the pointer stays on the line.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into()).filter(|detail| !detail.is_empty());
        self
    }

    pub fn start(mut self, element: impl IntoElement) -> Self {
        self.start = Some(element.into_any_element());
        self
    }

    pub fn chevron(mut self, icon: Icon) -> Self {
        self.chevron = Some(icon);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn faint(mut self) -> Self {
        self.faint = true;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(std::rc::Rc::new(action));
        self
    }
}

impl RenderOnce for PanelLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let spoken = self.spoken.unwrap_or_else(|| match self.end.is_empty() {
            true => self.name.clone(),
            false => format!("{}, {}", self.name, self.end).into(),
        });
        let name = div().fill().truncate().when(self.faint, |el| el.text_color(c.text_faint)).child(self.name);
        div()
            .id(self.id)
            .test_support()
            .role(gpui_kit::accesskit::Role::ListItem)
            .aria_label(spoken)
            .aria_selected(self.selected)
            .row()
            .gap(px(10.))
            .w_full()
            .h(px(LINE))
            .px(px(8.))
            .rounded(px(size::RADIUS))
            .when(self.selected, |el| el.bg(c.active))
            .when_some(self.detail, |el, detail| el.tooltip(super::tip(detail)))
            .children(self.start)
            .child(name)
            .child(div().flex_none().max_w(px(170.)).truncate().text_color(c.text_faint).child(self.end))
            .children(self.chevron.map(|glyph| super::icon(glyph).size(px(13.)).text_color(c.text_faint)))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer()
                    .tab_index(0)
                    .focus_visible(move |s| s.bg(c.hover))
                    .when(!self.selected, |el| el.hover(move |s| s.bg(c.hover)))
                    .on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// A tool of Claude: its name, what it does under it, and the switch or the button that acts on it.
pub fn tool_line(
    name: impl Into<SharedString>,
    on: bool,
    under: impl IntoElement,
    end: impl IntoElement,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let name = div().truncate().when(!on, |el| el.text_color(c.text_faint)).child(name.into());
    let under = div().type_small().text_color(c.text_faint).child(under);
    div().row().gap(px(10.)).min_h(px(TOOL)).px(px(8.)).child(div().col().fill().child(name).child(under)).child(end)
}

/// What the lines of a group cannot say in one line.
pub fn panel_note(text: impl IntoElement, cx: &App) -> Div {
    div().col().gap(px(5.)).px(px(8.)).pb(px(8.)).type_small().text_color(cx.colors().text_soft).child(text)
}

/// The margin that a line has in a group, for a line that is alone in the list.
pub fn panel_inside(line: impl IntoElement) -> Div {
    div().w_full().px(px(10.)).child(line)
}

/// The search of a long group, above the switch of its kinds.
pub fn panel_find(field: impl IntoElement, kinds: impl IntoElement) -> Div {
    div().col().gap(px(6.)).px(px(8.)).pb(px(6.)).child(field).child(div().flex().child(kinds))
}

/// Why a tool does not work, or what it waits for.
pub fn tool_state(id: (&'static str, usize), text: String, bad: bool, cx: &App) -> impl IntoElement + use<> {
    let (text, c) = (SharedString::from(text), *cx.colors());
    let state = div().id(id).test_support().aria_label(text.clone()).tooltip(super::tip(text.clone()));
    state.line_clamp(2).when(bad, |el| el.text_color(c.removed)).child(text)
}

/// Takes no place, for a line of a list that has nothing to show any more.
pub fn no_line() -> AnyElement {
    div().into_any_element()
}

/// A limit: its name and how full it is, a bar, then when it starts again.
pub fn limit_line(
    name: impl Into<SharedString>,
    percent: f32,
    full: bool,
    note: impl Into<SharedString>,
    cx: &App,
) -> Div {
    credit_line(name, format!("{percent:.0}%"), Some(percent), full, note, cx)
}

/// What the credits of the account paid: the amount, a bar if the account has a maximum, then this maximum.
pub fn credit_line(
    name: impl Into<SharedString>,
    amount: impl Into<SharedString>,
    percent: Option<f32>,
    full: bool,
    note: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let ink = if full { c.signal_text } else { c.text_strong };
    let head = div()
        .row()
        .justify_between()
        .child(div().strong().text_color(c.text_strong).child(name.into()))
        .child(div().text_color(ink).child(amount.into()));
    let bar = percent.map(|percent| {
        let part = relative((percent / 100.).clamp(0., 1.));
        let fill = div().h_full().w(part).bg(if full { c.signal } else { c.text_strong });
        div().mt(px(5.)).h(px(4.)).bg(c.line_strong).child(fill)
    });
    div()
        .col()
        .flex_none()
        .pb(px(12.))
        .child(head)
        .children(bar)
        .child(div().pt(px(4.)).type_small().text_color(c.text_faint).child(note.into()))
}

/// The space around the content of a small card.
pub(super) const DROP_SIDE: f32 = 16.;
pub(super) const DROP_TOP: f32 = 14.;

/// A small card under a button of the top bar, such as the limits.
pub fn drop_card(id: &'static str, focus: &FocusHandle, cx: &App) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let card = div().id(id).test_support().track_focus(focus).floating(cx).type_body().text_color(c.text);
    card.col().w(px(320.)).px(px(DROP_SIDE)).pt(px(DROP_TOP)).pb(px(10.))
}

/// A line of such a card: what it is, and a number at its end.
pub fn drop_line(name: impl Into<SharedString>, end: impl Into<SharedString>, cx: &App) -> Div {
    let end = div().flex_none().text_color(cx.colors().text_faint).child(end.into());
    div().row().flex_none().gap(px(10.)).min_h(px(LINE)).child(div().fill().truncate().child(name.into())).child(end)
}

/// The dialog that asks one thing: its title, what it holds, then its buttons on the right.
pub fn dialog(
    id: &'static str,
    title: impl Into<SharedString>,
    width: f32,
    content: Vec<AnyElement>,
    acts: Vec<AnyElement>,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let title = div().type_title().text_color(c.text_strong).child(title.into());
    let foot = div().row().justify_end().gap(px(8.)).pt(px(14.)).children(acts);
    div()
        .id(id)
        .test_support()
        .role(gpui_kit::accesskit::Role::Dialog)
        .floating(cx)
        .type_body()
        .text_color(c.text)
        .col()
        .w(px(width))
        .max_w_full()
        .px(px(20.))
        .pt(px(18.))
        .pb(px(14.))
        .child(title)
        .children(content)
        .child(foot)
}

/// How high the last lines of a scrolled part fade.
const FADE: f32 = 36.;

/// The part of a sheet between its title and its foot. It scrolls, and its last lines fade while others wait below.
pub fn sheet_body(id: &'static str, scroll: &ScrollHandle, content: impl IntoElement, cx: &App) -> Div {
    let back = cx.colors().raised;
    let rest = scroll.clone();
    let fade = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            if rest.max_offset().y + rest.offset().y > px(1.) {
                let (from, to) = (linear_color_stop(back.opacity(0.), 0.), linear_color_stop(back, 1.));
                window.paint_quad(fill(bounds, linear_gradient(180., from, to)));
            }
        },
    );
    let body = div().id(id).col().min_h_0().overflow_y_scroll().track_scroll(scroll).child(content);
    div().relative().col().min_h_0().child(body).child(fade.absolute().left_0().right_0().bottom_0().h(px(FADE)))
}

/// A text that the user corrects in a dialog.
pub fn dialog_text(field: impl IntoElement, cx: &App) -> Div {
    div().mt(px(10.)).px(px(14.)).py(px(10.)).rounded(px(size::RADIUS_FIELD)).bg(cx.colors().window).child(field)
}

pub fn dialog_note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().pt(px(8.)).text_color(cx.colors().text_soft).child(text.into())
}
