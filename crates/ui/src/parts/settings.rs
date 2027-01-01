//! The settings: the names of the sections at the left, the rows of the open one at the right.

use super::{Button, Menu, Place, floating, icon, ticket::small_tag, with_menu};
use crate::{Icon, Layout as _, Mark, Meter, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, ScrollHandle, SharedString, TestSupportExt as _, Window,
    accesskit::Role, div, prelude::*, px,
};

const NAV: f32 = 232.;
const COLUMN: f32 = 660.;
const ROW: f32 = 52.;
/// A row of a long list, such as the shortcuts.
const SLIM: f32 = 34.;
const FIELD: f32 = 230.;
const PICK: f32 = 190.;
const CHART: f32 = 44.;
/// The height of the owl of the page About.
const OWL: f32 = 72.;

/// The name of the page, the field that finds a setting and the names of the sections, then the open one.
pub fn settings_page(
    name: impl Into<SharedString>,
    find: impl IntoElement,
    sections: impl IntoIterator<Item = impl IntoElement>,
    open: impl IntoElement,
    cx: &App,
) -> Div {
    let names = div()
        .id("sections")
        .col()
        .flex_none()
        .w(px(NAV))
        .h_full()
        .px(px(12.))
        .py(px(26.))
        .border_r_1()
        .border_color(cx.colors().line)
        .overflow_y_scroll()
        .child(div().type_page().text_color(cx.colors().text_strong).px(px(10.)).pb(px(12.)).child(name.into()))
        .child(div().flex_none().pb(px(12.)).child(find))
        .children(sections);
    div().flex().size_full().child(names).child(div().col().fill().h_full().child(open))
}

/// Sections with the same use, under one name.
pub fn settings_names(
    name: impl Into<SharedString>,
    sections: impl IntoIterator<Item = impl IntoElement>,
    cx: &App,
) -> Div {
    let name =
        div().type_small().px(px(10.)).pt(px(8.)).pb(px(4.)).text_color(cx.colors().text_faint).child(name.into());
    div().col().flex_none().pb(px(4.)).child(name).children(sections)
}

/// What the whole section does, under its title.
pub fn settings_under(text: impl Into<SharedString>, cx: &App) -> AnyElement {
    div().type_row().text_color(cx.colors().text_soft).child(text.into()).into_any_element()
}

/// The groups of the open section, which scroll under its title. The title and the text under it are the first item of
/// the scroll.
pub fn settings_section(
    title: impl Into<SharedString>,
    under: impl IntoIterator<Item = AnyElement>,
    scroll: &ScrollHandle,
    groups: impl IntoIterator<Item = Div>,
    cx: &App,
) -> AnyElement {
    let column = |el: Div| el.flex_none().w_full().max_w(px(COLUMN)).mx_auto();
    let title = div().type_page().text_color(cx.colors().text_strong).child(title.into());
    let title = div().col().gap(px(2.)).child(title).children(under);
    div()
        .id("section")
        .test_support()
        .col()
        .size_full()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .px(px(32.))
        .pt(px(28.))
        .pb(px(60.))
        .child(column(title))
        .children(groups.into_iter().map(column))
        .into_any_element()
}

/// Rows with the same subject. The name of the only group of a section can be empty.
pub fn settings_group(
    name: impl Into<SharedString>,
    rows: impl IntoIterator<Item = impl IntoElement>,
    cx: &App,
) -> Div {
    let name = name.into();
    let title = (!name.is_empty()).then(|| div().type_body().strong().text_color(cx.colors().text_strong).child(name));
    div().col().pt(px(22.)).children(title).children(rows)
}

/// The rows of a section that a search found. The name of the section opens it.
pub fn settings_found(
    id: impl Into<ElementId>,
    section: impl Into<SharedString>,
    open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    rows: impl IntoIterator<Item = impl IntoElement>,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let section = section.into();
    let name = div()
        .id(id)
        .test_support()
        .role(Role::Link)
        .aria_label(section.clone())
        .tab_index(0)
        .row()
        .gap(px(4.))
        .type_body()
        .strong()
        .text_color(c.text_strong)
        .cursor_pointer()
        .hover(move |s| s.text_color(c.text_soft))
        .focus_visible(move |s| s.text_color(c.link))
        .child(section)
        .child(icon(Icon::ChevronRight).size(px(size::ICON_SMALL)).text_color(c.text_faint))
        .on_click(open);
    div().col().pt(px(22.)).child(div().flex().child(name)).children(rows)
}

