//! The teams and their sprints: the bar of a sprint, one square for each of its tickets, the titles of its groups, and
//! the choice of a team and of a status.

use super::{Button, Dot, Menu, On, OnClick, Place, Segmented, board::BigTitle, floating, icon, tip, with_menu};
use crate::{
    Icon, Layout as _, Tokens as _, Type as _,
    pixel::{Points, owl::Calm},
    size,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, FocusHandle, Hsla, SharedString, TestSupportExt as _, Window,
    accesskit::Role, div, prelude::*, px,
};
use std::rc::Rc;

/// The place of a square and the square in it. The place takes the click, so it leaves no gap between two squares.
const CELL: f32 = 12.;
const SQUARE: f32 = 9.;
/// What does not match the filter stays in the row of squares, almost gone.
const AWAY: f32 = 0.22;

/// A menu that is open or not, and what had the keyboard before it.
#[derive(Default)]
struct Opened {
    is_open: bool,
    before: Option<FocusHandle>,
}

/// A part that opens its menu and closes it alone. `part` gets if the menu is open, and what a click on it does.
pub(super) fn drop_menu<E: IntoElement>(
    id: &SharedString,
    menu: Menu,
    place: Place,
    part: impl FnOnce(bool, OnClick) -> E,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let key = ElementId::from((ElementId::from(id.clone()), "opened"));
    let state = window.use_keyed_state(key, cx, |_, _| Opened::default());
    let is_open = state.read(cx).is_open;
    let close = {
        let state = state.clone();
        move |window: &mut Window, cx: &mut App| {
            let (state, keyboard) = (state.clone(), window.focused(cx));
            // An action of the choice starts from the menu, so the menu leaves after it.
            window.defer(cx, move |window, cx| {
                let before = state.update(cx, |state, cx| {
                    cx.notify();
                    std::mem::take(state).before
                });
                if let Some(before) = before.filter(|_| window.focused(cx) == keyboard) {
                    before.focus(window, cx);
                }
            });
        }
    };
    let toggle = Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        cx.stop_propagation();
        let before = window.focused(cx);
        state.update(cx, |state, cx| {
            *state = Opened { is_open: !state.is_open, before };
            cx.notify();
        });
    });
    let menu = is_open.then(|| floating(place, menu.then(close.clone()), close));
    with_menu(part(is_open, toggle), menu)
}

/// The head of a page of lists with tabs: its title, the tabs, what adds one, and the search. Without room, the search
/// goes under the tabs.
pub fn tabs_head(
    title: impl Into<SharedString>,
    tabs: Segmented,
    after: impl IntoIterator<Item = AnyElement>,
    search: impl IntoElement,
) -> Div {
    let tabs = div()
        .row()
        .min_w_0()
        .gap(px(6.))
        .child(tabs.wraps().keeps_keyboard())
        .children(after.into_iter().map(|one| div().flex_none().child(one)));
    div()
        .relative()
        .row()
        .flex_wrap()
        .justify_between()
        .gap_x(px(20.))
        .gap_y(px(12.))
        .min_h(px(34.))
        .px(px(12.))
        .child(div().row().min_w_0().gap(px(20.)).child(BigTitle(title.into())).child(tabs))
        .child(div().flex_1().flex_basis(px(160.)).max_w(px(320.)).child(search))
}

/// The tabs that have no room, behind their count.
#[derive(IntoElement)]
pub struct MoreTabs {
    id: SharedString,
    tabs: Vec<(SharedString, usize, OnClick)>,
}

impl MoreTabs {
    /// The items of the menu have the id `<id>-menu` and their place.
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self { id: id.into(), tabs: Vec::new() }
    }

    pub fn tab(
        mut self,
        name: impl Into<SharedString>,
        count: usize,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.tabs.push((name.into(), count, Rc::new(on_click)));
        self
    }
}

impl RenderOnce for MoreTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let button = Button::new(self.id.clone(), format!("{} more", self.tabs.len())).quiet();
        let button = button.after(Icon::ChevronDown).keeps_keyboard();
        let faint = cx.colors().text_faint;
        let menu = Menu::new(SharedString::from(format!("{}-menu", self.id))).width(280.);
        let menu = self.tabs.into_iter().fold(menu, |menu, (name, count, open)| {
            let menu = menu.item(name, move |event, window, cx| open(event, window, cx));
            menu.end(div().text_color(faint).child(count.to_string()))
        });
        let part = |is_open, toggle: OnClick| {
            button.selected(is_open).on_click(move |event, window, cx| toggle(event, window, cx))
        };
        drop_menu(&self.id, menu, Place::Below, part, window, cx)
    }
}

