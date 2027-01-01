//! The work of Claude in a thread: one line for each tool, and the line of an event, which can fold a run of them.

use super::{OnClick, Waves, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Hsla, SharedString, TestSupportExt as _, Window, accesskit::Role, div,
    prelude::*, px,
};
use std::rc::Rc;

const LINE: f32 = 28.;

/// Where a tool is, for the color of its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineState {
    #[default]
    Done,
    Running,
    Failed,
    Declined,
}

/// One tool on one line: what Claude did, on what, then how it ended.
#[derive(IntoElement)]
pub struct ToolLine {
    id: ElementId,
    glyph: Icon,
    verb: SharedString,
    object: SharedString,
    place: Option<SharedString>,
    end: Vec<AnyElement>,
    gave: Option<SharedString>,
    state: LineState,
    nested: bool,
    open: Option<bool>,
    on_click: Option<OnClick>,
}

impl ToolLine {
    pub fn new(id: impl Into<ElementId>, glyph: Icon, verb: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            glyph,
            verb: verb.into(),
            object: SharedString::default(),
            place: None,
            end: Vec::new(),
            gave: None,
            state: LineState::Done,
            nested: false,
            open: None,
            on_click: None,
        }
    }

    /// What the tool works on, such as the name of a file.
    pub fn object(mut self, object: impl Into<SharedString>) -> Self {
        self.object = object.into();
        self
    }

    /// Where the object is, such as the folder of a file.
    pub fn place(mut self, place: Option<impl Into<SharedString>>) -> Self {
        self.place = place.map(Into::into).filter(|place: &SharedString| !place.is_empty());
        self
    }

    /// At the end of the line, such as the lines that an edit adds.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end.push(end.into_any_element());
        self
    }

    /// What the tool gave back, in a few words. They end the line, and a screen reader says them too.
    pub fn gave(mut self, gave: impl Into<SharedString>) -> Self {
        self.gave = Some(gave.into());
        self
    }

    pub fn state(mut self, state: LineState) -> Self {
        self.state = state;
        self
    }

    /// A step of a subagent, under its call.
    pub fn nested(mut self, nested: bool) -> Self {
        self.nested = nested;
        self
    }

    /// The line opens in place, on what the tool got and gave back.
    pub fn folds(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for ToolLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let tone = match self.state {
            LineState::Failed => c.removed,
            LineState::Declined => c.signal_text,
            LineState::Done | LineState::Running => c.text_faint,
        };
        let mark = match self.state {
            LineState::Running => Waves::new().into_any_element(),
            _ => icon(self.glyph).size(px(size::ICON_SMALL)).text_color(tone).into_any_element(),
        };
        let name = format!("{} {}", self.verb, self.object).trim().to_string();
        let name = self.gave.iter().fold(name, |name, gave| format!("{name}, {gave}"));
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(name)
            .when_some(self.open, |el, open| el.aria_expanded(open))
            .tab_index(0)
            .row()
            .gap(px(9.))
            .min_h(px(LINE))
            .rounded(px(size::RADIUS))
            .text_color(c.text_soft)
            .when(self.nested, |el| el.ml(px(16.)))
            .when(self.open.is_some(), |el| el.px(px(8.)).mr(px(-8.)).when(!self.nested, |el| el.ml(px(-8.))))
            .when(self.open == Some(true), |el| el.bg(c.hover))
            .child(div().w(px(size::ICON)).flex().flex_none().justify_center().child(mark))
            .child(div().flex_none().child(self.verb))
            .child(
                div()
                    .row()
                    .fill()
                    .gap(px(6.))
                    .child(div().min_w_0().truncate().text_color(c.text_strong).child(self.object))
                    .children(
                        self.place
                            .map(|place| div().min_w_0().truncate().type_small().text_color(c.text_faint).child(place)),
                    ),
            )
            .child(
                div()
                    .row()
                    .flex_none()
                    .gap(px(6.))
                    .type_small()
                    .text_color(tone)
                    .children(self.end)
                    .children(self.gave),
            )
            .children(self.open.map(|open| {
                let chevron = if open { Icon::ChevronDown } else { Icon::ChevronRight };
                icon(chevron).size(px(12.)).text_color(c.text_faint)
            }))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(c.hover))
                    .focus_visible(move |s| s.bg(c.hover))
                    .on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// Events that follow each other, close to each other.
pub fn event_lines(lines: impl IntoIterator<Item = AnyElement>) -> Div {
    div().col().gap(px(2.)).children(lines)
}

/// Something that happened in a conversation: what, then who did it and when. It opens on a click, in place or beside.
#[derive(IntoElement)]
pub struct EventLine {
    id: ElementId,
    glyph: Icon,
    hue: Option<Hsla>,
    title: SharedString,
    under: Option<SharedString>,
    quote: Option<SharedString>,
    name: Option<SharedString>,
    who: Option<SharedString>,
    at: Option<SharedString>,
    clock: Option<AnyElement>,
    below: Option<AnyElement>,
    open: Option<bool>,
    running: bool,
    held: bool,
    on_click: Option<OnClick>,
}

