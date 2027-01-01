//! The sidebar: the pages of the app, the conversations of the user under them, and its foot.

use super::{Dot, GivenName, OnClick, Tone, Waves, icon, tip};
use crate::{
    Button, Icon, Layout as _, Tokens as _, Type as _, motion,
    pixel::{Cover, cover},
    size,
};
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, ClickEvent, Div, ElementId, MouseButton, Pixels, Point,
    SharedString, TestSupportExt as _, Window, div, prelude::*, px,
};
use std::{rc::Rc, time::Duration};

/// The height of a row with one line. Two lines take less than two of them.
const ROW: f32 = 31.;
/// The height of the name of a group.
const TITLE: f32 = 35.;
/// The seconds of a row that leaves, of the gap that closes, of a row that comes back and of its place that opens.
const LEAVES: f32 = 0.22;
/// The rows under it start to close the gap before it is gone.
const WAITS: f32 = 0.08;
const CLOSES: f32 = 0.24;
const ARRIVES: f32 = 0.34;
const OPENS: f32 = 0.16;

type OnMenu = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Frame {
    None,
    Strong,
    Soft,
}

/// A page of the app in the sidebar, or an action that is always there.
#[derive(IntoElement)]
pub struct NavRow {
    id: ElementId,
    icon: Icon,
    name: SharedString,
    end: Option<AnyElement>,
    frame: Frame,
    narrow: bool,
    bare: bool,
    tip: Option<SharedString>,
    selected: bool,
    on_click: Option<OnClick>,
}

impl NavRow {
    pub fn new(id: impl Into<ElementId>, icon: Icon, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            name: name.into(),
            end: None,
            frame: Frame::None,
            narrow: false,
            bare: false,
            tip: None,
            selected: false,
            on_click: None,
        }
    }

    /// A count, or the key of the page.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end = Some(end.into_any_element());
        self
    }

    /// The action that starts something. Its frame is full.
    pub fn framed(mut self) -> Self {
        self.frame = Frame::Strong;
        self
    }

    /// An action that finds something. Its frame is empty, so it stays behind the one that starts something.
    pub fn outlined(mut self) -> Self {
        self.frame = Frame::Soft;
        self
    }

    /// As wide as its text, for the foot of the sidebar.
    pub fn narrow(mut self) -> Self {
        self.narrow = true;
        self
    }

    /// Only the icon and the count. The name is in the tooltip.
    pub fn bare(mut self) -> Self {
        (self.narrow, self.bare, self.tip) = (true, true, Some(self.name.clone()));
        self
    }

    pub fn tip(mut self, text: impl Into<SharedString>) -> Self {
        self.tip = Some(text.into());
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

impl RenderOnce for NavRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let framed = self.frame != Frame::None;
        let name = match self.frame {
            Frame::Strong => div().strong().text_color(c.text_strong),
            Frame::Soft => div().text_color(c.text_faint),
            Frame::None => div(),
        };
        div()
            .id(self.id)
            .test_support()
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(self.name.clone())
            .aria_selected(self.selected)
            .tab_index(0)
            .row()
            .flex_none()
            .gap(px(if self.narrow { 8. } else { 11. }))
            .when(!self.narrow, |el| el.w_full())
            .h(px(if framed { size::NAV_ROW + 2. } else { size::NAV_ROW }))
            .px(px(if self.narrow { 8. } else { 9. }))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(if framed { c.line_strong } else { c.line.opacity(0.) })
            .text_color(c.text_soft)
            .whitespace_nowrap()
            .cursor_pointer()
            .when(self.frame == Frame::Strong, |el| el.bg(c.raised))
            .when_else(
                self.selected,
                |el| el.bg(c.active).text_color(c.text_strong),
                |el| el.hover(move |s| s.bg(c.hover)),
            )
            .focus_visible(move |s| s.border_color(c.text_strong))
            .child(icon(self.icon))
            .when(!self.bare, |el| el.child(name.when(!self.narrow, |el| el.fill().truncate()).child(self.name)))
            .children(self.end)
            .when_some(self.tip, |el, text| el.tooltip(tip(text)))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// The name of a group of conversations.
pub fn side_title(name: impl Into<SharedString>, cx: &App) -> Div {
    div().type_small().px(px(10.)).pt(px(14.)).pb(px(4.)).text_color(cx.colors().text_faint).child(name.into())
}

/// What happens in a conversation, before its title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideMark {
    None,
    /// It waits for the user.
    Asks,
    /// Claude works.
    Works,
    /// The work of Claude waits for a time, and it goes on alone.
    Paused,
    Failed,
    /// The kind of a thing that the user keeps here.
    Kind(Icon),
}

