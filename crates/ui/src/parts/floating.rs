use super::{OnClick, icon, key_hint};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    Anchor, Anchored, AnyElement, AnyView, App, ClickEvent, Div, ElementId, Entity, FocusHandle, KeyDownEvent,
    MouseButton, Pixels, Point, Render, ScrollHandle, SharedString, TestSupportExt as _, Window, actions, anchored,
    deferred, div, prelude::*, px, relative,
};
use std::rc::Rc;

actions!(
    go,
    [
        /// Closes what is open above the page. The innermost part that has the keyboard does it.
        Close
    ]
);

type OnClose = Rc<dyn Fn(&mut Window, &mut App)>;

/// What an item inside another one is farther from the side.
const INSIDE: f32 = 14.;
/// A longer menu scrolls.
const MENU_HEIGHT: f32 = 480.;

/// Where a menu opens from its button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Below,
    /// Below a button as wide as its bar. The menu keeps the space of the bar at its left.
    BelowInset,
    BelowRight,
    Above,
    AboveRight,
}

/// A button and the menu that it opens, which floats from it.
pub fn with_menu(button: impl IntoElement, menu: Option<impl IntoElement>) -> Div {
    div().relative().child(button).children(menu)
}

/// Where a window stands over the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stand {
    /// In the middle, at this part of the height. The page darkens.
    Middle(f32),
    /// Under the limits of the top bar.
    UnderLimits,
    /// Along the right side, from the top to the bottom.
    Side,
    /// In place of the whole page.
    Whole,
}

/// Draws a window over the page. A click outside closes it.
pub fn over_page(
    stand: Stand,
    view: impl IntoElement,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let at = div().absolute();
    let at = match stand {
        Stand::Middle(top) => at.left_0().right_0().top(relative(top)).flex().justify_center(),
        Stand::UnderLimits => at.left(px(72.)).top(px(size::TOP_BAR - 2.)),
        Stand::Side => at.right(px(12.)).top(px(size::TOP_BAR + 10.)).bottom(px(12.)),
        Stand::Whole => at.top_0().left_0().size_full(),
    };
    let view = div()
        .occlude()
        .max_h_full()
        .when(stand == Stand::Side, |el| el.h_full())
        .when(stand == Stand::Whole, |el| el.size_full())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(view);
    let page = div()
        .id("overlay")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .when(matches!(stand, Stand::Middle(_)), |el| el.bg(cx.colors().veil()))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            on_close(window, cx);
            cx.stop_propagation();
        })
        .child(at.child(view));
    deferred(page).with_priority(1).into_any_element()
}

/// Shows an element over the window, against its parent. The parent needs a `relative` position.
///
/// A click outside only closes it. If the click also reached the button below, that button opened the
/// menu again.
pub fn floating(
    place: Place,
    element: impl IntoElement,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let anchor = match place {
        Place::Below | Place::BelowInset => Anchor::TopLeft,
        Place::BelowRight => Anchor::TopRight,
        Place::Above => Anchor::BottomLeft,
        Place::AboveRight => Anchor::BottomRight,
    };
    let body = div()
        .when_else(matches!(place, Place::Above | Place::AboveRight), |el| el.pb(px(4.)), |el| el.pt(px(4.)))
        .child(element);
    let at = div().absolute();
    let at = match place {
        Place::Below => at.left_0().bottom_0(),
        Place::BelowInset => at.left(px(8.)).bottom_0(),
        Place::BelowRight => at.right_0().bottom_0(),
        Place::Above => at.left_0().top_0(),
        Place::AboveRight => at.right_0().top_0(),
    };
    at.child(layer(anchored().anchor(anchor), body, on_close))
}

/// Shows an element at a point of the window, for example the menu of a right click.
pub fn floating_at(
    point: Point<Pixels>,
    element: impl IntoElement,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div().absolute().child(layer(anchored().position(point), div().child(element), on_close))
}

fn layer(at: Anchored, body: Div, on_close: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    let close = Rc::new(on_close);
    let (left, right, key) = (close.clone(), close.clone(), close);
    let shield = anchored().position(Point::default()).child(
        div()
            .occlude()
            .size(px(8192.))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                left(window, cx);
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                right(window, cx);
                cx.stop_propagation();
            }),
    );
    let body = body
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_action(move |_: &Close, window, cx| key(window, cx));
    div()
        .child(deferred(shield).with_priority(2))
        .child(deferred(at.snap_to_window_with_margin(px(8.)).child(body)).with_priority(3))
}

struct Tip {
    text: SharedString,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        div().pt(px(6.)).pl(px(6.)).child(
            div()
                .type_body()
                .type_small()
                .px(px(8.))
                .py(px(4.))
                .max_w(px(320.))
                .rounded(px(size::RADIUS))
                .bg(cx.colors().inverse)
                .text_color(cx.colors().on_inverse)
                .child(self.text.clone()),
        )
    }
}

/// The text that shows when the pointer stays on an element.
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip { text: text.clone() }).into()
}

