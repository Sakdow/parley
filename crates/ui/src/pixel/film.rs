//! The scenes of the banners. Each one is a loop of pictures made in advance, light on black. The screen of points is
//! put on it at each picture, so a slow loop still moves at the pace of the window.

use super::mix;
use anyhow::{Context as _, Result, ensure};
use gpui_kit::{App, Global};
use image::{ImageFormat, ImageReader};
use std::{
    collections::HashMap,
    io::Cursor,
    ops::Deref,
    sync::{Arc, Weak},
};

/// The size of a picture, in points.
pub const WIDE: usize = 268;
pub const HIGH: usize = 84;
/// The lines from the top of a picture to the top of the next one in the file.
const PITCH: usize = 96;

/// A scene of a banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scene {
    Planet,
    Koi,
    Jellyfish,
    Butterfly,
    Horizon,
}

impl Scene {
    pub const ALL: [Self; 5] = [Self::Planet, Self::Koi, Self::Jellyfish, Self::Butterfly, Self::Horizon];

    pub fn name(self) -> &'static str {
        match self {
            Self::Planet => "Ringed planet",
            Self::Koi => "Koi",
            Self::Jellyfish => "Jellyfish",
            Self::Butterfly => "Butterfly",
            Self::Horizon => "Horizon",
        }
    }

    /// The name in the settings.
    pub fn key(self) -> &'static str {
        match self {
            Self::Planet => "planet",
            Self::Koi => "koi",
            Self::Jellyfish => "jellyfish",
            Self::Butterfly => "butterfly",
            Self::Horizon => "horizon",
        }
    }

    pub fn named(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scene| scene.key() == key)
    }

    /// The seconds of one turn of the loop.
    fn turn(self) -> f32 {
        match self {
            Self::Planet => 3.2,
            Self::Koi => 5.,
            Self::Jellyfish => 2.4,
            Self::Butterfly => 1.8,
            Self::Horizon => 2.8,
        }
    }

    /// Where the loop starts, so that the first picture shows the subject.
    pub(super) fn start(self) -> f32 {
        if self == Self::Koi { 4.5 } else { 0.6 }
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Planet => include_bytes!("../../assets/scenes/planet.webp"),
            Self::Koi => include_bytes!("../../assets/scenes/koi.webp"),
            Self::Jellyfish => include_bytes!("../../assets/scenes/jellyfish.webp"),
            Self::Butterfly => include_bytes!("../../assets/scenes/butterfly.webp"),
            Self::Horizon => include_bytes!("../../assets/scenes/horizon.webp"),
        }
    }
}

/// The pictures of a scene in memory, 5 to 11 MB. The last banner that shows it frees them.
pub struct Film {
    scene: Scene,
    /// Red, green and blue of each point, picture after picture.
    points: Vec<u8>,
    count: usize,
}

const PICTURE: usize = WIDE * HIGH * 3;

impl Film {
    #[tracing::instrument(name = "scene")]
    pub fn open(scene: Scene) -> Result<Self> {
        let sheet = ImageReader::with_format(Cursor::new(scene.bytes()), ImageFormat::WebP).decode()?.into_rgb8();
        ensure!(sheet.width() as usize == WIDE, "a picture of a scene has {WIDE} points");
        let count = (sheet.height() as usize).div_ceil(PITCH);
        let line = WIDE * 3;
        let mut points = Vec::with_capacity(count * PICTURE);
        for at in 0..count {
            let from = at * PITCH * line;
            points.extend_from_slice(sheet.as_raw().get(from..from + PICTURE).context("a scene has whole pictures")?);
        }
        Ok(Self { scene, points, count })
    }

    pub(super) fn scene(&self) -> Scene {
        self.scene
    }

    /// The picture at this time, between the two pictures of the loop that are the nearest.
    pub(super) fn at(&self, t: f32, out: &mut Vec<u8>) {
        let place = (t / self.scene.turn()).rem_euclid(1.) * self.count as f32;
        let first = place as usize % self.count;
        let part = ((place - place.floor()) * 256.).round() as u32;
        let picture = |at: usize| &self.points[at * PICTURE..(at + 1) * PICTURE];
        let (one, two) = (picture(first), picture((first + 1) % self.count));
        out.clear();
        out.extend(
            one.iter().zip(two).map(|(a, b)| ((u32::from(*a) * (256 - part) + u32::from(*b) * part) >> 8) as u8),
        );
    }
}

/// A film that two drawings can share. Two reels are the same only if they are the same film in memory.
#[derive(Clone)]
pub struct Reel(Arc<Film>);

impl Deref for Reel {
    type Target = Film;

    fn deref(&self) -> &Film {
        &self.0
    }
}

impl PartialEq for Reel {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The films that a banner shows now.
#[derive(Default)]
struct Films(HashMap<Scene, Weak<Film>>);

impl Global for Films {}

impl Reel {
    /// The film, if a banner shows it now.
    pub fn find(scene: Scene, cx: &App) -> Option<Self> {
        cx.try_global::<Films>()?.0.get(&scene)?.upgrade().map(Self)
    }

    /// The next banners that show this scene share this film.
    pub fn share(film: Film, cx: &mut App) -> Self {
        let film = Arc::new(film);
        cx.default_global::<Films>().0.insert(film.scene, Arc::downgrade(&film));
        Self(film)
    }
}

/// How much light a scene keeps under the name of the workspace, at the left of a banner.
pub(super) fn under_name(x: usize) -> f32 {
    mix(0.24, 1., super::smooth(82., 142., x as f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_scene_opens_and_has_a_subject_at_the_right() {
        for scene in Scene::ALL {
            let film = Film::open(scene).expect("the scene opens");
            assert!(film.count >= 72, "{scene:?} has {} pictures", film.count);
            let mut picture = Vec::new();
            film.at(scene.start(), &mut picture);
            assert_eq!(picture.len(), PICTURE);
            let light = |from: usize, to: usize| -> u64 {
                picture
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(at, _)| (from..to).contains(&(at % WIDE)))
                    .map(|(_, point)| point.iter().map(|part| u64::from(*part)).sum::<u64>())
                    .sum()
            };
            assert!(light(WIDE / 2, WIDE) > light(0, WIDE / 2), "{scene:?}");
        }
    }

    #[test]
    fn the_loop_has_no_end() {
        let film = Film::open(Scene::Horizon).expect("the scene opens");
        let (mut first, mut again) = (Vec::new(), Vec::new());
        film.at(0., &mut first);
        film.at(Scene::Horizon.turn(), &mut again);
        assert_eq!(first, again);
    }
}
