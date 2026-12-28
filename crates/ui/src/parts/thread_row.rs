//! A thread in the list of the sidebar: its mark, its title, and what it waits for or what it does.

use super::{Avatar, Dot, OnClick, Tone, Waves, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, MouseButton, MouseDownEvent, Pixels, Point, SharedString,
    TestSupportExt as _, Window, div, prelude::*, px,
};
use std::rc::Rc;

/// The hover of a row shows its menu button.
const GROUP: &str = "thread-row";
const FACE: f32 = 16.;
/// The faces after these ones only add noise: the count says how many.
const FACES: usize = 5;
/// The room of the menu button on the right of a row.
const MORE: f32 = 24.;

type OnMenu = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;

/// What the mark at the start of a thread says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadMark {
    /// Something waits for the user.
    Waits,
    Failed,
    /// Claude, or what it launched, works.
    Works,
    Quiet,
}

#[derive(IntoElement)]
pub struct ThreadRow {
    id: ElementId,
    name: Option<SharedString>,
    title: SharedString,
    mark: ThreadMark,
    detail: Option<(SharedString, bool)>,
    faces: Vec<SharedString>,
    end: Option<SharedString>,
    selected: bool,
    on_click: Option<OnClick>,
    on_menu: Option<OnMenu>,
}

impl ThreadRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: None,
            title: title.into(),
            mark: ThreadMark::Quiet,
            detail: None,
            faces: Vec::new(),
            end: None,
            selected: false,
            on_click: None,
            on_menu: None,
        }
    }

    /// What a screen reader says.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn mark(mut self, mark: ThreadMark) -> Self {
        self.mark = mark;
        self
    }

    /// A second line. An `urgent` one is in the color of what waits for the user.
    pub fn detail(mut self, detail: impl Into<SharedString>, urgent: bool) -> Self {
        self.detail = Some((detail.into(), urgent));
        self
    }

    /// The names of the agents that work, as faces before the second line.
    pub fn faces(mut self, names: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.faces = names.into_iter().map(Into::into).collect();
        self
    }

    /// A short text on the right: a time or a pull request.
    pub fn end(mut self, end: impl Into<SharedString>) -> Self {
        self.end = Some(end.into());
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

    /// The menu of the thread, at the point of the click.
    pub fn on_menu(mut self, action: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_menu = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for ThreadRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let two_lines = self.detail.is_some();
        let behind = if self.selected { c.active } else { c.window };
        let mark: AnyElement = match self.mark {
            ThreadMark::Waits => Dot::new(Tone::Signal).into_any_element(),
            ThreadMark::Failed => Dot::new(Tone::Bad).into_any_element(),
            ThreadMark::Works => Waves::new().size(size::ICON_SMALL).into_any_element(),
            ThreadMark::Quiet => div().into_any_element(),
        };
        let top = match self.mark {
            ThreadMark::Works => 3.,
            _ => 6.5,
        };
        let start =
            div().w(px(size::ICON_SMALL)).flex_none().flex().justify_center().when(two_lines, |el| el.pt(px(top)));
        let shade = if self.selected || two_lines { c.text } else { c.text_soft };
        let title = div().truncate().text_color(shade).child(self.title);
        let end = self.end.map(|end| div().flex_none().type_small().text_color(c.text_faint).child(end));
        let body = match self.detail {
            Some((detail, urgent)) => {
                let faces = (!self.faces.is_empty()).then(|| {
                    let face = |name: SharedString| {
                        div()
                            .ml(px(-4.))
                            .rounded_full()
                            .border_1()
                            .border_color(behind)
                            .child(Avatar::new(name).size(FACE))
                    };
                    div().row().flex_none().pl(px(4.)).children(self.faces.into_iter().take(FACES).map(face))
                });
                let said = div().fill().truncate().text_color(if urgent { c.signal_text } else { c.text_soft });
                let line = div().row().gap(px(6.)).type_small().children(faces).child(said.child(detail)).children(end);
                div().col().fill().min_w_0().gap(px(2.)).child(title.pr(px(MORE))).child(line)
            }
            None => {
                let end = end.map(|end| end.group_hover(GROUP, |s| s.invisible()));
                div().row().fill().min_w_0().gap(px(8.)).child(title.fill()).children(end)
            }
        };
        let more = self.on_menu.map(|open| {
            div()
                .id("thread-more")
                .absolute()
                .right(px(4.))
                .top(px(if two_lines { 4. } else { 2. }))
                .size(px(MORE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(size::RADIUS))
                .text_color(c.text_soft)
                .role(gpui_kit::accesskit::Role::Button)
                .aria_label("Thread actions")
                .hover(move |s| s.bg(c.line_strong))
                .invisible()
                .group_hover(GROUP, |s| s.visible())
                .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    open(event.position, window, cx);
                })
                .child(icon(Icon::More))
        });
        div()
            .id(self.id)
            .test_support()
            .group(GROUP)
            .relative()
            .role(gpui_kit::accesskit::Role::ListItem)
            .when_some(self.name, |el, name| el.aria_label(name))
            .aria_selected(self.selected)
            .row()
            .gap(px(8.))
            .w_full()
            .px(px(8.))
            .when_else(two_lines, |el| el.items_start().py(px(6.)), |el| el.h(px(size::NAV_ROW)))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line.opacity(0.))
            .when(self.selected, |el| el.bg(c.active))
            .child(start.child(mark))
            .child(body)
            .children(more)
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer()
                    .tab_index(0)
                    .focus_visible(move |s| s.border_color(c.link))
                    .when(!self.selected, |el| el.hover(move |s| s.bg(c.hover)))
                    .on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}
