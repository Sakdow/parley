//! A scene on a light window. The subject keeps its colors, and it has a place of its own for the day: a pond, a bright
//! sea, a meadow, a sky, a dawn. The place is a few tones with a screen of points between them.

use super::{Bitmap, Ink, Scene, film, fine, noise, rough, smooth};
use film::{HIGH, WIDE};
use std::sync::LazyLock;

/// The pictures of a place in one second. It moves slowly, so one picture serves some frames.
const PACE: f32 = 12.;

struct Place {
    /// From the paper under the name to the deepest tone.
    tones: [Ink; 5],
    /// The light from which the subject starts to show, and the one from which it is whole.
    cut: (f32, f32),
    /// The least light of the subject on the paper.
    low: f32,
    /// How much the subject goes toward the paper.
    soft: f32,
    /// Where the subject starts to show from the left, and where it is whole.
    edge: Option<(f32, f32)>,
    /// The shadow of the subject: its move to the right and down, and its depth.
    shade: Option<(usize, usize, f32)>,
}

static KOI: Place = Place {
    tones: [[0xf3, 0xf8, 0xf7], [0xdf, 0xf0, 0xee], [0xbf, 0xe3, 0xe0], [0x98, 0xd2, 0xd0], [0x74, 0xbc, 0xbf]],
    cut: (16., 60.),
    low: 112.,
    soft: 0.,
    edge: Some((92., 140.)),
    shade: Some((7, 9, 0.24)),
};
static JELLYFISH: Place = Place {
    tones: [[0xf4, 0xf8, 0xfc], [0xdc, 0xed, 0xf9], [0xb9, 0xdc, 0xf3], [0x92, 0xc6, 0xea], [0x6f, 0xb0, 0xe0]],
    cut: (26., 92.),
    low: 108.,
    soft: 0.,
    edge: Some((70., 120.)),
    shade: None,
};
static BUTTERFLY: Place = Place {
    tones: [[0xf8, 0xf8, 0xf3], [0xed, 0xf2, 0xe0], [0xd8, 0xe6, 0xc1], [0xbc, 0xd5, 0x9f], [0x9c, 0xc0, 0x83]],
    cut: (14., 58.),
    low: 92.,
    soft: 0.,
    edge: None,
    shade: None,
};
static PLANET: Place = Place {
    tones: [[0xf5, 0xf8, 0xfc], [0xe3, 0xee, 0xf9], [0xc6, 0xde, 0xf4], [0xa4, 0xca, 0xed], [0x83, 0xb5, 0xe4]],
    cut: (11., 46.),
    low: 92.,
    soft: 0.,
    edge: None,
    shade: None,
};
static HORIZON: Place = Place {
    tones: [[0xfb, 0xf8, 0xf3], [0xfd, 0xf0, 0xe1], [0xfb, 0xdf, 0xcc], [0xf6, 0xc9, 0xc0], [0xe3, 0xb6, 0xc6]],
    cut: (8., 120.),
    low: 176.,
    soft: 0.42,
    edge: None,
    shade: None,
};

impl Scene {
    fn place(self) -> &'static Place {
        match self {
            Self::Planet => &PLANET,
            Self::Koi => &KOI,
            Self::Jellyfish => &JELLYFISH,
            Self::Butterfly => &BUTTERFLY,
            Self::Horizon => &HORIZON,
        }
    }

    /// The paper of a light banner under the name of the workspace.
    pub(super) fn paper(self) -> Ink {
        self.place().tones[0]
    }

    /// The depth of the place at a point, from 0 (paper) to 1.
    fn depth(self, x: f32, y: f32, t: f32) -> f32 {
        match self {
            Self::Koi => {
                let one = noise(x * 0.045 + t * 0.16, y * 0.075 - t * 0.1);
                let two = noise(x * 0.05 - t * 0.13 + 9., y * 0.08 + t * 0.12 + 4.);
                // The light lines on the ground of a pond.
                let web = (1. - (one - two).abs() * 2.1).powi(9).clamp(0., 1.);
                0.36 + y * 0.0034 + 0.16 * rough(x * 0.02, y * 0.03 + t * 0.05) - 0.62 * web
            }
            Self::Jellyfish => {
                let slant = x + y * 0.62;
                let ray = (slant * 0.052 + (t * 0.35).sin() * 1.4).sin() * (slant * 0.021 - t * 0.22).sin();
                let ray = (0.5 + 0.5 * ray).clamp(0., 1.).powi(2);
                0.12 + y * 0.0074 - 0.24 * ray * (1. - y / 110.) + 0.06 * noise(x * 0.05, y * 0.05 + t * 0.2)
            }
            Self::Butterfly => {
                const SPOTS: [(f32, f32, f32); 5] =
                    [(150., 20., 26.), (196., 66., 20.), (246., 26., 30.), (118., 60., 17.), (226., 80., 15.)];
                let spots = SPOTS.iter().enumerate().map(|(at, (left, top, radius))| {
                    let at = at as f32;
                    let (left, top) = (left + (t * 0.3 + at * 2.).sin() * 5., top + (t * 0.24 + at).cos() * 3.);
                    0.26 * smooth(0., 0.16, (1. - (x - left).hypot(y - top) / radius).clamp(0., 1.))
                });
                0.2 + y * 0.004 + 0.2 * rough(x * 0.016 + t * 0.03, y * 0.024) - spots.sum::<f32>()
            }
            Self::Planet => 0.74 - y * 0.0056 - 0.95 * smooth(0.5, 0.78, rough(x * 0.018 - t * 0.035, y * 0.055 + 3.)),
            Self::Horizon => {
                0.02 + 0.62 * smooth(96., 262., x) * (0.42 + 0.58 * y / 84.)
                    + 0.05 * noise(x * 0.03 + t * 0.1, y * 0.04)
            }
        }
    }
}