/// The line of a sprint: its name, its dates, then a quieter note. A child goes to the right end.
pub fn sprint_bar(
    name: impl IntoElement,
    dates: impl Into<SharedString>,
    note: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    div()
        .row()
        .flex_wrap()
        .gap_x(px(12.))
        .gap_y(px(8.))
        .px(px(12.))
        .pt(px(18.))
        .child(name)
        .child(div().flex_none().text_color(c.text_soft).child(dates.into()))
        .child(div().flex_none().text_color(c.text_faint).child(note.into()))
        .child(div().flex_1())
}

/// The name of the open sprint. With other sprints, a click opens their menu.
#[derive(IntoElement)]
pub struct SprintName {
    id: SharedString,
    name: SharedString,
    menu: Option<Menu>,
}

impl SprintName {
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self { id: id.into(), name: name.into(), menu: None }
    }

    /// The items of the menu have the id `<id>-menu` and their place.
    pub fn menu(mut self, fill: impl FnOnce(Menu) -> Menu) -> Self {
        self.menu = Some(fill(Menu::new(SharedString::from(format!("{}-menu", self.id))).width(280.)));
        self
    }
}

impl RenderOnce for SprintName {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(menu) = self.menu else {
            let strong = cx.colors().text_strong;
            return div().row().min_h(px(size::BUTTON_TEXT)).strong().text_color(strong).child(self.name);
        };
        let button = Button::new(self.id.clone(), self.name).light().after(Icon::ChevronDown).keeps_keyboard();
        let part = |is_open, toggle: OnClick| {
            button.selected(is_open).on_click(move |event, window, cx| toggle(event, window, cx))
        };
        drop_menu(&self.id, menu, Place::Below, part, window, cx)
    }
}

/// One ticket of a sprint.
pub struct SprintSquare {
    /// Its key and its title.
    pub name: SharedString,
    pub color: Hsla,
    /// The filter leaves it out.
    pub away: bool,
}

/// One square for each ticket of a sprint, then what they are in words. A click on a square opens its ticket.
#[derive(IntoElement)]
pub struct SprintSquares {
    id: SharedString,
    squares: Vec<SprintSquare>,
    says: SharedString,
    on_pick: Option<On<usize>>,
}

impl SprintSquares {
    pub fn new(id: impl Into<SharedString>, says: impl Into<SharedString>) -> Self {
        Self { id: id.into(), squares: Vec::new(), says: says.into(), on_pick: None }
    }

    pub fn squares(mut self, squares: impl IntoIterator<Item = SprintSquare>) -> Self {
        self.squares.extend(squares);
        self
    }

    pub fn on_pick(mut self, action: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for SprintSquares {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (id, on_pick) = (self.id, self.on_pick);
        // The list under the squares has the same tickets for the keyboard, so a square takes no tab stop.
        let squares = self.squares.into_iter().enumerate().map(|(index, square)| {
            let action = on_pick.clone();
            div()
                .id(ElementId::NamedInteger(id.clone(), index as u64))
                .test_support()
                .role(Role::Button)
                .aria_label(square.name.clone())
                .flex_none()
                .size(px(CELL))
                .pt(px(1.))
                .cursor_pointer()
                .hover(|s| s.opacity(0.6))
                .tooltip(tip(square.name))
                .child(div().size(px(SQUARE)).rounded(px(1.)).bg(square.color).when(square.away, |el| el.opacity(AWAY)))
                .when_some(action, |el, action| el.on_click(move |_, window, cx| action(index, window, cx)))
        });
        let squares = squares.collect::<Vec<_>>();
        div()
            .row()
            .flex_wrap()
            .gap_x(px(12.))
            .gap_y(px(4.))
            .px(px(12.))
            .pt(px(14.))
            .child(div().flex().flex_wrap().min_w_0().children(squares))
            .child(div().type_small().flex_none().text_color(c.text_faint).child(self.says))
    }
}

/// The title of a group of tickets: its name, its count, a note, and what the user can open at the right end.
pub fn ticket_group(
    name: impl Into<SharedString>,
    count: usize,
    note: impl Into<SharedString>,
    end: Option<impl IntoElement>,
    cx: &App,
) -> Div {
    let c = cx.colors();
    div()
        .row()
        .gap(px(8.))
        .px(px(12.))
        .pt(px(22.))
        .pb(px(6.))
        .child(div().min_w_0().truncate().strong().text_color(c.text_strong).child(name.into()))
        .child(div().flex_none().text_color(c.text_faint).child(count.to_string()))
        .child(div().flex_none().ml(px(4.)).text_color(c.text_faint).child(note.into()))
        .child(div().flex_1())
        .children(end.map(|end| div().flex_none().text_color(c.text_soft).child(end)))
}

/// The title of a group whose rows show after a click.
pub fn group_fold(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    count: usize,
    open: bool,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let (c, name) = (*cx.colors(), name.into());
    let title = div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(SharedString::from(format!("{name} {count}")))
        .aria_expanded(open)
        .tab_index(0)
        .row()
        .gap(px(8.))
        .h(px(size::BUTTON))
        .px(px(8.))
        .rounded(px(size::RADIUS))
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover))
        .focus_visible(move |s| s.bg(c.hover))
        .child(
            icon(if open { Icon::ChevronDown } else { Icon::ChevronRight })
                .size(px(size::ICON_SMALL))
                .text_color(c.text_soft),
        )
        .child(div().strong().text_color(c.text_strong).child(name))
        .child(div().text_color(c.text_faint).child(count.to_string()))
        .on_click(toggle);
    div().flex().px(px(4.)).pt(px(18.)).pb(px(2.)).child(title)
}