struct Item {
    icon: Option<Icon>,
    lead: Option<AnyElement>,
    label: SharedString,
    detail: Option<SharedString>,
    key: Option<SharedString>,
    end: Option<AnyElement>,
    depth: u8,
    checked: bool,
    is_here: bool,
    is_apart: bool,
    is_disabled: bool,
    on_click: OnClick,
}

/// What a menu keeps while it is open.
struct Held {
    is_new: bool,
    /// Has the keyboard, if the owner of the menu gives no handle of its own.
    own: FocusHandle,
    items: Vec<FocusHandle>,
    /// What had the keyboard before a menu without an owner took it.
    before: Option<FocusHandle>,
    /// The item that a key chose. It gets the keyboard again if the menu stays open.
    chosen: Option<usize>,
}

impl Held {
    fn has_keyboard(&self, window: &Window) -> bool {
        self.own.is_focused(window) || self.items.iter().any(|item| item.is_focused(window))
    }
}

/// A list of actions or of choices. It takes the keyboard when it opens: the arrows move, Enter chooses, Escape closes.
#[derive(IntoElement)]
pub struct Menu {
    id: SharedString,
    width: f32,
    title: Option<SharedString>,
    items: Vec<Item>,
    footer: Option<AnyElement>,
    keyboard: Option<FocusHandle>,
    then: Option<OnClose>,
}

impl Menu {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self { id: id.into(), width: 220., title: None, items: Vec::new(), footer: None, keyboard: None, then: None }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn item(
        mut self,
        label: impl Into<SharedString>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.items.push(Item {
            icon: None,
            lead: None,
            label: label.into(),
            detail: None,
            key: None,
            end: None,
            depth: 0,
            checked: false,
            is_apart: false,
            is_here: false,
            is_disabled: false,
            on_click: Rc::new(on_click),
        });
        self
    }

    fn last(mut self, change: impl FnOnce(&mut Item)) -> Self {
        if let Some(item) = self.items.last_mut() {
            change(item);
        }
        self
    }

    /// The icon of the last item.
    pub fn icon(self, icon: Icon) -> Self {
        self.last(|item| item.icon = Some(icon))
    }

    /// An element before the label of the last item, in place of its icon.
    pub fn lead(self, lead: impl IntoElement) -> Self {
        self.last(|item| item.lead = Some(lead.into_any_element()))
    }

    pub fn detail(self, detail: impl Into<SharedString>) -> Self {
        self.last(|item| item.detail = Some(detail.into()))
    }

    pub fn key(self, key: impl Into<SharedString>) -> Self {
        self.last(|item| item.key = Some(key.into()))
    }

    /// The last item is inside the one above it, at this depth.
    pub fn inside(self, depth: u8) -> Self {
        self.last(|item| item.depth = depth)
    }

    /// An element at the right of the last item, such as a size.
    pub fn end(self, end: impl IntoElement) -> Self {
        self.last(|item| item.end = Some(end.into_any_element()))
    }

    pub fn checked(self, checked: bool) -> Self {
        self.last(|item| item.checked = checked)
    }

    /// The user is on the last item, so it has its check and a background.
    pub fn here(self, is_here: bool) -> Self {
        self.last(|item| (item.checked, item.is_here) = (is_here, is_here))
    }

    /// The last item shows and does nothing. Its detail says why.
    pub fn disabled(self, disabled: bool) -> Self {
        self.last(|item| item.is_disabled = disabled)
    }

    /// The last item starts a group.
    pub fn apart(self) -> Self {
        self.last(|item| item.is_apart = true)
    }

    /// Runs after each choice, for example to close the menu.
    pub fn then(mut self, then: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.then = Some(Rc::new(then));
        self
    }

    /// The owner gives the keyboard to `focus` when the menu opens, and it gives the keyboard back.
    pub fn keyboard(mut self, focus: &FocusHandle) -> Self {
        self.keyboard = Some(focus.clone());
        self
    }

    /// The menu takes the keyboard when it opens. The first item gets it if a key opened the menu.
    fn hold(&self, window: &mut Window, cx: &mut App) -> Entity<Held> {
        let held = window.use_keyed_state(self.id.clone(), cx, |_, cx| Held {
            is_new: true,
            own: cx.focus_handle().tab_stop(false),
            items: Vec::new(),
            before: None,
            chosen: None,
        });
        let next = held.update(cx, |held, cx| {
            held.items.resize_with(self.items.len(), || cx.focus_handle());
            if !std::mem::take(&mut held.is_new) {
                let is_back = held.before.as_ref().is_some_and(|before| before.is_focused(window));
                return held.chosen.take().filter(|_| is_back).and_then(|item| held.items.get(item).cloned());
            }
            let first = held.items.first().filter(|_| window.last_input_was_keyboard()).cloned();
            match &self.keyboard {
                Some(focus) => first.filter(|_| focus.is_focused(window)),
                None => {
                    held.before = window.focused(cx);
                    Some(first.unwrap_or_else(|| held.own.clone()))
                }
            }
        });
        if let Some(next) = next {
            window.defer(cx, move |window, cx| next.focus(window, cx));
        }
        held
    }

    pub fn footer(mut self, element: impl IntoElement) -> Self {
        self.footer = Some(element.into_any_element());
        self
    }
}

