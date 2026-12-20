//! The signs of a workspace: a hue, a drawing and an emblem. Each one comes from the name unless the user chose it, so
//! the user knows a window at a glance.

mod shapes;

use super::{On, OnClick};
use crate::{Button, Hues, Icon, Layout as _, Tokens as _, Type as _, icon, size};
use gpui_kit::{
    App, Background, Bounds, ClickEvent, Div, ElementId, Hsla, PathBuilder, Pixels, SharedString, TestSupportExt as _,
    Window, canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px,
};
use shapes::{At, EMBLEM_SIDE};
use std::rc::Rc;

/// The drawing behind the name of a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drawing {
    None,
    Waves,
    Contours,
    Dots,
}

/// The faintest layer of lines first.
const LAYERS: [f32; 3] = [0.3, 0.55, 0.85];
/// Where the drawing starts to show and where it is whole, from the left. The name stays easy to read.
const FADE: (f32, f32) = (0.34, 0.78);

/// What the windows show of a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sign {
    pub name: SharedString,
    /// The place of the hue among the five hues of the marks.
    pub hue: usize,
    pub drawing: Drawing,
    /// Another emblem of the same name. 0 is the first one.
    pub emblem: u32,
}

impl Sign {
    /// The sign that the name alone gives.
    pub fn of(name: impl Into<SharedString>) -> Self {
        let name = name.into();
        Self { hue: Hues::index_of(&name), drawing: Self::drawing_of(&name), emblem: 0, name }
    }

    pub fn drawing_of(name: &str) -> Drawing {
        match shapes::seed(name) % 3 {
            0 => Drawing::Waves,
            1 => Drawing::Contours,
            _ => Drawing::Dots,
        }
    }

    pub fn color(&self, cx: &App) -> Hsla {
        cx.colors().hues.at(self.hue)
    }
}

fn paint_shape(points: &[At], scale: f32, origin: gpui_kit::Point<Pixels>, color: Hsla, window: &mut Window) {
    let mut path = PathBuilder::fill();
    let points: Vec<_> = points.iter().map(|(x, y)| origin + point(px(x * scale), px(y * scale))).collect();
    path.add_polygon(&points, true);
    if let Ok(path) = path.build() {
        window.paint_path(path, Background::from(color));
    }
}

/// The emblem of a workspace: up to four shapes in the hue, on a square of the same hue.
#[derive(IntoElement)]
pub struct Emblem {
    sign: Sign,
    size: f32,
}

impl Emblem {
    pub fn new(sign: &Sign) -> Self {
        Self { sign: sign.clone(), size: size::EMBLEM_SMALL }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for Emblem {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let hues = cx.colors().hues;
        let hue = hues.at(self.sign.hue);
        // The shapes take three quarters of the square, as in a square of 32 with a margin of 4.
        let scale = self.size * 0.75 / EMBLEM_SIDE;
        let margin = self.size / 8.;
        let parts = shapes::emblem(&self.sign.name, self.sign.emblem);
        let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let origin = bounds.origin + point(px(margin), px(margin));
            for part in &parts {
                let color = if part.strong { hue } else { hue.opacity(0.5) };
                paint_shape(&part.points, scale, origin, color, window);
            }
        };
        div()
            .flex_none()
            .size(px(self.size))
            .rounded(px(self.size * 7. / 32.))
            .bg(hues.behind(hue))
            .child(canvas(|_, _, _| (), paint).size_full())
    }
}

/// The drawing of a sign over the whole of its parent, on the color `back`. It fades to the left, where the name is.
pub fn drawing(sign: &Sign, back: Hsla, cx: &App) -> impl IntoElement + use<> {
    let (name, kind, hue) = (sign.name.clone(), sign.drawing, sign.color(cx));
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let at = |(x, y): At| bounds.origin + point(px(x), px(y));
        match kind {
            Drawing::None => return,
            Drawing::Waves | Drawing::Contours => {
                let closed = kind == Drawing::Contours;
                let layers = match kind {
                    Drawing::Waves => shapes::waves(&name, width, height),
                    _ => shapes::contours(&name, width, height),
                };
                for (lines, strength) in layers.iter().zip(LAYERS) {
                    let mut path = PathBuilder::stroke(px(1.));
                    for line in lines {
                        let points: Vec<_> = line.iter().copied().map(at).collect();
                        path.add_polygon(&points, closed);
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, Background::from(hue.opacity(strength)));
                    }
                }
            }
            Drawing::Dots => {
                let color = hue.opacity(LAYERS[2]);
                for (center, radius) in shapes::dots(&name, width, height) {
                    let corner = at((center.0 - radius, center.1 - radius));
                    let dot = Bounds::new(corner, gpui_kit::size(px(radius * 2.), px(radius * 2.)));
                    window.paint_quad(fill(dot, color).corner_radii(px(radius)));
                }
            }
        }
        let fade = linear_gradient(100., linear_color_stop(back, FADE.0), linear_color_stop(back.opacity(0.), FADE.1));
        window.paint_quad(fill(bounds, fade));
    };
    canvas(|_, _, _| (), paint).absolute().top_0().left_0().size_full()
}

/// The color of a surface in the hue of a sign, over the color `under`.
pub fn tinted(sign: &Sign, under: Hsla, cx: &App) -> Hsla {
    let hues = cx.colors().hues;
    under.blend(hues.at(sign.hue).opacity(hues.tint))
}