/// Why a list of tickets is empty, under the owl. Its children are the ways out.
pub fn calm_none(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
) -> Calmly {
    Calmly { id: id.into(), title: title.into(), detail: detail.into(), actions: Vec::new() }
}

#[derive(IntoElement)]
pub struct Calmly {
    id: SharedString,
    title: SharedString,
    detail: SharedString,
    actions: Vec<AnyElement>,
}

impl ParentElement for Calmly {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for Calmly {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let name = SharedString::from(format!("{} {}", self.title, self.detail));
        div()
            .id(self.id)
            .test_support()
            .role(Role::Status)
            .aria_label(name)
            .col()
            .items_center()
            .gap(px(4.))
            .pt(px(24.))
            .px(px(32.))
            .text_center()
            .child(Points::<Calm>::new("owl", ()))
            .child(div().type_title().mt(px(14.)).text_color(c.text_strong).child(self.title))
            .when(!self.detail.is_empty(), |el| {
                el.child(div().max_w(px(380.)).text_color(c.text_faint).child(self.detail))
            })
            .when(!self.actions.is_empty(), |el| el.child(div().row().gap(px(8.)).mt(px(12.)).children(self.actions)))
    }
}

/// One team of the menu that finds a team to follow.
#[derive(IntoElement)]
pub struct TeamPick {
    id: ElementId,
    name: SharedString,
    place: SharedString,
    selected: bool,
    on_click: Option<OnClick>,
}

impl TeamPick {
    /// `place` says where the team is, or what it does not have.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, place: impl Into<SharedString>) -> Self {
        Self { id: id.into(), name: name.into(), place: place.into(), selected: false, on_click: None }
    }

    /// The arrows are on it.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for TeamPick {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        div()
            .id(self.id)
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(SharedString::from(format!("{}, {}", self.name, self.place)))
            .aria_selected(self.selected)
            .tab_index(0)
            .row()
            .gap(px(10.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .when(self.selected, |el| el.bg(c.hover))
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .child(div().fill().truncate().child(self.name))
            .child(div().type_small().max_w(px(90.)).truncate().text_color(c.text_faint).child(self.place))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// The last line of a menu, such as the way to its settings.
pub fn menu_end(line: impl IntoElement, cx: &App) -> Div {
    div().mt(px(4.)).pt(px(4.)).border_t_1().border_color(cx.colors().line).child(line)
}

/// A status that the user turns on or off.
#[derive(IntoElement)]
pub struct StatusChip {
    id: ElementId,
    name: SharedString,
    hue: Hsla,
    on: bool,
    on_click: Option<OnClick>,
}

impl StatusChip {
    /// `hue` is the color of the stage of the status.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, hue: Hsla, on: bool) -> Self {
        Self { id: id.into(), name: name.into(), hue, on, on_click: None }
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for StatusChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let on = self.on;
        div()
            .id(self.id)
            .test_support()
            .role(Role::CheckBox)
            .aria_label(self.name.clone())
            .aria_toggled(on.into())
            .tab_index(0)
            .row()
            .max_w_full()
            .h(px(size::BUTTON_SMALL))
            .gap(px(7.))
            .px(px(9.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line_strong)
            .text_color(if on { c.text_strong } else { c.text_soft })
            .when(on, |el| el.bg(c.active))
            .cursor_pointer()
            .hover(move |s| s.text_color(c.text_strong).border_color(c.text_faint))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .child(Dot::hue(self.hue))
            .child(div().min_w_0().truncate().child(self.name))
            .child(icon(if on { Icon::Check } else { Icon::Plus }).size(px(12.)))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}
