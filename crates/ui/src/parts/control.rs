use super::On;
use crate::{Design, Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    App, Bounds, Div, Element, ElementId, FocusHandle, GlobalElementId, Hsla, InspectorElementId, LayoutId,
    MouseButton, Pixels, Refineable as _, SharedString, Stateful, Style, StyleRefinement, TestSupportExt as _,
    TransformationMatrix, Window, div, prelude::*, px,
};
use std::rc::Rc;

/// An icon in the color of the text around it. The color comes at the paint, so it also follows the pointer.
pub struct Glyph {
    icon: Icon,
    style: StyleRefinement,
}

pub fn icon(icon: Icon) -> Glyph {
    Glyph { icon, style: StyleRefinement::default() }.size(px(size::ICON)).flex_none()
}

impl Styled for Glyph {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Element for Glyph {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let color = self.style.text.color.unwrap_or_else(|| window.text_style().color);
        let path = SharedString::new_static(self.icon.path());
        if let Err(error) = window.paint_svg(bounds, path, None, TransformationMatrix::default(), color, cx) {
            tracing::error!(code = "ui.icon", %error, "An icon did not draw");
        }
    }
}

/// The edge that the mouse drags to change the width of a column. The caller places it on its side.
pub fn edge_grip(id: &'static str, cx: &App) -> Stateful<Div> {
    let line = cx.colors().line_strong;
    div().id(id).absolute().top_0().bottom_0().w(px(6.)).cursor_col_resize().hover(move |s| s.bg(line))
}

pub fn key_hint(keys: impl Into<SharedString>, cx: &App) -> Div {
    div().type_key().text_color(cx.colors().text_faint).whitespace_nowrap().child(keys.into())
}

/// What a point or a count says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Waits for the user.
    Signal,
    Good,
    Bad,
    Text,
    /// Something to know, without urgency.
    Plain,
    Faint,
}

impl Tone {
    pub fn color(self, cx: &App) -> Hsla {
        let c = cx.colors();
        match self {
            Self::Signal => c.signal,
            Self::Good => c.added,
            Self::Bad => c.removed,
            Self::Text => c.text,
            Self::Plain => c.text_faint,
            Self::Faint => c.line_strong,
        }
    }
}

/// The height of a line of `type_small`.
const SMALL_LINE: f32 = 17.;

/// A small text that shows whole or not at all. Without the room, it goes to a second line that the height cuts.
pub fn whole_label(text: impl Into<SharedString>) -> Div {
    let first_line = div().h(px(SMALL_LINE));
    let label = div().flex_none().child(text.into());
    div().type_small().flex().flex_wrap().min_w_0().h(px(SMALL_LINE)).overflow_hidden().child(first_line).child(label)
}

/// A key at the end of a field that shows whole or not at all, so the text of the field keeps its place.
pub(super) fn whole_hint(key: impl Into<SharedString>, cx: &App) -> Div {
    let line = div().h(px(SMALL_LINE));
    let hint = div().flex_none().child(key_hint(key, cx));
    div().fill().flex().flex_wrap().justify_end().h(px(SMALL_LINE)).overflow_hidden().child(line).child(hint)
}

#[derive(IntoElement)]
pub struct Dot {
    tone: Tone,
    hollow: bool,
    /// A hue of the palette in place of the tone.
    hue: Option<Hsla>,
}

impl Dot {
    pub fn new(tone: Tone) -> Self {
        Self { tone, hollow: false, hue: None }
    }

    pub fn hue(hue: Hsla) -> Self {
        Self { tone: Tone::Plain, hollow: false, hue: Some(hue) }
    }

    pub fn hollow(mut self) -> Self {
        self.hollow = true;
        self
    }
}

impl RenderOnce for Dot {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.hue.unwrap_or_else(|| self.tone.color(cx));
        // What waits for the user is a square, so its shape also tells it.
        let waits = self.hue.is_none() && self.tone == Tone::Signal;
        div().size(px(8.)).flex_none().when(!waits, |el| el.rounded_full()).when_else(
            self.hollow,
            |el| el.border(px(1.5)).border_color(color),
            |el| el.bg(color),
        )
    }
}

/// A short word that sorts a thing, such as the kind of an error. A dot gives its tone, except a plain one.
#[derive(IntoElement)]
pub struct Tag {
    text: SharedString,
    tone: Tone,
    /// A hue of the palette for the dot, in place of the tone.
    hue: Option<Hsla>,
}

impl Tag {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), tone: Tone::Plain, hue: None }
    }

    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    pub fn hue(mut self, hue: Option<Hsla>) -> Self {
        self.hue = hue;
        self
    }
}

impl RenderOnce for Tag {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = cx.colors();
        div()
            .row()
            .flex_none()
            .gap(px(6.))
            .h(px(size::TAG))
            .px(px(8.))
            .rounded_full()
            .border_1()
            .border_color(c.line_strong)
            .type_small()
            .text_color(c.text_soft)
            .when_some(self.hue, |el, hue| el.child(Dot::hue(hue)))
            .when(self.hue.is_none() && !matches!(self.tone, Tone::Plain | Tone::Faint), |el| {
                el.child(Dot::new(self.tone))
            })
            .child(div().whitespace_nowrap().child(self.text))
    }
}

