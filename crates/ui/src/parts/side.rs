//! The sidebar: the pages of the app, the conversations of the user under them, and its foot.

use super::{Dot, OnClick, Tone, Waves, icon};
use crate::{Button, Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, MouseButton, Pixels, Point, SharedString, TestSupportExt as _, Window,
    div, prelude::*, px,
};
use std::rc::Rc;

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
            .child(name.when(!self.narrow, |el| el.fill().truncate()).child(self.name))
            .children(self.end)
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
            on_click: None,
            on_menu: None,
        }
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
            SideMark::Paused => Some(icon(Icon::Pause).size(px(13.)).text_color(c.text_faint).into_any_element()),
            SideMark::Kind(kind) => {
                Some(icon(kind).size(px(size::ICON_SMALL)).text_color(c.text_faint).into_any_element())
            }
        };
        let mark = div().row().justify_center().flex_none().w(px(16.)).h(px(18.)).children(mark);
        let name = match &self.detail {
            Some(detail) => format!("{}, {detail}", self.title),
            None => self.title.to_string(),
        };
        let texts = div()
            .fill()
            .child(
                div()
                    .truncate()
                    .line_height(px(18.))
                    .text_color(if two { c.text } else { c.text_soft })
                    .child(self.title.clone()),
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
            .min_h(px(31.))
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

/// The foot of the sidebar: what the app says about itself, then its settings at the end.
pub fn side_foot(rows: impl IntoIterator<Item = impl IntoElement>, settings: impl IntoElement, cx: &App) -> Div {
    div()
        .row()
        .flex_none()
        .gap(px(4.))
        .p(px(8.))
        .border_t_1()
        .border_color(cx.colors().line)
        .children(rows)
        .child(div().flex_1())
        .child(settings)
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

/// What a count of the sidebar counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideTone {
    /// What waits for the user.
    Asks,
    /// The agents that work.
    Works,
    Plain,
}
