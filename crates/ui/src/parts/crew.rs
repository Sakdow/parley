//! The page of the agents: a list at the left, and what the user picked in it at the right.

use super::{AgentFace, OnClick, Waves, WorkMark, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, pixel::spot, size, style};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, FocusHandle, SharedString, Stateful, TestSupportExt as _, Window,
    accesskit::Role, base::ObservedElement, div, prelude::*, px, relative,
};
use std::rc::Rc;

/// The list takes a part of the page between these two widths.
const LIST: (f32, f32, f32) = (312., 0.3, 380.);
const LINE: f32 = 46.;
const PICK: f32 = 34.;
/// An agent that works for another one starts here.
const HELPER: f32 = 34.;

/// Two columns. Each one scrolls alone.
pub fn split_page(
    id: &'static str,
    name: &'static str,
    focus: &FocusHandle,
    list: impl IntoElement,
    page: impl IntoElement,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let (least, part, most) = LIST;
    let list = div().col().flex_none().w(relative(part)).h_full().child(list);
    // The tabs of the head keep their place with a large text.
    let list = list.min_w(style::text(least)).max_w(style::text(most));
    div()
        .id(id)
        .test_support()
        .role(Role::Main)
        .aria_label(name)
        .track_focus(focus)
        .flex()
        .size_full()
        .child(list.border_r_1().border_color(cx.colors().line))
        .child(div().col().fill().h_full().child(page))
}

/// The name of the place of the list, under the head of the page.
pub const SPLIT_LIST: &str = "split-list";

/// The list of the page, under its head.
pub fn split_side(head: impl IntoElement, lines: impl IntoElement) -> Div {
    let lines = div().relative().col().fill().min_h_0().child(spot(SPLIT_LIST)).child(lines);
    div().col().size_full().child(head).child(lines)
}

/// The title of the page, its action, and the tabs under them.
pub fn split_head(
    title: impl Into<SharedString>,
    action: Option<impl IntoElement>,
    tabs: impl IntoIterator<Item = PageTab>,
    cx: &App,
) -> Div {
    let title = title.into();
    let name = div().id("page-title").role(Role::Heading).aria_label(title.clone()).fill();
    let title = name.type_page().text_color(cx.colors().text_strong).child(title);
    let head = div().row().flex_none().min_h(px(30.)).pt(px(24.)).pl(px(20.)).pr(px(12.));
    let tabs = div()
        .id("page-tabs")
        .test_support()
        .role(Role::TabList)
        .flex()
        .flex_none()
        .px(px(11.))
        .border_b_1()
        .border_color(cx.colors().line)
        .children(tabs);
    div().col().flex_none().child(head.child(title).children(action)).child(tabs)
}

/// One of the lists of the page, with the number of its lines.
#[derive(IntoElement)]
pub struct PageTab {
    id: ElementId,
    name: SharedString,
    count: Option<usize>,
    on: bool,
    on_click: Option<OnClick>,
}