impl RenderOnce for Menu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let has_check = self.items.iter().any(|item| item.checked);
        let held = self.hold(window, cx);
        let handles = held.read(cx).items.clone();
        let focus = self.keyboard.unwrap_or_else(|| held.read(cx).own.clone());
        let scroll = window
            .use_keyed_state(ElementId::from((ElementId::from(self.id.clone()), "scroll")), cx, |_, _| {
                ScrollHandle::new()
            })
            .read(cx)
            .clone();
        let before = usize::from(self.title.is_some());
        let list = div()
            .id(ElementId::from((ElementId::from(self.id.clone()), "list")))
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .col()
            .children(self.title.map(|title| {
                let title = div().type_small().text_color(c.text_faint).child(title);
                title.flex_none().px(px(8.)).pt(px(4.)).pb(px(2.))
            }));
        // The footer stays in reach under a long list.
        div()
            .id(self.id.clone())
            .track_focus(&focus)
            .on_key_down({
                let (handles, scroll) = (handles.clone(), scroll.clone());
                move |event, window, cx| {
                    if let Some(item) = move_in(&handles, event, window, cx) {
                        scroll.scroll_to_item(before + item);
                    }
                }
            })
            .on_action({
                let held = held.clone();
                move |_: &Close, window, cx| {
                    give_back(&held, None, window, cx);
                    cx.propagate();
                }
            })
            .max_h((window.viewport_size().height * 0.7).min(px(MENU_HEIGHT)))
            .floating(cx)
            .type_body()
            .text_color(c.text)
            .col()
            .w(px(self.width))
            .p(px(4.))
            .role(gpui_kit::accesskit::Role::Menu)
            .child(list.children(self.items.into_iter().enumerate().map(|(index, item)| {
                let off = item.is_disabled;
                let row = div()
                    .id(ElementId::NamedInteger(self.id.clone(), index as u64))
                    .test_support()
                    .when_some(handles.get(index), |el, focus| el.track_focus(focus))
                    .role(gpui_kit::accesskit::Role::MenuItem)
                    .aria_label(item.label.clone())
                    .tab_index(0)
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .pl(px(8. + INSIDE * f32::from(item.depth)))
                    .pr(px(8.))
                    .py(px(5.))
                    .rounded(px(size::RADIUS))
                    .when(item.is_here, |el| el.bg(c.active))
                    .when_else(
                        off,
                        |el| el.text_color(c.text_faint),
                        |el| el.cursor_pointer().hover(move |s| s.bg(c.hover)),
                    )
                    .focus_visible(move |s| s.bg(c.hover))
                    .children(item.lead)
                    .children(item.icon.map(|i| icon(i).mt(px(2.)).text_color(c.text_faint)))
                    .child(
                        div()
                            .col()
                            .fill()
                            .child(div().truncate().child(item.label))
                            .children(item.detail.map(|d| div().type_small().text_color(c.text_faint).child(d))),
                    )
                    .children(item.end.map(|end| div().flex_none().pt(px(2.)).child(end)))
                    .children(item.key.map(|key| div().pt(px(2.)).child(key_hint(key, cx))))
                    .when(has_check, |el| {
                        el.child(
                            div().size(px(size::ICON)).mt(px(2.)).when(item.checked, |el| el.child(icon(Icon::Check))),
                        )
                    })
                    .when(!off, |el| {
                        let (then, held) = (self.then.clone(), held.clone());
                        el.on_click(move |event, window, cx| {
                            (item.on_click)(event, window, cx);
                            if let Some(then) = &then {
                                then(window, cx);
                            }
                            if matches!(event, ClickEvent::Keyboard(_)) {
                                give_back(&held, Some(index), window, cx);
                            }
                        })
                    });
                let line = div().flex_none().child(row);
                line.when(item.is_apart, |el| el.mt(px(4.)).pt(px(4.)).border_t_1().border_color(c.line))
            })))
            .children(
                self.footer.map(|f| div().flex_none().mt(px(4.)).pt(px(4.)).border_t_1().border_color(c.line).child(f)),
            )
    }
}

/// What had the keyboard before the menu gets it again, except if the choice moved it.
fn give_back(held: &Entity<Held>, chosen: Option<usize>, window: &mut Window, cx: &mut App) {
    let before = held.update(cx, |held, _| {
        held.chosen = chosen;
        held.before.clone().filter(|_| held.has_keyboard(window))
    });
    if let Some(before) = before {
        before.focus(window, cx);
    }
}

/// Moves the keyboard to another item and gives its place.
fn move_in(items: &[FocusHandle], event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> Option<usize> {
    let last = items.len().checked_sub(1)?;
    let at = items.iter().position(|item| item.is_focused(window));
    let next = match event.keystroke.key.as_str() {
        "down" => at.map_or(0, |at| if at == last { 0 } else { at + 1 }),
        "up" => at.map_or(last, |at| at.checked_sub(1).unwrap_or(last)),
        "home" => 0,
        "end" => last,
        _ => return None,
    };
    items[next].focus(window, cx);
    window.prevent_default();
    cx.stop_propagation();
    Some(next)
}