static LIFT: LazyLock<[f32; 256]> = LazyLock::new(|| std::array::from_fn(|light| (light as f32 / 255.).powf(0.55)));

/// The place of a scene at a moment.
pub struct Ground {
    scene: Scene,
    beat: i32,
    depth: Vec<f32>,
}

impl Ground {
    pub fn new(scene: Scene, t: f32) -> Self {
        let mut ground = Self { scene, beat: i32::MIN, depth: vec![0.; WIDE * HIGH] };
        ground.turn_to(scene, t);
        ground
    }

    pub fn turn_to(&mut self, scene: Scene, t: f32) {
        let beat = (t * PACE).floor() as i32;
        if self.scene == scene && self.beat == beat {
            return;
        }
        (self.scene, self.beat) = (scene, beat);
        let t = beat as f32 / PACE;
        for (at, depth) in self.depth.iter_mut().enumerate() {
            let (x, y) = ((at % WIDE) as f32, (at / WIDE) as f32);
            *depth = scene.depth(x, y, t) * smooth(58., 158., x);
        }
    }
}

fn top_of(picture: &[u8], x: usize, y: usize) -> u8 {
    let at = (y * WIDE + x) * 3;
    picture[at].max(picture[at + 1]).max(picture[at + 2])
}

/// A lone point is dust, not a part of the subject.
fn has_kin(picture: &[u8], x: usize, y: usize, low: f32) -> bool {
    let lit = |x: usize, y: usize| u8::from(f32::from(top_of(picture, x, y)) > low);
    let left = if x > 0 { lit(x - 1, y) } else { 0 };
    let right = if x + 1 < WIDE { lit(x + 1, y) } else { 0 };
    let above = if y > 0 { lit(x, y - 1) } else { 0 };
    let below = if y + 1 < HIGH { lit(x, y + 1) } else { 0 };
    left + right + above + below > 1
}

/// Draws a picture on its place at the right of the surface. What it does not cover is paper.
pub fn paint(out: &mut Bitmap, picture: &[u8], ground: &Ground) {
    let place = ground.scene.place();
    let (width, height) = (out.width(), out.height().min(HIGH));
    let shift = width as i32 - WIDE as i32;
    let last = place.tones.len() - 1;
    for (y, line) in out.data_mut().chunks_exact_mut((width * 4).max(1)).enumerate().take(height) {
        for (column, point) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            point[3] = 255;
            let Ok(x) = usize::try_from(column as i32 - shift) else {
                point[..3].copy_from_slice(&place.tones[0]);
                continue;
            };
            let step = fine(x as i32, y as i32);
            let mut depth = ground.depth[y * WIDE + x];
            if let Some((right, down, dark)) = place.shade
                && x >= right
                && y >= down
            {
                depth += dark * smooth(18., 70., f32::from(top_of(picture, x - right, y - down)));
            }
            let part = depth.clamp(0., 1.) * last as f32;
            let tone = (part as usize).min(last - 1);
            let mut color = place.tones[if part - tone as f32 > step { tone + 1 } else { tone }];
            let top = top_of(picture, x, y);
            let light = f32::from(top);
            if light > place.cut.0 {
                let edge = place.edge.map_or(1., |(from, to)| smooth(from, to, x as f32));
                let shown = smooth(place.cut.0, place.cut.1, light) * edge;
                if shown > step * 0.98 && has_kin(picture, x, y, place.cut.0) {
                    let gain = (place.low + (255. - place.low) * LIFT[usize::from(top)]) / light;
                    let at = (y * WIDE + x) * 3;
                    let toward = [255., 250., 246.];
                    color = std::array::from_fn(|part| {
                        let own = (f32::from(picture[at + part]) * gain).min(255.);
                        (own + (toward[part] - own) * place.soft).clamp(0., 255.) as u8
                    });
                }
            }
            point[..3].copy_from_slice(&color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_sits_on_paper() {
        let mut out = Bitmap::new(WIDE, HIGH);
        for scene in Scene::ALL {
            paint(&mut out, &vec![0; WIDE * HIGH * 3], &Ground::new(scene, 1.));
            let paper = scene.paper();
            let under = out.data().as_chunks::<4>().0.iter().enumerate().filter(|(at, _)| at % WIDE < 58);
            assert!(under.clone().all(|(_, point)| point[..3] == paper), "{scene:?}");
        }
    }

    #[test]
    fn a_lone_point_is_dust() {
        let mut picture = vec![0; WIDE * HIGH * 3];
        let mut light = |x: usize, y: usize| picture[(y * WIDE + x) * 3] = 200;
        light(200, 40);
        light(100, 20);
        light(101, 20);
        light(100, 21);
        assert!(!has_kin(&picture, 200, 40, 16.));
        assert!(has_kin(&picture, 100, 20, 16.));
    }
}