/// The emblem and the name of a workspace before the title of a page. `then` adds a slash for a title after it.
pub fn crumb(sign: &Sign, then: bool, cx: &App) -> impl IntoElement + use<> {
    let c = cx.colors();
    div()
        .id("workspace-crumb")
        .test_support()
        .row()
        .flex_none()
        .gap(px(10.))
        .child(Emblem::new(sign))
        .child(div().text_color(c.text_soft).child(sign.name.clone()))
        .when(then, |el| el.child(div().text_color(c.text_faint).child("/")))
}

/// The line in the hue of a sign along the top of a window. `top` leaves room for a line above it.
pub fn top_line(sign: &Sign, top: f32, cx: &App) -> impl IntoElement + use<> {
    div().id("top-line").test_support().absolute().top(px(top)).left_0().right_0().h(px(2.)).bg(sign.color(cx))
}

/// The workspace at the top of the sidebar: its drawing, its emblem and its name. A click opens the list of the
/// workspaces.
#[derive(IntoElement)]
pub struct Band {
    id: ElementId,
    sign: Sign,
    detail: SharedString,
    open: bool,
    on_click: Option<OnClick>,
}

impl Band {
    pub fn new(id: impl Into<ElementId>, sign: &Sign) -> Self {
        Self { id: id.into(), sign: sign.clone(), detail: SharedString::default(), open: false, on_click: None }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = detail.into();
        self
    }

    /// The list that the band opens is on the screen.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

/// The hover of the band. The color of the hover would hide the drawing, so a thin layer of the text lights it.
const VEIL: f32 = 0.05;

impl RenderOnce for Band {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let back = tinted(&self.sign, c.window, cx);
        let veil = c.text.opacity(VEIL);
        let group = SharedString::from(format!("band-{}", self.sign.name));
        let chevron = if self.open { Icon::ChevronUp } else { Icon::ChevronDown };
        div()
            .id(self.id)
            .test_support()
            .group(group.clone())
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(SharedString::from(format!("Workspace {}, switch", self.sign.name)))
            .aria_expanded(self.open)
            .tab_index(0)
            .relative()
            .flex()
            .flex_none()
            .items_end()
            .gap(px(12.))
            .h(px(size::BAND))
            .px(px(16.))
            .pb(px(14.))
            .overflow_hidden()
            .bg(back)
            .border_b_1()
            .border_color(c.line)
            .cursor_pointer()
            .focus_visible(move |s| s.border_color(c.link))
            .child(drawing(&self.sign, back, cx))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .when(self.open, |el| el.bg(veil))
                    .group_hover(group, move |s| s.bg(veil)),
            )
            .child(Emblem::new(&self.sign).size(size::EMBLEM))
            .child(
                div()
                    .relative()
                    .col()
                    .fill()
                    .min_w_0()
                    .child(div().truncate().type_title().strong().child(self.sign.name.clone()))
                    .child(div().truncate().type_small().text_color(c.text_soft).child(self.detail)),
            )
            .child(icon(chevron).relative().mb(px(2.)).text_color(c.text_soft))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// The names of the five hues, in their order.
const HUES: [&str; 5] = ["Blue", "Violet", "Rose", "Amber", "Sage"];

/// The band as the sidebar shows it, in a card. The controls of the look go under it.
pub fn look_editor(preview: Band, cx: &App) -> Div {
    let card = div()
        .w(px(size::SIDEBAR))
        .overflow_hidden()
        .rounded(px(size::RADIUS_CARD))
        .border_1()
        .border_color(cx.colors().line)
        .child(preview);
    div().col().gap(px(12.)).pt(px(4.)).pb(px(8.)).child(card)
}

/// The choice of a hue: Auto takes it from the name, or one of the five hues of the marks.
#[derive(IntoElement)]
pub struct HuePicker {
    id: SharedString,
    chosen: Option<usize>,
    on_pick: Option<On<Option<usize>>>,
}

impl HuePicker {
    pub fn new(id: impl Into<SharedString>, chosen: Option<usize>) -> Self {
        Self { id: id.into(), chosen, on_pick: None }
    }

    pub fn on_pick(mut self, action: impl Fn(Option<usize>, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for HuePicker {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let pick = |choice: Option<usize>| {
            let action = self.on_pick.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                if let Some(action) = &action {
                    action(choice, window, cx);
                }
            }
        };
        let auto = Button::new(SharedString::from(format!("{}-auto", self.id)), "Auto")
            .small()
            .selected(self.chosen.is_none())
            .tip("From the name")
            .on_click(pick(None));
        let swatch = |(index, name): (usize, &&str)| {
            let on = self.chosen == Some(index);
            div()
                .id(ElementId::NamedInteger(self.id.clone(), index as u64))
                .test_support()
                .role(gpui_kit::accesskit::Role::RadioButton)
                .aria_label(*name)
                .aria_selected(on)
                .tab_index(0)
                .size(px(20.))
                .p(px(2.))
                .rounded_full()
                .border_2()
                .border_color(if on { c.text } else { c.window.opacity(0.) })
                .cursor_pointer()
                .focus_visible(move |s| s.border_color(c.link))
                .child(div().size_full().rounded_full().bg(c.hues.at(index)))
                .on_click(pick(Some(index)))
        };
        div().row().gap(px(8.)).child(auto).children(HUES.iter().enumerate().map(swatch))
    }
}
