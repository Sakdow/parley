//! The head of the page of a subject, such as a pull request or a ticket: what it is, its facts, its actions, then the
//! tabs of what it holds.

use super::{Dot, GivenName, On, OnClick, WorkMark, icon, tip};
use crate::{Icon, Layout as _, Tokens as _, Type as _, Waves, pixel, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Hsla, ScrollHandle, SharedString, TestSupportExt as _, Window,
    accesskit::Role, div, prelude::*, px,
};
use std::rc::Rc;

const TABS: f32 = 50.;
const CHIP: f32 = 28.;
const FACT: f32 = 22.;
/// The place that the last fact takes at least.
const FACT_MIN: f32 = 90.;
const CROSS: &str = "subject-chip";
/// Under this width of the window the first tabs keep only their name.
const WIDE: f32 = 1400.;
/// In a small window, more tabs than this have no room for what they hold.
const FEW: usize = 4;

/// The mark, the title and the facts of a subject. Its children are the actions at the right end.
#[derive(IntoElement)]
pub struct SubjectHead {
    mark: WorkMark,
    title: SharedString,
    given: Option<SharedString>,
    facts: Vec<SubjectFact>,
    actions: Vec<AnyElement>,
}

impl SubjectHead {
    pub fn new(mark: WorkMark, title: impl Into<SharedString>) -> Self {
        Self { mark, title: title.into(), given: None, facts: Vec::new(), actions: Vec::new() }
    }

    /// Claude gives the title of the subject `of`, so a new one comes in from the left.
    pub fn given(mut self, of: Option<SharedString>) -> Self {
        self.given = of;
        self
    }

    pub fn fact(mut self, fact: SubjectFact) -> Self {
        self.facts.push(fact);
        self
    }

    pub fn facts(mut self, facts: impl IntoIterator<Item = SubjectFact>) -> Self {
        self.facts.extend(facts);
        self
    }
}

impl ParentElement for SubjectHead {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for SubjectHead {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let last = self.facts.len().saturating_sub(1);
        let facts = self.facts.into_iter().enumerate().map(|(index, fact)| fact.shrink(index == last));
        let name = SharedString::from(format!("subject-name-{}", self.given.clone().unwrap_or_default()));
        let title = div()
            .id("subject-title")
            .test_support()
            .role(Role::Heading)
            .aria_label(self.title.clone())
            .type_subject()
            .truncate()
            .text_color(c.text_strong)
            .child(GivenName::new(name, self.title, c.pane).by_claude(self.given.is_some()));
        div()
            .row()
            .flex_none()
            .min_h(px(size::SUBJECT_HEAD))
            .gap(px(12.))
            .px(px(20.))
            .py(px(8.))
            .border_b_1()
            .border_color(c.line)
            .child(self.mark)
            .child(div().col().fill().child(title).child(
                // A fact without room for some of its words goes on the next line, which nobody sees.
                div().flex().flex_wrap().overflow_hidden().h(px(FACT)).gap_x(px(16.)).children(facts),
            ))
            .child(div().row().flex_none().gap(px(6.)).children(self.actions))
    }
}

enum Lead {
    None,
    Icon(Icon),
    Dot(Dot),
}

/// A fact under the title of a subject, such as its state or its branch. A fact with an action is a link.
#[derive(IntoElement)]
pub struct SubjectFact {
    id: ElementId,
    text: SharedString,
    lead: Lead,
    tip: Option<SharedString>,
    menu: bool,
    open: Option<AnyElement>,
    shrink: bool,
    on_click: Option<OnClick>,
}

