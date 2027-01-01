//! The coin beside the amount that the credits of the account paid.

use super::{Bitmap, Drawn, Next, Now, ink};

const SIDE: usize = 10;
/// The seconds of a turn of the coin.
const TURN: f32 = 0.9;

/// It turns when the amount changes.
pub struct Coin {
    was: u64,
    turned: Option<f32>,
}

impl Drawn for Coin {
    /// The amount.
    type Facts = u64;

    fn new(amount: &u64) -> Self {
        Self { was: *amount, turned: None }
    }

    fn size(_: &u64) -> (usize, usize) {
        (SIDE, SIDE)
    }

    fn draw(&mut self, amount: &u64, now: &Now, out: &mut Bitmap) -> Next {
        if *amount != self.was {
            (self.was, self.turned) = (*amount, Some(now.t));
        }
        self.turned = self.turned.filter(|at| !now.still && now.t - at < TURN);
        let face = self.turned.map_or(1., |at| ((now.t - at) * 7.).cos().abs());
        let half = ((face * 5.).round() as i32).max(1);
        let color = ink(now.colors.text_strong);
        for row in 0..5 {
            let half = if row == 0 || row == 4 { half - 2 } else { half };
            for x in 5 - half..5 + half {
                let is_hole = half > 3 && (4..6).contains(&x) && (1..4).contains(&row);
                if !is_hole {
                    out.fill(x, row * 2, 1, 2, color, 1.);
                }
            }
        }
        if self.turned.is_some() { Next::SMOOTH } else { Next::Still }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Edition, Palette};

    #[test]
    fn the_coin_turns_one_time_for_each_new_amount() {
        let now = |t: f32, still: bool| Now {
            t,
            dt: 0.1,
            still,
            dark: true,
            colors: Palette::dark(),
            edition: Edition::Release,
            mouse: None,
            hover: false,
            away: false,
        };
        let mut coin = Coin::new(&10);
        let mut draw = |amount: u64, now: Now| coin.draw(&amount, &now, &mut Bitmap::new(SIDE, SIDE));
        assert_eq!(draw(10, now(1., false)), Next::Still);
        assert_eq!(draw(12, now(2., false)), Next::SMOOTH);
        assert_eq!(draw(12, now(2. + TURN, false)), Next::Still);
        assert_eq!(draw(14, now(4., true)), Next::Still);
    }
}