/// A conversation in the sidebar: its title, then what it waits for on a second line, or its age at the end.
#[derive(IntoElement)]
pub struct SideRow {
    id: SharedString,
    title: SharedString,
    mark: SideMark,
    detail: Option<SharedString>,
    age: Option<SharedString>,
    selected: bool,
    by_claude: bool,
    on_click: Option<OnClick>,
    on_menu: Option<OnMenu>,
}

impl SideRow {
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            mark: SideMark::None,
            detail: None,
            age: None,
            selected: false,
            by_claude: false,
            on_click: None,
            on_menu: None,
        }
    }

    /// Claude gives the title, so a new one comes in from the left.
    pub fn by_claude(mut self, by_claude: bool) -> Self {
        self.by_claude = by_claude;
        self
    }

    pub fn mark(mut self, mark: SideMark) -> Self {
        self.mark = mark;
        self
    }

    /// The second line. The title is then brighter, because the row says something new.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// At the end of the first line, in one or two characters and a letter.
    pub fn age(mut self, age: impl Into<SharedString>) -> Self {
        self.age = Some(age.into());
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

    /// The menu of the row, from its button or from the right button of the mouse. It gets the place of the pointer.
    pub fn on_menu(mut self, action: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_menu = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for SideRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let group = SharedString::from(format!("side-{}", self.id));
        let two = self.detail.is_some();
        let mark = match self.mark {
            SideMark::None => None,
            SideMark::Asks => Some(Dot::new(Tone::Signal).into_any_element()),
            SideMark::Failed => Some(Dot::new(Tone::Bad).into_any_element()),
            SideMark::Works => Some(Waves::new().into_any_element()),
            SideMark::Paused => Some(Waves::new().held(true).into_any_element()),
            SideMark::Kind(kind) => {
                Some(icon(kind).size(px(size::ICON_SMALL)).text_color(c.text_faint).into_any_element())
            }
        };
        let mark = div().row().justify_center().flex_none().w(px(16.)).h(px(18.)).children(mark);
        let name = match &self.detail {
            Some(detail) => format!("{}, {detail}", self.title),
            None => self.title.to_string(),
        };
        let over = if self.selected { c.active } else { c.window };
        let given = GivenName::new(format!("name-{}", self.id), self.title.clone(), over).by_claude(self.by_claude);
        let texts = div()
            .fill()
            .child(
                div().truncate().line_height(px(18.)).text_color(if two { c.text } else { c.text_soft }).child(given),
            )
            .children(
                self.detail
                    .map(|detail| div().type_small().truncate().mt(px(2.)).text_color(c.text_soft).child(detail)),
            );
        let more = self.on_menu.clone().map(|open| {
            div().absolute().right(px(3.)).top(px(1.)).invisible().group_hover(group.clone(), |s| s.visible()).child(
                Button::icon(
                    SharedString::from(format!("more-{}", self.id)),
                    Icon::More,
                    format!("More, {}", self.title),
                )
                .no_tab_stop()
                .on_click(move |event, window, cx| open(event.position(), window, cx)),
            )
        });
        let hides_age = self.on_menu.is_some();
        div()
            .id(self.id.clone())
            .test_support()
            .group(group.clone())
            .role(gpui_kit::accesskit::Role::ListItem)
            .aria_label(name)
            .aria_selected(self.selected)
            .tab_index(0)
            .relative()
            .flex()
            .flex_none()
            .w_full()
            .gap(px(9.))
            .min_h(px(ROW))
            .px(px(9.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line.opacity(0.))
            .when_else(two, |el| el.items_start().py(px(5.)), |el| el.items_center())
            .cursor_pointer()
            .when_else(self.selected, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover)))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .child(mark)
            .child(texts)
            .children(self.age.map(|age| {
                div()
                    .type_small()
                    .flex_none()
                    .text_color(c.text_faint)
                    .when(hides_age, |el| el.group_hover(group, |s| s.invisible()))
                    .child(age)
            }))
            .children(more)
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
            .when_some(self.on_menu, |el, open| {
                el.on_mouse_down(MouseButton::Right, move |event, window, cx| open(event.position, window, cx))
            })
    }
}

/// A row that leaves the list or comes back to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideWay {
    Leaves,
    Arrives,
}

impl SideWay {
    pub fn lasts(self) -> Duration {
        Duration::from_secs_f32(match self {
            Self::Leaves => WAITS + CLOSES,
            Self::Arrives => ARRIVES,
        })
    }

    /// The part of the height that shows, from 0 to 1, at a part of the time.
    fn open(self, t: f32) -> f32 {
        let secs = t * self.lasts().as_secs_f32();
        match self {
            Self::Leaves => 1. - motion::ease_out(((secs - WAITS) / CLOSES).clamp(0., 1.)),
            Self::Arrives => motion::ease_out((secs / OPENS).min(1.)),
        }
    }
}