impl SubjectFact {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            lead: Lead::None,
            tip: None,
            menu: false,
            open: None,
            shrink: false,
            on_click: None,
        }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.lead = Lead::Icon(icon);
        self
    }

    /// The state of the subject, by its color.
    pub fn dot(mut self, dot: Dot) -> Self {
        self.lead = Lead::Dot(dot);
        self
    }

    pub fn tip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tip = Some(tip.into());
        self
    }

    /// A small arrow after the text: a click opens a menu.
    pub fn menu(mut self) -> Self {
        self.menu = true;
        self
    }

    /// The menu, while it is open.
    pub fn open(mut self, menu: Option<impl IntoElement>) -> Self {
        self.open = menu.map(IntoElement::into_any_element);
        self
    }

    /// The fact gives its place to the others when the page is narrow.
    fn shrink(mut self, shrink: bool) -> Self {
        self.shrink = shrink;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for SubjectFact {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let lead = match self.lead {
            Lead::None => None,
            Lead::Icon(glyph) => Some(icon(glyph).size(px(size::ICON_SMALL)).into_any_element()),
            Lead::Dot(dot) => Some(dot.into_any_element()),
        };
        let place = div().relative().flex();
        let place = if self.shrink { place.flex_1().min_w_0().flex_basis(px(FACT_MIN)) } else { place.flex_none() };
        let fact = div()
            .id(self.id)
            .test_support()
            .aria_label(self.text.clone())
            .row()
            .min_w_0()
            .h(px(FACT))
            .gap(px(6.))
            .whitespace_nowrap()
            .text_color(c.text_soft)
            .children(lead)
            .child(div().min_w_0().truncate().child(self.text))
            .when(self.menu, |el| el.child(icon(Icon::ChevronDown).size(px(11.))))
            .when_some(self.tip, |el, text| el.tooltip(tip(text)))
            .when_some(self.on_click, |el, action| {
                el.role(Role::Button)
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(move |s| s.text_color(c.text_strong))
                    .focus_visible(move |s| s.text_color(c.link))
                    .on_click(move |event, window, cx| action(event, window, cx))
            });
        place.child(fact).children(self.open)
    }
}

/// An action in the head of a subject that opens a part of its page. It stays lit while the part is open.
#[derive(IntoElement)]
pub struct SubjectChip {
    id: ElementId,
    icon: Icon,
    label: SharedString,
    detail: SharedString,
    added: u32,
    removed: u32,
    key: Option<SharedString>,
    lit: bool,
    on_click: Option<OnClick>,
    close: Option<(ElementId, OnClick)>,
}

impl SubjectChip {
    pub fn new(id: impl Into<ElementId>, icon: Icon, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            label: label.into(),
            detail: SharedString::default(),
            added: 0,
            removed: 0,
            key: None,
            lit: false,
            on_click: None,
            close: None,
        }
    }

    /// A short text after the label, such as a count.
    pub fn detail(mut self, detail: Option<impl Into<SharedString>>) -> Self {
        self.detail = detail.map(Into::into).unwrap_or_default();
        self
    }

    /// The lines of a change, after the detail.
    pub fn lines(mut self, added: u32, removed: u32) -> Self {
        (self.added, self.removed) = (added, removed);
        self
    }

    /// The key that does the same action, in the tooltip.
    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// The part is open.
    pub fn lit(mut self, lit: bool) -> Self {
        self.lit = lit;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }

    /// A cross at the end, under the pointer. It takes the part out of the head.
    pub fn on_close(
        mut self,
        id: impl Into<ElementId>,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.close = Some((id.into(), Rc::new(action)));
        self
    }
}

/// The cross covers the end of its chip, so the chip keeps its width.
fn cross(id: ElementId, label: &SharedString, lit: bool, action: OnClick, cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(SharedString::from(format!("Close {label}")))
        .tab_index(0)
        .absolute()
        .right(px(3.))
        .row()
        .justify_center()
        .size(px(20.))
        .rounded(px(size::RADIUS_SMALL))
        .bg(if lit { c.active } else { c.hover })
        .text_color(c.text_soft)
        .opacity(0.)
        .group_hover(CROSS, |s| s.opacity(1.))
        .hover(move |s| s.text_color(c.text_strong))
        .focus_visible(move |s| s.opacity(1.).text_color(c.link))
        .child(icon(Icon::Close).size(px(12.)))
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            action(event, window, cx);
        })
}

impl RenderOnce for SubjectChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let lit = self.lit;
        let close = self.close.map(|(id, action)| cross(id, &self.label, lit, action, cx));
        let hint = self.key.map(|key| format!("{}  {key}", self.label));
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(self.label.clone())
            .aria_selected(lit)
            .tab_index(0)
            .group(CROSS)
            .relative()
            .row()
            .flex_none()
            .h(px(CHIP))
            .gap(px(6.))
            .px(px(10.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line_strong)
            .whitespace_nowrap()
            .text_color(if lit { c.text_strong } else { c.text_soft })
            .when(lit, |el| el.bg(c.active))
            .cursor_pointer()
            .hover(move |s| s.bg(if lit { c.active } else { c.hover }).text_color(c.text_strong))
            .active(|s| s.opacity(0.75))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .child(icon(self.icon).size(px(size::ICON_SMALL)))
            .child(self.label)
            .children(short(self.detail, self.added, self.removed, cx))
            .children(close)
            .when_some(hint, |el, text| el.tooltip(tip(text)))
            .when_some(self.on_click, |el, action| {
                el.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    action(event, window, cx)
                })
            })
    }
}