impl PageTab {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, count: usize, on: bool) -> Self {
        Self { id: id.into(), name: name.into(), count: Some(count), on, on_click: None }
    }

    /// A tab that has nothing to count.
    pub fn plain(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool) -> Self {
        Self { id: id.into(), name: name.into(), count: None, on, on_click: None }
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for PageTab {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let on = self.on;
        div()
            .id(self.id)
            .test_support()
            .role(Role::Tab)
            .aria_label(self.name.clone())
            .aria_selected(on)
            .tab_index(0)
            .relative()
            .row()
            .gap(px(7.))
            .h(px(size::TAB_BAR))
            .px(px(10.))
            .whitespace_nowrap()
            .text_color(if on { c.text_strong } else { c.text_soft })
            .when(on, |el| {
                el.strong()
                    .child(div().absolute().left(px(9.)).right(px(9.)).bottom(px(-1.)).h(px(2.)).bg(c.text_strong))
            })
            .hover(move |s| s.text_color(c.text_strong))
            .focus_visible(move |s| s.text_color(c.link))
            .child(self.name)
            .children(self.count.map(|count| div().type_small().text_color(c.text_faint).child(count.to_string())))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer().on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// The scroll of the list of the page.
pub fn split_list(id: &'static str, lines: impl IntoIterator<Item = impl IntoElement>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::List)
        .col()
        .fill()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(10.))
        .pt(px(14.))
        .pb(px(28.))
        // The page scrolls: a line keeps its height when the window is small.
        .children(lines.into_iter().map(|line| div().flex_none().child(line)))
}

/// The name of a group of lines.
pub fn split_title(name: impl Into<SharedString>, first: bool, cx: &App) -> Div {
    let above = if first { 2. } else { 18. };
    div().px(px(10.)).pt(px(above)).pb(px(4.)).text_color(cx.colors().text_soft).child(name.into())
}

/// The conversation of a group of agents. The title opens it, and the button at its end folds the group.
#[derive(IntoElement)]
pub struct RoomTitle {
    id: SharedString,
    mark: WorkMark,
    title: SharedString,
    folded: bool,
    count: usize,
    works: bool,
    asks: bool,
    tight: bool,
    on_click: Option<OnClick>,
    on_fold: Option<OnClick>,
}

impl RoomTitle {
    pub fn new(id: impl Into<SharedString>, mark: WorkMark, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            mark,
            title: title.into(),
            folded: false,
            count: 0,
            works: false,
            asks: false,
            tight: false,
            on_click: None,
            on_fold: None,
        }
    }

    /// The number of its agents. It shows when the group is folded.
    pub fn count(mut self, count: usize) -> Self {
        self.count = count;
        self
    }

    pub fn folded(mut self, folded: bool) -> Self {
        self.folded = folded;
        self
    }

    /// One of its agents works. A folded group still shows it.
    pub fn works(mut self, works: bool) -> Self {
        self.works = works;
        self
    }

    /// One of its agents waits for the user. A folded group still shows it.
    pub fn asks(mut self, asks: bool) -> Self {
        self.asks = asks;
        self
    }

    /// No agent is above it: it is the first one, or the group before it is folded.
    pub fn tight(mut self, tight: bool) -> Self {
        self.tight = tight;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }

    pub fn on_fold(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_fold = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for RoomTitle {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let title = div()
            .id(SharedString::from(format!("room-{}", self.id)))
            .test_support()
            .role(Role::Link)
            .aria_label(self.title.clone())
            .tab_index(0)
            .row()
            .fill()
            .gap(px(10.))
            .cursor_pointer()
            .text_color(c.text)
            .hover(move |s| s.text_color(c.text_strong))
            .focus_visible(move |s| s.text_color(c.link))
            .child(self.mark.size(22.))
            .child(div().fill().type_title().strong().truncate().child(self.title.clone()))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)));
        let state = match (self.asks, self.works) {
            (true, _) => Some(super::Dot::new(super::Tone::Signal).into_any_element()),
            (_, true) => Some(Waves::new().into_any_element()),
            _ => None,
        };
        let count = div().type_small().text_color(c.text_faint).child(self.count.to_string());
        let state = self.folded.then(|| div().row().flex_none().gap(px(8.)).child(count).children(state));
        let fold = self.on_fold.map(|fold| {
            let (glyph, verb) = if self.folded { (Icon::ChevronRight, "Unfold") } else { (Icon::ChevronDown, "Fold") };
            super::Button::icon(
                SharedString::from(format!("fold-{}", self.id)),
                glyph,
                format!("{verb} {}", self.title),
            )
            .quiet()
            .small()
            .fine()
            .tip(verb)
            .on_click(move |event, window, cx| fold(event, window, cx))
        });
        div()
            .row()
            .gap(px(8.))
            .pl(px(10.))
            .pr(px(5.))
            .pt(px(if self.tight { 0. } else { 18. }))
            .pb(px(4.))
            .child(title)
            .children(state)
            .children(fold)
    }
}

/// One agent: its face, its name, what it does now, and since when it is still.
#[derive(IntoElement)]
pub struct AgentLine {
    id: ElementId,
    face: AgentFace,
    name: SharedString,
    line: SharedString,
    time: SharedString,
    works: bool,
    asks: bool,
    helper: bool,
    selected: bool,
    on_click: Option<OnClick>,
}

impl AgentLine {
    pub fn new(id: impl Into<ElementId>, face: AgentFace, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            face,
            name: name.into(),
            line: SharedString::default(),
            time: SharedString::default(),
            works: false,
            asks: false,
            helper: false,
            selected: false,
            on_click: None,
        }
    }

    pub fn line(mut self, line: impl Into<SharedString>) -> Self {
        self.line = line.into();
        self
    }

    /// When it stopped. An agent that works shows its waves in this place.
    pub fn time(mut self, time: impl Into<SharedString>) -> Self {
        self.time = time.into();
        self
    }

    pub fn works(mut self, works: bool) -> Self {
        self.works = works;
        self
    }

    /// It waits for the user.
    pub fn asks(mut self, asks: bool) -> Self {
        self.asks = asks;
        self
    }

    /// It works for the agent above it.
    pub fn helper(mut self, helper: bool) -> Self {
        self.helper = helper;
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

impl RenderOnce for AgentLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let tone = if self.works { c.text } else { c.text_faint };
        let end = match (self.asks, self.works) {
            (true, _) => div().child(super::Dot::new(super::Tone::Signal)),
            (_, true) => div().child(Waves::new()),
            _ => div().type_small().text_color(c.text_faint).child(self.time),
        };
        let name = SharedString::from(format!("{}, {}", self.name, self.line));
        let place = spot(super::face_of(&self.id.to_string()));
        picked_line(self.id, name, self.selected, cx)
            .h(px(LINE))
            .gap(px(12.))
            .pl(px(if self.helper { HELPER } else { 10. }))
            .pr(px(12.))
            .child(div().relative().flex_none().child(place).child(self.face))
            .child(
                div()
                    .col()
                    .fill()
                    .child(
                        div()
                            .strong()
                            .type_title()
                            .line_height(px(18.))
                            .truncate()
                            .text_color(c.text_strong)
                            .child(self.name),
                    )
                    .child(div().line_height(px(18.)).truncate().text_color(tone).child(self.line)),
            )
            .child(div().flex_none().child(end))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer().on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

fn picked_line(id: ElementId, name: SharedString, selected: bool, cx: &App) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    div()
        .id(id)
        .test_support()
        .role(Role::ListItem)
        .aria_label(name)
        .aria_selected(selected)
        .tab_index(0)
        .row()
        .w_full()
        .rounded(px(size::RADIUS_FIELD))
        .border_1()
        .border_color(c.line.opacity(0.))
        .when_else(selected, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover)))
        .focus_visible(move |s| s.border_color(c.text_strong))
}

