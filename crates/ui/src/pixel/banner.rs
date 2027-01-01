//! The banner of a workspace: a scene or a picture of the user, under the name. It moves while Claude works, under the
//! mouse and for a moment after a change. When the engine is lost, its signal breaks.

use super::{
    Bitmap, Drawn, Ink, Next, Now, Scene,
    day::{self, Ground},
    film::{Film, HIGH, Reel, WIDE},
    fine, front, hash, ink, night, smooth,
};
use crate::parts::{Framed, PictureSource, open_picture, picture_level};
use gpui_kit::{App, Context, ElementId, Entity, RenderImage, Window, prelude::*};
use std::{
    f32::consts::PI,
    path::{Path, PathBuf},
    sync::Arc,
};

/// The seconds of a change of scene, and those that a banner moves after it.
const CHANGE: f32 = 0.45;
const AFTER: f32 = 4.;
/// The seconds that a lost signal takes to break, and to come back.
const LOST: (f32, f32) = (0.45, 0.5);
/// A picture of the user starts here, after the name.
const PHOTO: f32 = 96.;
/// The paper under a picture of the user.
const PHOTO_PAPER: Ink = [0xf6, 0xf7, 0xf9];

/// The points of a picture of the user, with their opacity.
#[derive(Clone)]
pub struct Shot(Arc<Vec<u8>>);

impl PartialEq for Shot {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// What a banner shows behind the name.
#[derive(Clone, PartialEq)]
pub enum Back {
    /// The picture is on its way. The banner keeps the one that it has.
    Loads,
    Scene(Reel),
    Photo(Shot),
}

#[derive(Clone, PartialEq)]
pub struct BannerFacts {
    pub back: Back,
    /// The banner moves all the time: Claude works, or the user chooses a banner.
    pub moves: bool,
    /// The engine does not answer.
    pub lost: bool,
    /// Where the name of the workspace ends, in points from the left. The scene goes out under a long name.
    pub name: u16,
}

pub struct Banner {
    t: f32,
    back: Back,
    before: Back,
    changed: f32,
    gone: f32,
    picture: Vec<u8>,
    grounds: [Option<Ground>; 2],
    other: Bitmap,
}

impl Banner {
    /// Draws one picture at this moment.
    fn paint(&mut self, back: &Back, at: usize, gone: f32, now: &Now, out: &mut Bitmap) {
        let paper = |out: &mut Bitmap, color: Ink| out.fill(0, 0, WIDE as i32, HIGH as i32, color, 1.);
        match back {
            Back::Loads if now.dark => paper(out, [0, 0, 0]),
            Back::Loads => paper(out, Scene::Planet.paper()),
            Back::Scene(film) => {
                let t = if now.still && !now.away { film.scene().start() } else { self.t };
                let mut picture = std::mem::take(&mut self.picture);
                film.at(t, &mut picture);
                break_up(&mut picture, gone, now.t);
                if now.dark {
                    night::paint(out, &picture);
                } else {
                    let ground = self.grounds[at].get_or_insert_with(|| Ground::new(film.scene(), t));
                    ground.turn_to(film.scene(), t);
                    day::paint(out, &picture, ground);
                }
                self.picture = picture;
            }
            Back::Photo(shot) => {
                let mut picture = std::mem::take(&mut self.picture);
                photo(&shot.0, now.dark, &mut picture);
                break_up(&mut picture, gone, now.t);
                if now.dark {
                    night::paint(out, &picture)
                } else {
                    photo_by_day(out, &picture, &shot.0, gone)
                }
                self.picture = picture;
            }
        }
    }
}

/// The colors of a picture of the user. By night it comes out of the dark, after the name.
fn photo(shot: &[u8], dark: bool, out: &mut Vec<u8>) {
    out.clear();
    for (at, point) in shot.as_chunks::<4>().0.iter().enumerate() {
        let light = if dark { smooth(PHOTO, PHOTO * 2., (at % WIDE) as f32) } else { 1. };
        out.extend(point.iter().take(3).map(|part| (f32::from(*part) * light) as u8));
    }
}

/// By day a picture keeps its colors, in ten steps with a screen between them, and goes into the paper before the name.
fn photo_by_day(out: &mut Bitmap, picture: &[u8], shot: &[u8], gone: f32) {
    let points = out.data_mut().as_chunks_mut::<4>().0.iter_mut();
    let colors = picture.as_chunks::<3>().0.iter().zip(shot.as_chunks::<4>().0);
    for (at, (point, (color, [.., there]))) in points.zip(colors).enumerate() {
        let (x, y) = ((at % WIDE) as i32, (at / WIDE) as i32);
        let step = fine(x, y);
        let is_there = *there > 0 && !is_out(x, y, gone);
        let shown = if is_there { smooth(92., 178., x as f32) } else { 0. };
        let toned = color.map(|part| ((f32::from(part) / 25.5 + step - 0.5).round() * 25.5).clamp(0., 255.) as u8);
        let [red, green, blue] = if shown > step { toned } else { PHOTO_PAPER };
        *point = [red, green, blue, 255];
    }
}

/// The lost signal took this point.
fn is_out(x: i32, y: i32, gone: f32) -> bool {
    gone > fine((x >> 1) + 3, (y >> 1) + 1)
}

/// The points of a scene go out under a long name, in the color of what is at the left of the banner.
fn hush(out: &mut Bitmap, name: u16) {
    const SHORT: u16 = 136;
    if name <= SHORT {
        return;
    }
    let (from, to) = (f32::from(name) - 24., f32::from(name) + 40.);
    let mut paper = [0; 4];
    paper.copy_from_slice(&out.data()[..4]);
    for (at, point) in out.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((at % WIDE) as i32, (at / WIDE) as i32);
        if 0.92 * (1. - smooth(from, to, x as f32)) > fine(x, y) {
            *point = paper;
        }
    }
}

