use super::{Button, Chip, On, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, Div, ElementId, FocusHandle, ScrollHandle, SharedString, Stateful, TestSupportExt as _, Window,
    div, prelude::*, px,
};

/// Between the sections of a page of the panel.
const SECTIONS: f32 = 24.;

/// A page of the panel that scrolls, with the focus of its view. Its column keeps the width of reading.
pub fn lens_page(id: impl Into<ElementId>, focus: &FocusHandle, content: impl IntoElement) -> impl IntoElement {
    scrolled(id, focus, column(size::READING).child(content)).test_support()
}

/// A page of the panel that scrolls, in a view that keeps its focus on a box around the page.
pub fn lens_scroll(id: impl Into<ElementId>, content: impl IntoElement) -> impl IntoElement {
    div().id(id).test_support().size_full().overflow_y_scroll().child(column(size::READING).child(content))
}

fn scrolled(id: impl Into<ElementId>, focus: &FocusHandle, content: impl IntoElement) -> Stateful<Div> {
    div().id(id).track_focus(focus).size_full().overflow_y_scroll().child(content)
}

fn column(width: f32) -> Div {
    centered(width).col().gap(px(SECTIONS)).pt(px(20.)).pb(px(48.))
}

/// Takes the whole panel up to `width`, then stays in its middle.
fn centered(width: f32) -> Div {
    div().w_full().max_w(px(width + 2. * size::PAGE_MARGIN)).mx_auto().px(px(size::PAGE_MARGIN))
}

/// The top of a page of the panel: its title, then the lines under it.
pub fn lens_title(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    lines: impl IntoIterator<Item = impl IntoElement>,
) -> Div {
    div().col().gap(px(6.)).child(div().id(id).test_support().type_title().child(title.into())).children(lines)
}

/// A page of the panel with a part that stays at the bottom, such as a box to write in. It holds a table, so its column
/// is as wide as a page of the app.
pub fn lens_page_with(
    id: impl Into<ElementId>,
    (focus, scroll): (&FocusHandle, &ScrollHandle),
    content: impl IntoElement,
    foot: impl IntoElement,
    cx: &App,
) -> impl IntoElement {
    let bottom = div().flex_none().pt(px(10.)).pb(px(14.)).border_t_1().border_color(cx.colors().line);
    let page = div()
        .flex_1()
        .min_h_0()
        .child(scrolled(id, focus, column(size::PAGE).child(content)).track_scroll(scroll).test_support());
    div().col().size_full().child(page).child(bottom.child(centered(size::PAGE).child(foot)))
}

/// The sections of a page of the panel, one under the other.
pub fn lens_sections() -> Div {
    div().col().gap(px(SECTIONS))
}

/// A section of a page of the panel: its small title, then what the caller puts under it.
pub fn lens_section(title: impl Into<SharedString>, cx: &App) -> Div {
    lens_section_with(title, "", cx)
}

/// A section with something at the end of its title, such as filters.
pub fn lens_section_with(title: impl Into<SharedString>, end: impl IntoElement, cx: &App) -> Div {
    div().col().gap(px(6.)).child(super::section_title(title, end, cx))
}

/// The subjects of a thread in the top bar, then the button that adds one with its menu.
#[derive(IntoElement)]
pub struct ChipBand {
    chips: Vec<Chip>,
    add: Option<(Button, Option<AnyElement>)>,
}

impl ChipBand {
    pub fn new(chips: Vec<Chip>) -> Self {
        Self { chips, add: None }
    }

    /// The button that adds a subject, and its menu while it is open.
    pub fn add(mut self, button: Button, menu: Option<AnyElement>) -> Self {
        self.add = Some((button, menu));
        self
    }
}

impl RenderOnce for ChipBand {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .row()
            .min_w_0()
            .overflow_hidden()
            .ml(px(4.))
            .gap(px(4.))
            .children(self.chips)
            .children(self.add.map(|(button, menu)| div().relative().flex_none().child(button).children(menu)))
    }
}

/// The header of the panel: back and forward, what the panel shows, its actions, then the buttons of the panel itself.
#[derive(IntoElement)]
pub struct LensHead {
    back: Button,
    forward: Button,
    icon: Icon,
    label: SharedString,
    detail: Option<SharedString>,
    actions: Vec<AnyElement>,
    end: Vec<Button>,
}