/// One tab of a subject: its icon, its name and what it holds in few words.
pub struct SubjectTab {
    icon: Icon,
    name: SharedString,
    short: SharedString,
    added: u32,
    removed: u32,
    works: bool,
    /// The color of the icon when it says something.
    tint: Option<Hsla>,
    /// The step of the tab started, or comes later. Without this, the name of the open tab is brighter.
    started: Option<bool>,
    now: bool,
}

impl SubjectTab {
    pub fn new(icon: Icon, name: impl Into<SharedString>) -> Self {
        Self {
            icon,
            name: name.into(),
            short: SharedString::default(),
            added: 0,
            removed: 0,
            works: false,
            tint: None,
            started: None,
            now: false,
        }
    }

    /// What the tab holds, in one to three words.
    pub fn short(mut self, short: impl Into<SharedString>) -> Self {
        self.short = short.into();
        self
    }

    /// The lines of a change, after the short text.
    pub fn lines(mut self, added: u32, removed: u32) -> Self {
        (self.added, self.removed) = (added, removed);
        self
    }

    /// Claude works in it: its waves take the place of the icon.
    pub fn works(mut self, works: bool) -> Self {
        self.works = works;
        self
    }

    /// The color of the icon, such as the signal when the tab waits for the user.
    pub fn tint(mut self, tint: Option<Hsla>) -> Self {
        self.tint = tint;
        self
    }

    /// The tab is a step. Its name is bright once it started, and quiet before.
    pub fn started(mut self, started: bool) -> Self {
        self.started = Some(started);
        self
    }

    /// The work is at this step. When it goes to another one, squares run under the tabs.
    pub fn now(mut self, now: bool) -> Self {
        self.now = now;
        self
    }
}

/// The tabs of a subject. A child added after them goes at their end, such as a button that adds one.
#[derive(IntoElement)]
pub struct SubjectTabs {
    id: SharedString,
    tabs: Vec<SubjectTab>,
    selected: usize,
    tight: bool,
    end: Vec<AnyElement>,
    on_pick: Option<On<usize>>,
}

impl SubjectTabs {
    pub fn new(id: impl Into<SharedString>, selected: usize) -> Self {
        Self { id: id.into(), tabs: Vec::new(), selected, tight: false, end: Vec::new(), on_pick: None }
    }

    pub fn tab(mut self, tab: SubjectTab) -> Self {
        self.tabs.push(tab);
        self
    }

    pub fn tabs(mut self, tabs: impl IntoIterator<Item = SubjectTab>) -> Self {
        self.tabs.extend(tabs);
        self
    }

    /// There are many tabs: only the open one says what it holds.
    pub fn tight(mut self, tight: bool) -> Self {
        self.tight = tight;
        self
    }

    pub fn on_pick(mut self, action: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(action));
        self
    }
}

impl ParentElement for SubjectTabs {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.end.extend(elements);
    }
}