/// A part of a whole, from 0 to 100.
#[derive(IntoElement)]
pub struct Meter {
    percent: f32,
    mark: Option<f32>,
    width: Option<f32>,
    height: f32,
    tone: Option<Tone>,
}

impl Meter {
    pub fn new(percent: f32) -> Self {
        Self { percent: percent.clamp(0., 100.), mark: None, width: None, height: 4., tone: None }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// A line at another value, such as the highest one.
    pub fn mark(mut self, percent: f32) -> Self {
        self.mark = Some(percent.clamp(0., 100.));
        self
    }

    pub fn thick(mut self) -> Self {
        self.height = 6.;
        self
    }

    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = Some(tone);
        self
    }
}

impl RenderOnce for Meter {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.tone.map_or(cx.colors().text, |tone| tone.color(cx));
        let mark = self.mark.map(|mark| {
            // The line stays inside the end of the meter.
            let left = gpui_kit::relative((mark / 100.).min(0.985));
            div().absolute().top_0().left(left).w(px(2.)).h_full().bg(cx.colors().text_strong)
        });
        div()
            .relative()
            .when_else(self.width.is_some(), |el| el.flex_none(), |el| el.w_full())
            .when_some(self.width, |el, width| el.w(px(width)))
            .h(px(self.height))
            .rounded_full()
            .overflow_hidden()
            .bg(cx.colors().line_strong)
            .child(div().h_full().w(gpui_kit::relative(self.percent / 100.)).rounded_full().bg(color))
            .children(mark)
    }
}

struct SegmentedOption {
    label: SharedString,
    count: Option<SharedString>,
    icon: Option<Icon>,
}

/// Choices where one is always on.
#[derive(IntoElement)]
pub struct Segmented {
    id: SharedString,
    options: Vec<SegmentedOption>,
    /// The options that the user cannot pick, with the reason.
    off: Vec<(usize, SharedString)>,
    selected: usize,
    slim: bool,
    framed: bool,
    wraps: bool,
    keeps_keyboard: bool,
    on_pick: Option<On<usize>>,
}

impl Segmented {
    pub fn new(id: impl Into<SharedString>, selected: usize) -> Self {
        Self {
            id: id.into(),
            options: Vec::new(),
            off: Vec::new(),
            selected,
            slim: false,
            framed: false,
            wraps: false,
            keeps_keyboard: false,
            on_pick: None,
        }
    }

    /// The options that have no room go to another line.
    pub fn wraps(mut self) -> Self {
        self.wraps = true;
        self
    }

    /// A click leaves the keyboard where it is. For the tabs over a list that the arrows go through.
    pub fn keeps_keyboard(mut self) -> Self {
        self.keeps_keyboard = true;
        self
    }

    /// Smaller, for the bar of a file and for a column.
    pub fn slim(mut self) -> Self {
        self.slim = true;
        self
    }

    /// With an edge, over a drawing.
    pub fn framed(mut self) -> Self {
        self.framed = true;
        self
    }

    pub fn option(mut self, label: impl Into<SharedString>) -> Self {
        self.options.push(SegmentedOption { label: label.into(), count: None, icon: None });
        self
    }

    pub fn counted(mut self, label: impl Into<SharedString>, count: usize) -> Self {
        self.options.push(SegmentedOption { label: label.into(), count: Some(count.to_string().into()), icon: None });
        self
    }

    /// Before the label of the last option.
    pub fn icon(mut self, icon: Icon) -> Self {
        if let Some(option) = self.options.last_mut() {
            option.icon = Some(icon);
        }
        self
    }

    /// The user cannot pick the last option, and the tooltip says why.
    pub fn off(mut self, why: impl Into<SharedString>) -> Self {
        self.off.push((self.options.len().saturating_sub(1), why.into()));
        self
    }

