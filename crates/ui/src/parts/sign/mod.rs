//! The signs of a workspace: a hue, a banner and an emblem. Each one comes from the name unless the user chose it, so
//! the user knows a window at a glance.

mod cards;
mod face;
mod shapes;

pub(in crate::parts) use cards::ring;
pub use cards::{BannerCard, Moved, banner_add, banner_cards};
pub use face::{AgentFace, FaceShape};

use super::{On, OnClick, picture::UserPicture};
use crate::{
    Button, Hues, Icon, Layout as _, Tokens as _, Type as _, icon,
    pixel::{self, Banner, BannerFacts, Points, Scene},
    size,
};
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Corners, ElementId, Hsla, Pixels, RenderImage, SharedString,
    TestSupportExt as _, Window, canvas, div, fill, point, prelude::*, px,
};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

/// What the windows show of a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sign {
    pub name: SharedString,
    /// The place of the hue among the five hues of the marks.
    pub hue: usize,
    /// What moves behind the name. Without it the band is plain.
    pub scene: Option<Scene>,
    /// Another emblem of the same name. 0 is the first one.
    pub emblem: u32,
    /// An image of the user in place of the squares of the emblem.
    pub emblem_image: Option<Framed>,
    /// An image of the user in place of the scene.
    pub band_image: Option<Framed>,
}

/// An image of the user in its frame. At a zoom of 100 it covers the frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Framed {
    pub file: PathBuf,
    /// The size over the size that covers the frame, in percent.
    pub zoom: u16,
    /// The move of the image, in points of the frame at its full size.
    pub x: i16,
    pub y: i16,
}

impl Sign {
    /// The sign that the name alone gives.
    pub fn of(name: impl Into<SharedString>) -> Self {
        let name = name.into();
        Self {
            hue: Hues::index_of(&name),
            scene: Some(Scene::Planet),
            emblem: 0,
            emblem_image: None,
            band_image: None,
            name,
        }
    }

    pub fn color(&self, cx: &App) -> Hsla {
        cx.colors().hues.at(self.hue)
    }
}

/// An image of the user over the whole of its parent, zoomed and moved in this frame. `scale` turns points of the frame at
/// its full size into points here. The image is cut to the frame and to its round corners.
fn framed(image: &Framed, scale: f32, radius: f32) -> impl IntoElement + use<> {
    let source: Arc<Path> = image.file.as_path().into();
    let zoom = f32::from(image.zoom) / 100.;
    let shift = point(px(f32::from(image.x) * scale), px(f32::from(image.y) * scale));
    let load = move |_: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        window.use_asset::<UserPicture>(&source, cx).flatten()
    };
    let paint = move |bounds: Bounds<Pixels>, data: Option<Arc<RenderImage>>, window: &mut Window, _: &mut App| {
        let Some(data) = data else { return };
        let size = data.size(0);
        let (width, height) = (f64::from(size.width.0), f64::from(size.height.0));
        if width <= 0. || height <= 0. {
            return;
        }
        let frame = (f64::from(f32::from(bounds.size.width)), f64::from(f32::from(bounds.size.height)));
        let cover = (frame.0 / width).max(frame.1 / height) * f64::from(zoom);
        let (shown_width, shown_height) = (width * cover, height * cover);
        let center = point(px(((frame.0 - shown_width) / 2.) as f32), px(((frame.1 - shown_height) / 2.) as f32));
        let at = Bounds::new(
            bounds.origin + center + shift,
            gpui_kit::size(px(shown_width as f32), px(shown_height as f32)),
        );
        if let Err(error) = window.paint_image(bounds, at, Corners::all(px(radius)), data, 0, false) {
            tracing::debug!(%error, "an image of a workspace was not painted");
        }
    };
    canvas(load, paint).absolute().top_0().left_0().size_full()
}

/// The emblem of a workspace: squares in its hue, on a grid of eight by eight.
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
        let hue = self.sign.color(cx);
        let inside = match &self.sign.emblem_image {
            Some(image) => framed(image, self.size / size::EMBLEM, self.size * 7. / 32.).into_any_element(),
            None => {
                let squares = shapes::emblem(&self.sign.name, self.sign.emblem);
                let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
                    // A square is a whole number of pixels, so the emblem is sharp at each size.
                    let side = (f32::from(bounds.size.width) / shapes::SIDE as f32).floor().max(1.);
                    let margin = ((f32::from(bounds.size.width) - side * shapes::SIDE as f32) / 2.).floor();
                    let origin = bounds.origin.map(|place| px(f32::from(place).round() + margin));
                    for square in &squares {
                        let at = origin + point(px(square.x as f32 * side), px(square.y as f32 * side));
                        let color = if square.strong { hue } else { hue.opacity(0.5) };
                        window.paint_quad(fill(Bounds::new(at, gpui_kit::size(px(side), px(side))), color));
                    }
                };
                canvas(|_, _, _| (), paint).size_full().into_any_element()
            }
        };
        div().flex_none().relative().size(px(self.size)).child(inside)
    }
}

/// How the banner behind a name moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BannerLife {
    /// It moves all the time: Claude works, or the user chooses a banner.
    pub moves: bool,
    /// The engine does not answer.
    pub lost: bool,
}

