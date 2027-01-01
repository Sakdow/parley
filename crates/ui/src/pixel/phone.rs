//! The phone of Remote Control: it is off, it looks for the Claude app, or its bars are lit.

use super::{Bitmap, Drawn, Next, Now, ink};
use std::time::Duration;

const HIGH: usize = 16;
const ALONE: usize = 10;
const WITH_BARS: usize = 20;
/// The steps of the bars in one second while the phone looks for the app.
const PACE: f32 = 5.;
/// Where each bar starts, and its height.
const BARS: [(i32, i32); 3] = [(12, 4), (15, 8), (18, 12)];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Off,
    Connecting,
    On,
}

pub struct Phone;

impl Drawn for Phone {
    type Facts = Link;

    fn new(_: &Link) -> Self {
        Self
    }

    fn size(link: &Link) -> (usize, usize) {
        (if *link == Link::Off { ALONE } else { WITH_BARS }, HIGH)
    }

    fn draw(&mut self, link: &Link, now: &Now, out: &mut Bitmap) -> Next {
        let strong = ink(now.colors.text_strong);
        let body = if *link == Link::On { strong } else { ink(now.colors.text_soft) };
        for (x, y, width, height) in [(1, 1, 8, 2), (1, 13, 8, 2), (0, 2, 2, 12), (8, 2, 2, 12), (4, 10, 2, 2)] {
            out.fill(x, y, width, height, body, 1.);
        }
        if *link == Link::Off {
            return Next::Still;
        }
        let lit = (now.t * PACE) as usize % (BARS.len() + 1);
        for (at, ((x, height), own)) in BARS.into_iter().zip([1., 0.6, 0.3]).enumerate() {
            let light = match link {
                Link::On => own,
                _ if now.still => 0.6,
                _ if at < lit => 1.,
                _ => 0.15,
            };
            out.fill(x, HIGH as i32 - 2 - height, 2, height, strong, light);
        }
        match link {
            Link::Connecting => Next::After(Duration::from_secs_f32(1. / PACE)),
            _ => Next::Still,
        }
    }
}