/// The lines of a lost signal move aside, then its points go out.
fn break_up(picture: &mut [u8], gone: f32, t: f32) {
    if gone <= 0. {
        return;
    }
    let beat = (t * 12.) as i32;
    let mut line = [0; WIDE * 3];
    for (y, row) in picture.as_chunks_mut::<{ WIDE * 3 }>().0.iter_mut().enumerate() {
        line.copy_from_slice(row);
        let shift = ((hash(y as i32 >> 2, beat) - 0.5) * 26. * (gone * PI).sin()).round() as i32;
        for x in 0..WIDE as i32 {
            let from = (x + shift).clamp(0, WIDE as i32 - 1) as usize * 3;
            let out = &mut row[x as usize * 3..x as usize * 3 + 3];
            if is_out(x, y as i32, gone) {
                out.fill(0);
            } else {
                out.copy_from_slice(&line[from..from + 3]);
            }
        }
    }
}

/// The noise in place of a lost signal. A bar of light rolls over it.
fn snow(out: &mut Bitmap, gone: f32, now: &Now) {
    let color = if now.dark { ink(now.colors.text) } else { ink(now.colors.text_soft) };
    let (beat, roll) = ((now.t * 12.) as i32, (now.t * 34.) % 110.);
    for y in 0..HIGH as i32 / 2 {
        let bar = (1. - ((y * 2) as f32 - roll + 12.).abs() / 11.).max(0.);
        for x in 0..WIDE as i32 / 2 {
            let shows = gone > fine(x + 3, y + 1) && hash(x + beat * 131, y + beat * 71) > 0.86 - bar * 0.12;
            if shows {
                let light = (0.1 + 0.3 * hash(x, y + beat)) * (0.7 + bar * 0.7) * smooth(-40., 160., (x * 2) as f32);
                out.tint(x * 2, y * 2, 2, color, light);
            }
        }
    }
}

impl Drawn for Banner {
    type Facts = BannerFacts;
    const HOVERS: bool = true;

    fn new(facts: &BannerFacts) -> Self {
        let start = if let Back::Scene(film) = &facts.back { film.scene().start() } else { 0.4 };
        Self {
            t: start,
            back: facts.back.clone(),
            before: Back::Loads,
            changed: -AFTER,
            gone: f32::from(facts.lost),
            picture: Vec::new(),
            grounds: [None, None],
            other: Bitmap::new(WIDE, HIGH),
        }
    }

    fn size(_: &BannerFacts) -> (usize, usize) {
        (WIDE, HIGH)
    }