impl EventLine {
    pub fn new(id: impl Into<ElementId>, glyph: Icon, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            glyph,
            hue: None,
            title: title.into(),
            under: None,
            quote: None,
            name: None,
            who: None,
            at: None,
            clock: None,
            below: None,
            open: None,
            running: false,
            held: false,
            on_click: None,
        }
    }

    /// The color of the icon, when the event is good or bad.
    pub fn hue(mut self, hue: Option<Hsla>) -> Self {
        self.hue = hue;
        self
    }

    /// Words of the event under its line, such as the problem that an agent found.
    pub fn quote(mut self, quote: Option<String>) -> Self {
        self.quote = quote.filter(|quote| !quote.is_empty()).map(Into::into);
        self
    }

    /// Under the title, such as the answer of the user.
    pub fn under(mut self, under: impl Into<SharedString>) -> Self {
        self.under = Some(under.into());
        self
    }

    /// What the line holds, or why its work failed. It starts at the title.
    pub fn below(mut self, below: Option<impl IntoElement>) -> Self {
        self.below = below.map(IntoElement::into_any_element);
        self
    }

    /// What a screen reader says, when the title is not enough.
    pub fn name(mut self, name: Option<String>) -> Self {
        self.name = name.map(Into::into);
        self
    }

    /// At the end of the line: a person, or how long it took.
    pub fn who(mut self, who: Option<String>) -> Self {
        self.who = who.map(Into::into);
        self
    }

    pub fn at(mut self, at: Option<String>) -> Self {
        self.at = at.map(Into::into);
        self
    }

    /// The time that runs, at the end of the line.
    pub fn clock(mut self, clock: Option<impl IntoElement>) -> Self {
        self.clock = clock.map(IntoElement::into_any_element);
        self
    }

    /// The line holds a run of tools, that shows under it when it is open.
    pub fn folds(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    pub fn running(mut self, running: bool) -> Self {
        self.running = running;
        self
    }

    /// The work is on pause, so its sign is two bars.
    pub fn held(mut self, held: bool) -> Self {
        self.held = held;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for EventLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let mark = match self.running {
            true => Waves::new().held(self.held).into_any_element(),
            false => {
                let hue = self.hue.unwrap_or(c.text_soft);
                icon(self.glyph).size(px(size::ICON)).text_color(hue).into_any_element()
            }
        };
        // The line of the tools changes while Claude works, so it keeps its height.
        let keeps = self.open.is_some() || self.running;
        let chevron = if self.open == Some(true) { Icon::ChevronDown } else { Icon::ChevronRight };
        let name = self.name.unwrap_or_else(|| {
            let more = [&self.under, &self.who].into_iter().flatten().map(|part| format!(", {part}"));
            format!("{}{}", self.title, more.collect::<String>()).into()
        });
        let quiet = |text: SharedString| div().flex_none().text_color(c.text_faint).child(text);
        let ink = if self.running { c.text_soft } else { c.text };
        let quote = self.quote.map(|quote| {
            let quote = div().ml(px(8.)).pl(px(19.)).border_l_1().border_color(c.line_strong).child(quote);
            quote.my(px(3.)).type_row().text_color(c.text_soft)
        });
        let role = if self.on_click.is_some() { Role::Button } else { Role::Note };
        let line = div()
            .id(self.id)
            .test_support()
            .role(role)
            .aria_label(name)
            .when_some(self.open, |el, open| el.aria_expanded(open))
            .row()
            .gap(px(12.))
            .mx(px(-10.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(size::RADIUS))
            .child(div().w(px(size::ICON)).h(px(20.)).row().flex_none().self_start().justify_center().child(mark))
            .child(
                div()
                    .col()
                    .fill()
                    .type_row()
                    .text_color(ink)
                    .child(div().when(keeps, |el| el.truncate()).child(self.title))
                    .children(self.under.map(|under| div().strong().text_color(c.text_soft).child(under))),
            )
            .children(self.who.map(quiet))
            .children(self.at.map(quiet))
            .children(self.clock)
            // The place of the chevron stays, so the times of a list make one column.
            .child(div().size(px(size::ICON_SMALL)).flex_none().when(self.on_click.is_some(), |el| {
                el.child(icon(chevron).size(px(size::ICON_SMALL)).text_color(c.text_faint))
            }))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer()
                    .tab_index(0)
                    .hover(move |s| s.bg(c.hover))
                    .focus_visible(move |s| s.bg(c.hover))
                    .on_click(move |event, window, cx| action(event, window, cx))
            });
        let below = self.below.map(|below| div().pl(px(size::ICON + 12.)).pt(px(3.)).pb(px(8.)).child(below));
        div().col().child(line).children(quote).children(below)
    }
}