    pub fn on_pick(mut self, action: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        // On a light window the chosen option is a white card, and on a dark one a lighter surface.
        let dark = Design::global(cx).look.dark;
        let slim = self.slim;
        div()
            .row()
            .when_else(self.wraps, |el| el.flex_wrap().min_w_0(), |el| el.flex_none())
            .gap(px(2.))
            .p(px(if slim { 1. } else { 2. }))
            .rounded(px(size::RADIUS_FIELD))
            .bg(c.window)
            .when(self.framed, |el| el.p(px(1.)).bg(c.raised).border_1().border_color(c.line_strong))
            .children(self.options.into_iter().enumerate().map(|(index, option)| {
                let SegmentedOption { label, count, icon: glyph } = option;
                let on = index == self.selected;
                let why = self.off.iter().find(|(off, _)| *off == index).map(|(_, why)| why.clone());
                let is_off = why.is_some();
                let action = self.on_pick.clone().filter(|_| !is_off);
                div()
                    .id(ElementId::NamedInteger(self.id.clone(), index as u64))
                    .test_support()
                    .role(gpui_kit::accesskit::Role::RadioButton)
                    .aria_label(label.clone())
                    .aria_selected(on)
                    .tab_index(0)
                    .when(self.keeps_keyboard, |el| {
                        el.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    })
                    .row()
                    .gap(px(7.))
                    .when_else(
                        slim,
                        |el| el.h(px(22.)).px(px(6.)).type_small(),
                        |el| el.h(px(size::BUTTON_SMALL)).px(px(9.)),
                    )
                    .rounded(px(size::RADIUS))
                    .border_1()
                    .border_color(c.line.opacity(0.))
                    .focus_visible(move |s| s.border_color(c.text_strong))
                    .text_color(if on { c.text_strong } else { c.text_soft })
                    .whitespace_nowrap()
                    .when(on, |el| el.strong().bg(if dark { c.active } else { c.raised }))
                    .when(!on && !is_off, |el| el.cursor_pointer().hover(move |s| s.text_color(c.text_strong)))
                    .when_some(why, |el, why| el.opacity(0.45).tooltip(super::tip(why)))
                    .children(glyph.map(|glyph| icon(glyph).size(px(size::ICON_SMALL))))
                    .child(label)
                    .children(count.map(|n| div().text_color(c.text_faint).child(n)))
                    .when_some(action, |el, action| el.on_click(move |_, window, cx| action(index, window, cx)))
            }))
    }
}

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    name: SharedString,
    on: bool,
    focus: Option<FocusHandle>,
    on_toggle: Option<On<bool>>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool) -> Self {
        Self { id: id.into(), name: name.into(), on, focus: None, on_toggle: None }
    }

    /// The owner wants to know when the keyboard is on the switch. The handle must be a stop of the Tab key.
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_toggle(mut self, action: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let on = self.on;
        div()
            .id(self.id)
            .test_support()
            .role(gpui_kit::accesskit::Role::Switch)
            .aria_label(self.name)
            .aria_toggled(on.into())
            .tab_index(0)
            .when_some(self.focus, |el, focus| el.track_focus(&focus))
            .flex()
            .flex_none()
            .w(px(32.))
            .h(px(18.))
            .p(px(1.))
            .rounded_full()
            .border_1()
            .border_color(c.line.opacity(0.))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .bg(if on { c.switch_on() } else { c.line_strong })
            .when(on, |el| el.justify_end())
            .child(div().size(px(14.)).rounded_full().bg(c.knob(on)))
            .cursor_pointer()
            .when_some(self.on_toggle, |el, action| {
                el.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    action(!on, window, cx)
                })
            })
    }
}

/// One of the rows of a list, where one is always on.
#[derive(IntoElement)]
pub struct Radio {
    id: ElementId,
    name: SharedString,
    on: bool,
    on_pick: Option<On<()>>,
}

impl Radio {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool) -> Self {
        Self { id: id.into(), name: name.into(), on, on_pick: None }
    }

    pub fn on_pick(mut self, action: impl Fn((), &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for Radio {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        div()
            .id(self.id)
            .test_support()
            .role(gpui_kit::accesskit::Role::RadioButton)
            .aria_label(self.name)
            .aria_selected(self.on)
            .tab_index(0)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(16.))
            .rounded_full()
            .border_1()
            .border_color(if self.on { c.text_strong } else { c.line_strong })
            .cursor_pointer()
            .hover(move |s| s.border_color(c.text_soft))
            .focus_visible(move |s| s.border_color(c.text_strong).bg(c.active))
            .when(self.on, |el| el.child(div().size(px(8.)).rounded_full().bg(c.text_strong)))
            .when_some(self.on_pick, |el, action| {
                el.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    action((), window, cx)
                })
            })
    }
}

/// A number between two buttons. A click moves it by one step, Shift and a click by ten.
#[derive(IntoElement)]
pub struct Stepper {
    id: SharedString,
    name: SharedString,
    value: SharedString,
    on_step: Option<On<i32>>,
}

impl Stepper {
    /// `name` says what the number is, for the tips and the screen reader. `value` is the number as the user reads it.
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        Self { id: id.into(), name: name.into(), value: value.into(), on_step: None }
    }

    /// Gets -1 or 1, and -10 or 10 with Shift.
    pub fn on_step(mut self, action: impl Fn(i32, &mut Window, &mut App) + 'static) -> Self {
        self.on_step = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for Stepper {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let button = |sign: i32| {
            let action = self.on_step.clone();
            let (glyph, end, verb) =
                if sign < 0 { (Icon::Minus, "less", "Less") } else { (Icon::Plus, "more", "More") };
            crate::Button::icon(
                SharedString::from(format!("{}-{end}", self.id)),
                glyph,
                format!("{verb} {}", self.name),
            )
            .small()
            .quiet()
            .tip("Shift: 10 at a time")
            .on_click(move |event, window, cx| {
                if let Some(action) = &action {
                    action(sign * if event.modifiers().shift { 10 } else { 1 }, window, cx);
                }
            })
        };
        let value = div()
            .id(SharedString::from(format!("{}-value", self.id)))
            .test_support()
            .aria_label(self.name.clone())
            .min_w(px(64.))
            .flex()
            .justify_center()
            .child(self.value);
        div().row().flex_none().gap(px(2.)).child(button(-1)).child(value).child(button(1))
    }
}