/// The value of a row that the user only reads.
pub fn setting_value(text: impl Into<SharedString>, cx: &App) -> Div {
    div().type_row().whitespace_nowrap().text_color(cx.colors().text_soft).child(text.into())
}

/// A field at the right of its row.
pub fn setting_field(field: impl IntoElement) -> Div {
    div().w(px(FIELD)).child(field)
}

/// Buttons at the right of their row.
pub fn setting_buttons(buttons: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().row().gap(px(4.)).children(buttons)
}

/// Words that wrap, under the text of their row.
pub fn setting_words(words: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().row().flex_wrap().gap(px(6.)).children(words)
}

/// A search found no setting.
pub fn settings_nothing(text: impl Into<SharedString>, cx: &App) -> Div {
    let text = text.into();
    let said = div().id("settings-nothing").test_support().role(Role::Status).aria_label(text.clone()).child(text);
    div().pt(px(22.)).type_row().text_color(cx.colors().text_soft).child(said)
}

/// A value beside its limit. The bar is full at the limit, and its line is the highest value.
pub fn setting_meter(percent: f32, highest: f32, value: impl Into<SharedString>, cx: &App) -> Div {
    let value = setting_value(value, cx).flex().justify_end().min_w(px(64.));
    div().row().gap(px(8.)).child(Meter::new(percent).width(180.).mark(highest)).child(value)
}

/// The app itself: its owl, its name and its version.
pub fn settings_app(name: impl Into<SharedString>, version: impl Into<SharedString>, cx: &App) -> Div {
    let (name, version) = (name.into(), version.into());
    div()
        .col()
        .items_center()
        .pt(px(34.))
        .pb(px(22.))
        .child(Mark::new(OWL))
        .child(div().type_row().pt(px(22.)).text_color(cx.colors().text_strong).child(name))
        .child(div().type_body().text_color(cx.colors().text_faint).child(version))
}

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Hover = Box<dyn Fn(&bool, &mut Window, &mut App)>;

/// A setting: its name, what it does, and its control at the right. Its children come under them.
#[derive(IntoElement)]
pub struct SettingRow {
    name: SharedString,
    tag: Option<SharedString>,
    detail: SharedString,
    more: SharedString,
    slim: bool,
    id: Option<ElementId>,
    lead: Option<AnyElement>,
    wrong: Option<SharedString>,
    control: Option<AnyElement>,
    below: Vec<AnyElement>,
    click: Option<(ElementId, Click)>,
    hover: Option<Hover>,
}

impl SettingRow {
    /// An empty detail takes no line.
    pub fn new(name: impl Into<SharedString>, detail: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            tag: None,
            detail: detail.into(),
            more: SharedString::default(),
            slim: false,
            id: None,
            lead: None,
            wrong: None,
            control: None,
            below: Vec::new(),
            click: None,
            hover: None,
        }
    }

    /// Other words that a search finds, such as the keys of a shortcut.
    pub fn words(mut self, words: impl Into<SharedString>) -> Self {
        self.more = words.into();
        self
    }

    /// The name of the row, then all that a search reads in it.
    pub fn said(&self) -> [SharedString; 3] {
        [self.name.clone(), self.detail.clone(), self.more.clone()]
    }

    /// A low row, for a long list.
    pub fn slim(mut self) -> Self {
        self.slim = true;
        self
    }

    /// The row says what it is to the screen reader, for a fact that has no control.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// A word in a thin edge after the name.
    pub fn tag(mut self, tag: Option<impl Into<SharedString>>) -> Self {
        self.tag = tag.map(Into::into);
        self
    }

    /// An element before the name, such as the emblem of a workspace.
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    /// Takes the place of the detail.
    pub fn wrong(mut self, text: Option<impl Into<SharedString>>) -> Self {
        self.wrong = text.map(Into::into);
        self
    }

    /// The pointer can also click the text, for a switch.
    pub fn click(
        mut self,
        id: impl Into<ElementId>,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.click = Some((id.into(), Box::new(action)));
        self
    }

    /// The pointer comes on a row with a click, or leaves it.
    pub fn on_hover(mut self, action: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.hover = Some(Box::new(action));
        self
    }
}

