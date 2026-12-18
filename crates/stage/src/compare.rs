use anyhow::{Context as _, Result, bail};
use image::{Rgba, RgbaImage};
use std::path::Path;

/// A pixel differs if one of its channels moves by more than this value. The drivers of two computers
/// do not round the same way.
const CHANNEL: u8 = 12;
/// The share of the pixels that can differ.
const SHARE: f64 = 0.002;

pub struct Difference {
    pub share: f64,
    /// The pixels that differ are red.
    pub image: RgbaImage,
}

pub fn compare(wanted: &RgbaImage, found: &RgbaImage) -> Option<Difference> {
    if wanted.dimensions() != found.dimensions() {
        return None;
    }
    let mut image = found.clone();
    let mut count = 0u64;
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let other = wanted.get_pixel(x, y);
        if pixel.0.iter().zip(other.0).any(|(a, b)| a.abs_diff(b) > CHANNEL) {
            count += 1;
            *pixel = Rgba([255, 0, 60, 255]);
        } else {
            pixel.0.iter_mut().take(3).for_each(|channel| *channel /= 3);
        }
    }
    let total = u64::from(wanted.width()) * u64::from(wanted.height());
    Some(Difference { share: count as f64 / total as f64, image })
}

/// Compares a screen with its saved image. `APP_IMAGES=write` saves the new image.
pub fn check_image(saved: &Path, found: &RgbaImage, out: &Path) -> Result<()> {
    if std::env::var("APP_IMAGES").is_ok_and(|value| value == "write") || !saved.exists() {
        if let Some(folder) = saved.parent() {
            std::fs::create_dir_all(folder)?;
        }
        return found.save(saved).context("cannot save the image");
    }
    let wanted = image::open(saved)?.into_rgba8();
    let name = saved.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    std::fs::create_dir_all(out)?;
    let Some(difference) = compare(&wanted, found) else {
        found.save(out.join(format!("{name}.png")))?;
        bail!("{name}: the size of the image changed");
    };
    if difference.share > SHARE {
        found.save(out.join(format!("{name}.png")))?;
        difference.image.save(out.join(format!("{name}.diff.png")))?;
        bail!(
            "{name}: {:.2}% of the pixels differ. Read {}. If the change is wanted, run ./dev images",
            difference.share * 100.,
            out.join(format!("{name}.diff.png")).display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_change_of_color_is_not_a_difference() {
        let one = RgbaImage::from_pixel(10, 10, Rgba([100, 100, 100, 255]));
        let mut two = RgbaImage::from_pixel(10, 10, Rgba([104, 100, 98, 255]));
        assert_eq!(compare(&one, &two).unwrap().share, 0.);
        two.put_pixel(3, 3, Rgba([200, 0, 0, 255]));
        assert_eq!(compare(&one, &two).unwrap().share, 0.01);
        assert!(compare(&one, &RgbaImage::new(5, 5)).is_none());
    }
}