    fn draw(&mut self, facts: &BannerFacts, now: &Now, out: &mut Bitmap) -> Next {
        if facts.back != self.back && facts.back != Back::Loads {
            let first = self.back == Back::Loads;
            let same = matches!((&facts.back, &self.back), (Back::Photo(_), Back::Photo(_)));
            self.before = std::mem::replace(&mut self.back, facts.back.clone());
            if first && let Back::Scene(film) = &self.back {
                self.t = film.scene().start();
            }
            // A picture that the user moves in its frame follows the mouse.
            self.changed = if first || same { now.t - CHANGE } else { now.t };
        }
        let (breaks, comes) = LOST;
        let goal = f32::from(facts.lost);
        self.gone = match facts.lost {
            _ if now.still => goal,
            true => (self.gone + now.dt / breaks).min(1.),
            false => (self.gone - now.dt / comes).max(0.),
        };
        let gone = self.gone;
        let since = now.t - self.changed;
        let part = if now.still { 1. } else { smooth(0., 1., since / CHANGE) };
        let moves = facts.moves || now.hover || since < AFTER || gone > 0.;
        if moves && !now.still {
            self.t += now.dt;
        }
        let back = self.back.clone();
        self.paint(&back, 0, gone, now, out);
        if part < 1. {
            let before = self.before.clone();
            let mut other = std::mem::take(&mut self.other);
            self.paint(&before, 1, gone, now, &mut other);
            let line = part * (WIDE as f32 + 82.);
            for (at, (point, old)) in
                out.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(other.data().as_chunks::<4>().0.iter()).enumerate()
            {
                if !front((at % WIDE) as i32, (at / WIDE) as i32, line, 80.) {
                    point.copy_from_slice(old);
                }
            }
            self.other = other;
        } else {
            self.before = Back::Loads;
        }
        hush(out, facts.name);
        if gone > 0. {
            snow(out, gone, now);
        }
        match (&self.back, moves) {
            (_, false) | (Back::Loads, _) => Next::Still,
            (Back::Photo(_), _) if gone <= 0. && part >= 1. => Next::Still,
            _ => Next::SMOOTH,
        }
    }
}

/// The picture of a banner while it loads and after.
struct Loads {
    wanted: Option<Wanted>,
    back: Back,
    /// The file that the user chose, and the crop of the points in `back`.
    photo: Option<(PathBuf, Arc<RenderImage>)>,
    crop: Option<Framed>,
}

#[derive(Clone, PartialEq)]
enum Wanted {
    Scene(Scene),
    File(PathBuf),
}

impl Loads {
    fn turn_to(&mut self, scene: Scene, crop: Option<&Framed>, cx: &mut Context<Self>) {
        let wanted = crop.map_or(Wanted::Scene(scene), |crop| Wanted::File(crop.file.clone()));
        if self.wanted.as_ref() != Some(&wanted) {
            self.wanted = Some(wanted.clone());
            self.back = Back::Loads;
            self.crop = None;
            match wanted {
                Wanted::Scene(scene) => self.load_scene(scene, cx),
                Wanted::File(file) => self.load_file(file, scene, cx),
            }
        }
        if let (Some(crop), Some((file, image))) = (crop, &self.photo)
            && *file == crop.file
            && self.crop.as_ref() != Some(crop)
        {
            self.back = Back::Photo(Shot(Arc::new(cut(image, crop))));
            self.crop = Some(crop.clone());
        }
    }