/// The banner of a sign at the right of its parent, 268 by 84 points. A plain sign has none. `owner` is the id of the
/// part that shows it: two banners with one owner would share one picture.
pub fn banner(
    owner: &ElementId,
    sign: &Sign,
    life: BannerLife,
    radius: f32,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let scene = if sign.band_image.is_some() { sign.scene.unwrap_or(Scene::Planet) } else { sign.scene? };
    let back = pixel::back_of((owner.clone(), "back"), scene, sign.band_image.as_ref(), window, cx);
    let facts = BannerFacts { back, moves: life.moves, lost: life.lost, name: name_end(&sign.name) };
    Some(
        div()
            .absolute()
            .top_0()
            .right_0()
            .child(Points::<Banner>::new((owner.clone(), "banner"), facts).corners(Corners::all(px(radius))))
            .into_any_element(),
    )
}

/// About where a name ends on a banner, in points: a strong letter is 7.6 points wide.
fn name_end(name: &str) -> u16 {
    let end = 69. + 7.6 * name.chars().count() as f32;
    end.min(232.) as u16
}

/// The color of a surface in the hue of a sign, over the color `under`.
pub fn tinted(sign: &Sign, under: Hsla, cx: &App) -> Hsla {
    let hues = cx.colors().hues;
    under.blend(hues.at(sign.hue).opacity(hues.tint))
}

/// The line in the hue of a sign along the top of a window. `top` leaves room for a line above it.
pub fn top_line(sign: &Sign, top: f32, cx: &App) -> impl IntoElement + use<> {
    div().id("top-line").test_support().absolute().top(px(top)).left_0().right_0().h(px(2.)).bg(sign.color(cx))
}

/// The workspace at the top of the sidebar: its banner, its emblem and its name. A click opens the list of the
/// workspaces.
#[derive(IntoElement)]
pub struct Band {
    id: ElementId,
    sign: Sign,
    detail: SharedString,
    open: bool,
    life: BannerLife,
    on_click: Option<OnClick>,
}

impl Band {
    pub fn new(id: impl Into<ElementId>, sign: &Sign) -> Self {
        Self {
            id: id.into(),
            sign: sign.clone(),
            detail: SharedString::default(),
            open: false,
            life: BannerLife::default(),
            on_click: None,
        }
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

    pub fn life(mut self, life: BannerLife) -> Self {
        self.life = life;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for Band {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let banner = banner(&self.id, &self.sign, self.life, 0., window, cx);
        let (back, soft) = match banner {
            Some(_) => (c.banner(), c.on_banner()),
            None => (tinted(&self.sign, c.window, cx), c.text_soft),
        };
        let chevron = if self.open { Icon::ChevronUp } else { Icon::ChevronDown };
        div()
            .id(self.id)
            .test_support()
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(SharedString::from(format!("Workspace {}, switch", self.sign.name)))
            .aria_expanded(self.open)
            .tab_index(0)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(13.))
            .h(px(size::BAND))
            .px(px(16.))
            .pt(px(16.))
            .overflow_hidden()
            .bg(back)
            .border_b_1()
            .border_color(c.line)
            .cursor_pointer()
            .focus_visible(move |s| s.border_color(c.text_strong))
            .children(banner)
            .child(Emblem::new(&self.sign).size(size::EMBLEM))
            .child(
                div()
                    .relative()
                    .col()
                    .fill()
                    .min_w_0()
                    .child(div().truncate().strong().text_color(c.text_strong).child(self.sign.name.clone()))
                    .child(div().truncate().type_small().text_color(soft).child(self.detail)),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(20.))
                    .rounded(px(size::RADIUS_SMALL))
                    .bg(back.opacity(0.7))
                    .child(icon(chevron).size(px(size::ICON_SMALL)).text_color(soft)),
            )
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// The names of the five hues, in their order.
const HUES: [&str; 5] = ["Blue", "Violet", "Rose", "Amber", "Sage"];

/// The choice of a hue: Auto takes it from the name, or one of the five hues of the marks.
#[derive(IntoElement)]
pub struct HuePicker {
    id: SharedString,
    chosen: Option<usize>,
    sign: Option<Sign>,
    on_pick: Option<On<Option<usize>>>,
}

impl HuePicker {
    pub fn new(id: impl Into<SharedString>, chosen: Option<usize>) -> Self {
        Self { id: id.into(), chosen, sign: None, on_pick: None }
    }

    /// Each choice shows the emblem of this sign in its hue.
    pub fn sign(mut self, sign: &Sign) -> Self {
        self.sign = Some(Sign { emblem_image: None, ..sign.clone() });
        self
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
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(36.))
                .rounded(px(size::RADIUS_FIELD))
                .border_2()
                .border_color(if on { c.text_strong } else { c.window.opacity(0.) })
                .when_else(on, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover)))
                .cursor_pointer()
                .focus_visible(move |s| s.border_color(c.text_soft))
                .child(match &self.sign {
                    Some(sign) => {
                        Emblem::new(&Sign { hue: index, ..sign.clone() }).size(size::EMBLEM).into_any_element()
                    }
                    None => {
                        let square = div().size(px(size::EMBLEM_SMALL)).rounded(px(size::RADIUS_SMALL));
                        square.bg(c.hues.at(index)).into_any_element()
                    }
                })
                .on_click(pick(Some(index)))
        };
        div().row().gap(px(6.)).child(auto).children(HUES.iter().enumerate().map(swatch))
    }
}
