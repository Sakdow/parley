//! A scene on a dark window: a point is lit or black, and the mean of the light stays the one of the picture.

use super::{Bitmap, bitmap::FINE, film};
use std::sync::LazyLock;

/// For each light: the count of the 64 steps of the screen that it lights, and the strength that a lit point gets.
static STEPS: LazyLock<[(u8, f32); 256]> = LazyLock::new(|| {
    std::array::from_fn(|light| {
        // A light under this one is the dust of the picture file.
        if light < 5 {
            return (0, 0.);
        }
        let part = ((light as f32 / 255.).powf(0.42) * 1.04).min(1.);
        ((part * 64. - 0.5).ceil() as u8, 1. / part)
    })
});
static UNDER_NAME: LazyLock<[f32; film::WIDE]> = LazyLock::new(|| std::array::from_fn(film::under_name));

/// Draws a picture at the right of the surface. What it does not cover is black.
pub fn paint(out: &mut Bitmap, picture: &[u8]) {
    let (width, height) = (out.width(), out.height().min(film::HIGH));
    let shift = width as i32 - film::WIDE as i32;
    let steps = &*STEPS;
    for (y, line) in out.data_mut().chunks_exact_mut((width * 4).max(1)).enumerate().take(height) {
        for (column, point) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            point.copy_from_slice(&[0, 0, 0, 255]);
            let Ok(x) = usize::try_from(column as i32 - shift) else { continue };
            let at = (y * film::WIDE + x) * 3;
            let color: [f32; 3] = std::array::from_fn(|part| f32::from(picture[at + part]) * UNDER_NAME[x]);
            let top = color[0].max(color[1]).max(color[2]);
            let (lit, strength) = steps[top as usize];
            if FINE[(y & 7) * 8 + (x & 7)] < lit {
                for (out, part) in point.iter_mut().zip(color) {
                    *out = (part * strength).min(255.) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dark_stays_black_and_the_light_is_whole() {
        let mut out = Bitmap::new(film::WIDE, film::HIGH);
        paint(&mut out, &vec![2; film::WIDE * film::HIGH * 3]);
        assert!(out.data().as_chunks::<4>().0.iter().all(|point| *point == [0, 0, 0, 255]));
        paint(&mut out, &vec![255; film::WIDE * film::HIGH * 3]);
        assert!(out.data().as_chunks::<4>().0.iter().skip(200).take(60).all(|point| point[0] > 230));
    }
}