    fn load_scene(&mut self, scene: Scene, cx: &mut Context<Self>) {
        self.photo = None;
        if let Some(film) = Reel::find(scene, cx) {
            self.back = Back::Scene(film);
            return;
        }
        let wanted = self.wanted.clone();
        let film = cx.background_spawn(async move { Film::open(scene) });
        cx.spawn(async move |loads, cx| {
            let film = film.await;
            let _ = loads.update(cx, |loads, cx| match film {
                Ok(film) if loads.wanted == wanted => {
                    loads.back = Back::Scene(Reel::find(scene, cx).unwrap_or_else(|| Reel::share(film, cx)));
                    cx.notify();
                }
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, ?scene, "a scene does not open"),
            });
        })
        .detach();
    }

    fn load_file(&mut self, file: PathBuf, scene: Scene, cx: &mut Context<Self>) {
        let path: Arc<Path> = file.as_path().into();
        let image =
            cx.background_spawn(async move { open_picture(&PictureSource::File { path, version: "".into() }, 2.) });
        cx.spawn(async move |loads, cx| {
            let image = image.await;
            let _ = loads.update(cx, |loads, cx| match image {
                Ok(image) if loads.wanted == Some(Wanted::File(file.clone())) => {
                    loads.photo = Some((file, image.image));
                    cx.notify();
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%error, "an image of a workspace does not open");
                    if loads.wanted == Some(Wanted::File(file)) {
                        loads.load_scene(scene, cx);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}

/// The points of a picture in its frame, at the right of the banner.
fn cut(image: &RenderImage, crop: &Framed) -> Vec<u8> {
    let mut out = vec![0; WIDE * HIGH * 4];
    let full = image.size(0);
    let (width, height) = (full.width.0 as f32, full.height.0 as f32);
    if width < 1. || height < 1. {
        return out;
    }
    let frame = WIDE as f32 - PHOTO;
    let scale = (frame / width).max(HIGH as f32 / height) * f32::from(crop.zoom) / 100.;
    let (shown_width, shown_height) = (width * scale, height * scale);
    let left = PHOTO + (frame - shown_width) / 2. + f32::from(crop.x);
    // A subject is a little above the middle more often than under it.
    let top = (HIGH as f32 - shown_height) * 0.42 + f32::from(crop.y);
    let level = picture_level(image, shown_width);
    let size = image.size(level);
    let Some(pixels) = image.as_bytes(level) else { return out };
    let (wide, high) = (size.width.0 as f32, size.height.0 as f32);
    for y in 0..HIGH {
        for x in PHOTO as usize..WIDE {
            let u = (x as f32 + 0.5 - left) / shown_width * wide - 0.5;
            let v = (y as f32 + 0.5 - top) / shown_height * high - 0.5;
            if u < -0.5 || v < -0.5 || u > wide - 0.5 || v > high - 0.5 {
                continue;
            }
            let (part_x, part_y) = (u - u.floor(), v - v.floor());
            let mut sum = [0.; 4];
            for (dx, dy, part) in [
                (0., 0., (1. - part_x) * (1. - part_y)),
                (1., 0., part_x * (1. - part_y)),
                (0., 1., (1. - part_x) * part_y),
                (1., 1., part_x * part_y),
            ] {
                let column = (u.floor() + dx).clamp(0., wide - 1.) as usize;
                let row = (v.floor() + dy).clamp(0., high - 1.) as usize;
                let at = (row * wide as usize + column) * 4;
                for (sum, byte) in sum.iter_mut().zip(pixels.get(at..at + 4).unwrap_or_default()) {
                    *sum += f32::from(*byte) * part;
                }
            }
            let [blue, green, red, alpha] = sum;
            let at = (y * WIDE + x) * 4;
            // A clear part of the picture shows the dark or the paper behind it.
            let shown = alpha / 255.;
            out[at..at + 4].copy_from_slice(&[red * shown, green * shown, blue * shown, alpha].map(|part| part as u8));
        }
    }
    out
}

/// What a banner shows now. The page renders again when the picture is there.
pub fn back_of(
    key: impl Into<ElementId>,
    scene: Scene,
    crop: Option<&Framed>,
    window: &mut Window,
    cx: &mut App,
) -> Back {
    let loads: Entity<Loads> =
        window.use_keyed_state(key, cx, |_, _| Loads { wanted: None, back: Back::Loads, photo: None, crop: None });
    loads.update(cx, |loads, cx| {
        loads.turn_to(scene, crop, cx);
        loads.back.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Frame, RgbaImage};

    #[test]
    fn a_picture_covers_its_frame_and_stays_off_the_name() {
        let image = RenderImage::new(vec![Frame::new(RgbaImage::from_pixel(40, 10, image::Rgba([1, 2, 3, 255])))]);
        let crop = Framed { file: PathBuf::new(), zoom: 100, x: 0, y: 0 };
        let points = cut(&image, &crop);
        let shown = |x: usize, y: usize| points[(y * WIDE + x) * 4..][..4].to_vec();
        assert_eq!(shown(PHOTO as usize - 1, 40), [0; 4]);
        for (x, y) in [(PHOTO as usize, 0), (WIDE - 1, 0), (WIDE - 1, HIGH - 1), (180, 40)] {
            assert_eq!(shown(x, y), [3, 2, 1, 255], "{x} {y}");
        }
        let moved = cut(&image, &Framed { x: 400, ..crop });
        assert_eq!(moved[(40 * WIDE + 100) * 4 + 3], 0);
    }

    #[test]
    fn a_lost_signal_leaves_nothing() {
        let mut picture = vec![200; WIDE * HIGH * 3];
        break_up(&mut picture, 0., 1.);
        assert!(picture.iter().all(|part| *part == 200));
        break_up(&mut picture, 1., 1.);
        assert!(picture.iter().all(|part| *part == 0));
    }
}