/// A line of one name: a step or a list of steps.
#[derive(IntoElement)]
pub struct PickLine {
    id: ElementId,
    icon: Option<Icon>,
    name: SharedString,
    tag: Option<SharedString>,
    side: SharedString,
    track: Vec<Icon>,
    quiet: bool,
    goes: bool,
    selected: bool,
    on_click: Option<OnClick>,
}

impl PickLine {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon: None,
            name: name.into(),
            tag: None,
            side: SharedString::default(),
            track: Vec::new(),
            quiet: false,
            goes: false,
            selected: false,
            on_click: None,
        }
    }

    /// The line that makes a new one.
    pub fn add(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self { quiet: true, ..Self::new(id, name).icon(Icon::Plus) }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn tag(mut self, tag: Option<impl Into<SharedString>>) -> Self {
        self.tag = tag.map(Into::into);
        self
    }

    /// The text at the right end.
    pub fn side(mut self, side: impl Into<SharedString>) -> Self {
        self.side = side.into();
        self
    }

    /// The icons of the steps, in their order, at the right end.
    pub fn track(mut self, track: Vec<Icon>) -> Self {
        self.track = track;
        self
    }

    /// The line opens another page.
    pub fn goes(mut self) -> Self {
        self.goes = true;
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

impl RenderOnce for PickLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        /// The icons that a line has the place for.
        const TRACK: usize = 7;
        let c = *cx.colors();
        let more = self.track.len().saturating_sub(TRACK);
        let track = self.track.into_iter().take(TRACK).map(|step| icon(step).size(px(size::ICON_SMALL)));
        let tag = self.tag.map(|tag| {
            div().flex_none().type_small().px(px(6.)).rounded(px(4.)).border_1().border_color(c.line_strong).child(tag)
        });
        let side = div().fill().flex().justify_end().text_color(c.text_faint);
        picked_line(self.id, self.name.clone(), self.selected, cx)
            .min_h(px(PICK))
            .gap(px(10.))
            .px(px(9.))
            .text_color(c.text_soft)
            .children(self.icon.map(|glyph| icon(glyph).size(px(size::ICON))))
            .child(
                div()
                    .flex_none()
                    .max_w(gpui_kit::relative(0.7))
                    .truncate()
                    .when(!self.quiet, |el| el.strong())
                    .text_color(if self.quiet { c.text_soft } else { c.text_strong })
                    .child(self.name),
            )
            .children(tag)
            .child(
                side.child(div().min_w_0().truncate().child(self.side))
                    .child(div().row().gap(px(5.)).children(track))
                    .when(more > 0, |el| el.child(div().pl(px(5.)).type_small().child(format!("+{more}")))),
            )
            .when(self.goes, |el| el.child(icon(Icon::ChevronRight).size(px(12.)).text_color(c.text_faint)))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer().on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// What the page says when a list has nothing.
pub fn split_none(text: impl Into<SharedString>, cx: &App) -> Div {
    div().px(px(10.)).py(px(8.)).text_color(cx.colors().text_faint).child(text.into())
}

/// The head of a conversation with an agent: who it is, for whom it works, and what the user can do.
pub fn agent_head(
    face: AgentFace,
    name: impl Into<SharedString>,
    about: impl IntoElement,
    actions: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    div()
        .row()
        .flex_none()
        .min_h(px(56.))
        .gap(px(12.))
        .pl(px(18.))
        .pr(px(12.))
        .border_b_1()
        .border_color(c.line)
        .child(face.size(28.))
        .child(
            div()
                .col()
                .fill()
                .child(div().type_title().line_height(px(18.)).text_color(c.text_strong).child(name.into()))
                .child(div().row().line_height(px(18.)).text_color(c.text_soft).child(about)),
        )
        .child(div().row().flex_none().gap(px(8.)).children(actions))
}

/// For whom an agent works. The work is a link, cut when the head has no place for it.
pub fn agent_about(text: impl Into<SharedString>, place: Option<ObservedElement<Stateful<Div>>>) -> Div {
    div().row().fill().gap(px(4.)).child(div().flex_none().child(text.into())).children(place)
}

pub fn agent_place(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let title = title.into();
    div()
        .id(id)
        .test_support()
        .role(Role::Link)
        .aria_label(title.clone())
        .tab_index(0)
        .min_w_0()
        .truncate()
        .cursor_pointer()
        .text_color(c.text_soft)
        .hover(move |s| s.text_color(c.text_strong))
        .focus_visible(move |s| s.text_color(c.link))
        .child(title)
}
