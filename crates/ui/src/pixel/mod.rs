//! Drawings made of points: the owl, the sign of Claude at work, the scenes of the banners. A point is a whole pixel of
//! the page and never moves by a part of one, so the drawing stays sharp.
//!
//! A drawing implements [`Drawn`], and a page shows it with [`Points`].

mod banner;
mod beat;
mod bitmap;
mod branch;
mod carry;
mod change;
mod coin;
mod creature;
mod dash;
mod day;
mod develop;
mod engine;
mod fill;
mod film;
mod gauge;
mod goes;
mod launch;
mod letter;
mod look;
mod night;
pub mod owl;
mod phone;
mod play;
mod reads;
mod sky;
mod squares;
mod stem;
pub mod tick;
mod view;

pub use banner::{Back, Banner, BannerFacts, back_of};
pub use beat::{Beat, BeatFacts};
pub use bitmap::{Bitmap, Ink, blend, coarse, fine, front, hash, ink, mix, noise, rough, smooth};
pub use branch::{BRANCH, Branch, BranchFacts, JOINS};
pub use carry::{drop_floor, drop_halo, drop_zone};
pub use change::{SPACE_TURNS, Sheet, THEME_TURNS, ThemePoints, space_points, theme_points};
pub use coin::Coin;
pub use creature::{Creature, CreatureFacts, CreatureMood, burst};
pub use dash::Dashes;
pub use develop::{Develop, DevelopFacts, HIGH as SHOT_HIGH, Progress, Shot, WIDE as SHOT_WIDE};
pub use engine::{EngineFacts, EngineRing};
pub use fill::{COLORS, FillFacts, FillStep, Filling, READS};
pub use film::{HIGH as BANNER_HIGH, Scene, WIDE as BANNER_WIDE};
pub use gauge::{Drain, DrainFacts, Gauge, GaugeFacts, Limit, NightSea};
pub use goes::{PACKS, answer_dot, packs_into};
pub use launch::{HOME, Landed, Launch};
pub use letter::{letter, word};
pub use look::{Lit, Miniature};
pub use phone::{Link, Phone};
pub use play::Play;
pub use reads::{TextLine, reads_again};
pub(crate) use sky::keep_spot;
pub use sky::{Cover, Painter, cover, letters, packet, placed, ring, run, sky, spot, spot_of, toss, veil};
pub use squares::{TestFacts, TestSquares};
pub use stem::{STEM_JOINS, STEM_LINE, STEM_MIDDLE, Stem, StemLight, StemRow, stem};
pub use view::{Drawn, Next, Now, Points};