impl ParentElement for SettingRow {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.below.extend(elements);
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (detail, color) = match self.wrong {
            Some(wrong) => (wrong, c.signal_text),
            None => (self.detail, c.text_faint),
        };
        let detail = (!detail.is_empty()).then(|| div().type_body().text_color(color).child(detail));
        let text = div()
            .col()
            .fill()
            .child(
                div()
                    .row()
                    .gap(px(9.))
                    .child(div().type_row().min_w_0().text_color(c.text_strong).child(self.name.clone()))
                    .children(self.tag.map(|tag| small_tag(tag, cx))),
            )
            .children(detail);
        let text = match self.lead {
            Some(lead) => div().row().fill().gap(px(12.)).child(div().flex_none().child(lead)).child(text),
            None => text,
        };
        let line = div()
            .row()
            .gap(px(20.))
            .min_h(px(if self.slim { SLIM } else { ROW }))
            .py(px(if self.slim { 4. } else { 6. }))
            .child(text)
            .children(self.control.map(|control| div().flex_none().child(control)));
        let line = match self.click {
            Some((id, action)) => line
                .id(id)
                .cursor_pointer()
                .on_click(move |event, window, cx| action(event, window, cx))
                .when_some(self.hover, |el, hover| el.on_hover(hover))
                .into_any_element(),
            None => line.into_any_element(),
        };
        let below = (!self.below.is_empty()).then(|| div().col().gap(px(8.)).pb(px(12.)).children(self.below));
        let row = div().col().flex_none().border_b_1().border_color(c.line).child(line).children(below);
        match self.id {
            Some(id) => row.id(id).test_support().aria_label(self.name).into_any_element(),
            None => row.into_any_element(),
        }
    }
}

/// A value of a list. The button shows the one that is on, and its menu has them all.
#[derive(IntoElement)]
pub struct Pick {
    id: SharedString,
    now: SharedString,
    menu: Menu,
    quiet: bool,
}

impl Pick {
    /// The items of the menu have the id `<id>-menu` and their place.
    pub fn new(id: impl Into<SharedString>, now: impl Into<SharedString>, fill: impl FnOnce(Menu) -> Menu) -> Self {
        let id = id.into();
        let menu = fill(Menu::new(SharedString::from(format!("{id}-menu"))).width(PICK));
        Self { id, now: now.into(), menu, quiet: false }
    }

    /// Without an edge, beside the title of a page.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }
}

impl RenderOnce for Pick {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = ElementId::from((ElementId::from(self.id.clone()), "opened"));
        let state = window.use_keyed_state(key, cx, |_, _| false);
        let is_open = *state.read(cx);
        let close = {
            let state = state.clone();
            move |_: &mut Window, cx: &mut App| {
                state.update(cx, |is_open, cx| {
                    *is_open = false;
                    cx.notify();
                });
            }
        };
        let toggle = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            state.update(cx, |is_open, cx| {
                *is_open = !*is_open;
                cx.notify();
            });
        };
        let button = Button::new(self.id, self.now);
        let button = if self.quiet { button.quiet() } else { button.light() };
        let button = button.after(Icon::ChevronDown).selected(is_open).on_click(toggle);
        let menu = is_open.then(|| {
            let menu = self.menu.then(close.clone());
            floating(Place::BelowRight, menu, close)
        });
        with_menu(button, menu)
    }
}

/// A word of a list, with the button that removes it.
pub fn setting_chip(text: impl Into<SharedString>, remove: Button, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .row()
        .gap(px(2.))
        .max_w_full()
        .h(px(size::BUTTON_SMALL))
        .pl(px(8.))
        .rounded(px(size::RADIUS))
        .border_1()
        .border_color(c.line_strong)
        .child(div().min_w_0().truncate().type_code().child(text.into()))
        .child(remove.small())
}

/// The memory of the last minutes, one bar for each. A minute that is not known is empty.
pub fn memory_chart(minutes: Vec<Option<u64>>, cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let most = minutes.iter().flatten().copied().max().unwrap_or(1).max(1);
    let last = minutes.len().saturating_sub(1);
    let bars = minutes.into_iter().enumerate().map(move |(at, total)| {
        let height = total.map_or(0., |total| (total as f32 / most as f32 * CHART).max(1.));
        let color = if at == last { c.text_soft } else { c.line_strong };
        div().flex_1().min_w(px(1.)).h(px(height)).rounded_t(px(1.)).bg(color)
    });
    let edge = div().row().justify_between().type_small().text_color(c.text_faint).child("2h ago").child("Now");
    div()
        .id("memory-chart")
        .test_support()
        .aria_label("App memory, last 2 hours")
        .col()
        .gap(px(4.))
        .child(div().row().items_end().gap(px(2.)).h(px(CHART)).children(bars))
        .child(edge)
}