impl LensHead {
    pub fn new(back: Button, forward: Button, icon: Icon, label: impl Into<SharedString>) -> Self {
        Self { back, forward, icon, label: label.into(), detail: None, actions: Vec::new(), end: Vec::new() }
    }

    /// A second name after the label, such as the title of a pull request.
    pub fn detail(mut self, detail: Option<impl Into<SharedString>>) -> Self {
        self.detail = detail.map(Into::into);
        self
    }

    pub fn actions(mut self, actions: impl IntoIterator<Item = AnyElement>) -> Self {
        self.actions.extend(actions);
        self
    }

    /// The buttons at the right end, apart from the actions.
    pub fn end(mut self, buttons: impl IntoIterator<Item = Button>) -> Self {
        self.end.extend(buttons);
        self
    }
}

impl RenderOnce for LensHead {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let title = div()
            .id("lens-title")
            .test_support()
            .role(gpui_kit::accesskit::Role::Heading)
            .aria_label(self.label.clone())
            .row()
            .fill()
            .min_w_0()
            .pl(px(8.))
            .gap(px(8.))
            .child(icon(self.icon).size(px(size::ICON_SMALL)).text_color(c.text_soft))
            .child(div().flex_none().strong().child(self.label))
            .children(self.detail.map(|detail| div().min_w_0().truncate().text_color(c.text_faint).child(detail)));
        let has_end = !self.end.is_empty();
        div()
            .row()
            .flex_none()
            .h(px(size::TAB_BAR))
            .px(px(8.))
            .gap(px(2.))
            .border_b_1()
            .border_color(c.line)
            .child(self.back)
            .child(self.forward)
            .child(title)
            .child(div().row().flex_none().gap(px(6.)).children(self.actions))
            .when(has_end, |el| el.child(div().w(px(6.))).children(self.end))
    }
}

/// One item among others, with the buttons that go to the one before and after it: `‹ 3 of 7 ›`.
#[derive(IntoElement)]
pub struct Pager {
    id: SharedString,
    /// What an item is, such as "file".
    name: SharedString,
    at: Option<usize>,
    count: usize,
    keys: [SharedString; 2],
    on_step: Option<On<bool>>,
}

impl Pager {
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>, at: Option<usize>, count: usize) -> Self {
        Self { id: id.into(), name: name.into(), at, count, keys: Default::default(), on_step: None }
    }

    /// The keys that go back and on.
    pub fn keys(mut self, back: impl Into<SharedString>, on: impl Into<SharedString>) -> Self {
        self.keys = [back.into(), on.into()];
        self
    }

    /// Gets `true` to go back.
    pub fn on_step(mut self, action: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_step = Some(std::rc::Rc::new(action));
        self
    }
}

impl RenderOnce for Pager {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let [back_key, on_key] = self.keys;
        let button = |back: bool, key: SharedString| {
            let action = self.on_step.clone();
            let (glyph, end, verb, edge) = match back {
                true => (Icon::ChevronLeft, "previous", "Previous", self.at == Some(0)),
                false => (Icon::ChevronRight, "next", "Next", self.at.is_some_and(|at| at + 1 >= self.count)),
            };
            Button::icon(SharedString::from(format!("{}-{end}", self.id)), glyph, format!("{verb} {}", self.name))
                .small()
                .quiet()
                .key(key)
                .disabled(edge)
                .on_click(move |_, window, cx| {
                    if let Some(action) = &action {
                        action(back, window, cx);
                    }
                })
        };
        let place = match self.at {
            Some(at) => format!("{} of {}", at + 1, self.count),
            None => format!("{} {}s", self.count, self.name),
        };
        div()
            .row()
            .flex_none()
            .gap(px(2.))
            .child(button(true, back_key))
            .child(
                div()
                    .id(SharedString::from(format!("{}-place", self.id)))
                    .test_support()
                    .aria_label(place.clone())
                    .type_small()
                    .text_color(cx.colors().text_faint)
                    .child(place),
            )
            .child(button(false, on_key))
    }
}