impl RenderOnce for SubjectTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let wide = !self.tight && f32::from(window.viewport_size().width) > WIDE;
        let (id, selected, tight, on_pick) = (self.id.clone(), self.selected, self.tight, self.on_pick);
        let few = self.tabs.len() <= FEW;
        // The open tab comes on the screen when it changes. The user can then scroll away from it.
        let seen = window.use_keyed_state(ElementId::from(self.id.clone()), cx, |_, _| (ScrollHandle::new(), None));
        let (scroll, before) = seen.read(cx).clone();
        if before != Some(selected) {
            scroll.scroll_to_item(selected);
            seen.update(cx, |seen, _| seen.1 = Some(selected));
        }
        let now = self.tabs.iter().position(|tab| tab.now);
        follow(&self.id, now, window, cx);
        let tabs = self.tabs.into_iter().enumerate().map(move |(index, tab)| {
            let on = index == selected;
            let says = on || wide || (few && !tight && index > 1);
            let action = on_pick.clone();
            let (ink, mark) = match (tab.started, on) {
                (Some(true), _) | (None, true) => (c.text_strong, c.text_strong),
                (Some(false), _) => (c.text_faint, c.text_faint),
                (None, false) => (c.text, c.text_soft),
            };
            let glyph = match tab.works {
                true => Waves::new().size(size::ICON).into_any_element(),
                false => icon(tab.icon).text_color(tab.tint.unwrap_or(mark)).into_any_element(),
            };
            div()
                .id(ElementId::NamedInteger(id.clone(), index as u64))
                .test_support()
                .role(Role::Tab)
                .aria_label(tab.name.clone())
                .aria_selected(on)
                .tab_index(0)
                .group("subject-tab")
                .relative()
                .flex()
                .flex_none()
                .h_full()
                .px(px(2.))
                .py(px(7.))
                .cursor_pointer()
                .child(
                    div()
                        .row()
                        .h_full()
                        .gap(px(if wide { 8. } else { 6. }))
                        .px(px(if wide { 10. } else { 7. }))
                        .rounded(px(7.))
                        .border_1()
                        .border_color(c.line.opacity(0.))
                        .whitespace_nowrap()
                        .text_color(ink)
                        .when_else(on, |el| el.bg(c.active), |el| el.group_hover("subject-tab", move |s| s.bg(c.hover)))
                        .child(glyph)
                        .child(tab.name)
                        .children(says.then(|| div().children(short(tab.short, tab.added, tab.removed, cx)))),
                )
                .when(on, |el| el.child(underline(c.text_strong)))
                .when(now.is_some(), |el| {
                    let foot = div().absolute().left_0().right_0().bottom_0().h(px(2.));
                    el.child(foot.child(pixel::spot(foot_of(&id, index))))
                })
                .focus_visible(move |s| s.bg(c.hover))
                .when_some(action, |el, action| el.on_click(move |_, window, cx| action(index, window, cx)))
        });
        let tabs = tabs.collect::<Vec<_>>();
        div()
            .id(self.id)
            .track_scroll(&scroll)
            .role(Role::TabList)
            .flex()
            .flex_none()
            .h(px(TABS))
            .pl(px(if wide { 14. } else { 8. }))
            .pr(px(if wide { 10. } else { 6. }))
            .border_b_1()
            .border_color(c.line)
            .overflow_x_scroll()
            .children(tabs)
            .children(self.end.into_iter().map(|end| div().row().h_full().flex_none().px(px(4.)).child(end)))
    }
}

/// The foot of a tab, where the squares run.
fn foot_of(id: &SharedString, tab: usize) -> SharedString {
    format!("{id}-foot-{tab}").into()
}

/// When the work goes on, squares run under the tabs to its new step. They are red when it goes back.
fn follow(id: &SharedString, now: Option<usize>, window: &mut Window, cx: &mut App) {
    let key = ElementId::from((ElementId::from(id.clone()), "now"));
    let last = window.use_keyed_state(key, cx, |_, _| now);
    let before = *last.read(cx);
    if before == now {
        return;
    }
    last.update(cx, |last, _| *last = now);
    if let (Some(from), Some(to)) = (before, now) {
        let c = cx.colors();
        let (count, color) = if to > from { (5, c.claude) } else { (3, c.removed) };
        pixel::run(foot_of(id, from), foot_of(id, to), count, color, window, cx);
    }
}

/// The line under the open tab.
fn underline(color: Hsla) -> Div {
    div().absolute().left(px(4.)).right(px(4.)).bottom_0().h(px(2.)).rounded_t(px(2.)).bg(color)
}

fn short(text: SharedString, added: u32, removed: u32, cx: &App) -> Option<Div> {
    let c = cx.colors();
    let lines = |sign: &str, count: u32, color: Hsla| {
        (count > 0).then(|| div().text_color(color).child(format!("{sign}{count}")))
    };
    let has_text = !text.is_empty();
    (has_text || added + removed > 0).then(|| {
        div()
            .row()
            .type_small()
            .gap(px(5.))
            .text_color(c.text_faint)
            .when(has_text, |el| el.child(text))
            .children(lines("+", added, c.added))
            .children(lines("−", removed, c.removed))
    })
}