/// A row on its way out or on its way back, under points of the color of the sidebar.
pub fn side_moves(row: SideRow, way: SideWay, window: &mut Window, cx: &mut App) -> AnyElement {
    let full = if row.detail.is_some() { 2. * ROW } else { ROW };
    let id = row.id.clone();
    let (over, seconds) = match way {
        SideWay::Leaves => (Cover::HidesBack, LEAVES),
        SideWay::Arrives => (Cover::Shows, ARRIVES),
    };
    let page = cx.colors().window;
    let points = cover(SharedString::from(format!("points-{id}")), over, seconds, page, window, cx);
    let row = div().relative().flex_none().w_full().overflow_hidden().child(row).children(points);
    if motion::is_still(cx) {
        return row.into_any_element();
    }
    row.with_animation(SharedString::from(format!("way-{id}")), Animation::new(way.lasts()), move |row, t| {
        let part = way.open(t);
        if part < 1. { row.max_h(px((full * part).round())) } else { row }
    })
    .into_any_element()
}

/// The name of a group whose only row leaves or comes back: it closes and opens with this row.
pub fn side_title_moves(name: &'static str, way: SideWay, cx: &App) -> AnyElement {
    let title = side_title(name, cx).flex_none().overflow_hidden();
    if motion::is_still(cx) {
        return title.into_any_element();
    }
    let id = SharedString::from(format!("group-{way:?}-{name}"));
    let moves = move |title: Div, t| {
        let part = way.open(t);
        if part < 1. {
            title.h(px((TITLE * part).round())).pt(px((14. * part).round())).pb_0().opacity(part)
        } else {
            title
        }
    };
    title.with_animation(id, Animation::new(way.lasts()), moves).into_any_element()
}

/// The last line of a list that stops, such as the older conversations.
pub fn side_more(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let c = *cx.colors();
    let text = text.into();
    div()
        .id(id.into())
        .test_support()
        .role(gpui_kit::accesskit::Role::Button)
        .aria_label(text.clone())
        .tab_index(0)
        .row()
        .flex_none()
        .w_full()
        .min_h(px(31.))
        .pl(px(34.))
        .pr(px(9.))
        .rounded(px(size::RADIUS))
        .border_1()
        .border_color(c.line.opacity(0.))
        .text_color(c.text_faint)
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover))
        .focus_visible(move |s| s.border_color(c.text_strong))
        .child(text)
        .on_click(action)
        .into_any_element()
}

/// The place of a notice, above the foot. Without a notice, it takes no room.
pub fn side_notice(notice: Option<AnyElement>) -> Div {
    div().col().flex_none().when(notice.is_some(), |place| place.pt(px(4.)).px(px(8.)).pb(px(8.))).children(notice)
}

/// A notice over the page, when the window shows no sidebar.
pub fn side_notice_over(notice: impl IntoElement) -> Div {
    div().absolute().left(px(8.)).bottom(px(8.)).w(px(size::SIDEBAR)).child(notice)
}

/// The foot of the sidebar: what the app says about itself, then its settings at the end. A small square on the
/// settings says that a part of the setup is missing.
pub fn side_foot(
    rows: impl IntoIterator<Item = impl IntoElement>,
    settings: impl IntoElement,
    is_unfinished: bool,
    cx: &App,
) -> Div {
    let square = || {
        let corner = div().absolute().top(px(3.)).right(px(3.)).size(px(6.)).bg(cx.colors().text_soft);
        corner.id("setup-unfinished").test_support()
    };
    div()
        .row()
        .flex_none()
        .gap(px(4.))
        .p(px(8.))
        .border_t_1()
        .border_color(cx.colors().line)
        .children(rows)
        .child(div().flex_1())
        .child(div().relative().child(settings).when(is_unfinished, |el| el.child(square())))
}

/// A count at the end of a page of the sidebar.
pub fn side_count(count: usize, tone: SideTone, cx: &App) -> Div {
    let c = cx.colors();
    let color = match tone {
        SideTone::Asks => c.signal_text,
        SideTone::Works => c.claude,
        SideTone::Plain => c.text_soft,
    };
    div().strong().flex_none().text_color(color).child(count.to_string())
}

/// The todos: how many wait today, or else how many the list has.
pub fn side_due(due: usize, open: usize, cx: &App) -> Option<Div> {
    let c = cx.colors();
    match (due, open) {
        (0, 0) => None,
        (0, open) => Some(div().flex_none().text_color(c.text_faint).child(open.to_string())),
        (due, _) => Some(div().strong().flex_none().text_color(c.signal_text).child(format!("{due} due"))),
    }
}

/// What a count of the sidebar counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideTone {
    /// What waits for the user.
    Asks,
    /// The agents that work.
    Works,
    Plain,
}
