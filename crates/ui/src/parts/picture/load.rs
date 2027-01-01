//! From the bytes of an image to the pixels that the graphics card takes. All of it runs on the background pool.

use super::{PictureSource, svg::SafeSvg};
use anyhow::{Context as _, Result, bail};
use gif::{ColorOutput, DecodeOptions, Decoder, DisposalMethod, MemoryLimit, Repeat};
use gpui_kit::{App, Asset, Pixels, RenderImage, Size, px, size};
use image::{DynamicImage, Frame, ImageDecoder as _, ImageFormat, ImageReader, RgbaImage, imageops};
use std::{io::Cursor, num::NonZeroU64, path::Path, sync::Arc, time::Duration};

/// All the graphics cards that the window supports accept an image of this side.
pub const SIDE: u32 = 8192;
/// The pixels of one image, 64 MB.
pub const PIXELS: u64 = 16 << 20;
/// Below this side, the graphics card alone makes an image smaller without a visible loss.
const SMALLEST: u32 = 256;
/// The time of a frame that asks for none. The browsers do the same.
const PAUSE: Duration = Duration::from_millis(100);
const SHORTEST: Duration = Duration::from_millis(20);
/// The pixels for each point of a drawing that a workspace shows. Its frame can zoom it.
const SHARP: f32 = 2.;

pub struct Loaded {
    pub image: Arc<RenderImage>,
    pub size: Size<Pixels>,
    /// The page behind the image shows through it.
    pub is_clear: bool,
    /// The image is a drawing, so another scale of the screen needs other pixels.
    pub is_drawing: bool,
    pub film: Option<Film>,
    /// The time of the first frame of the film.
    pub pause: Duration,
}

#[tracing::instrument(name = "picture", skip_all)]
pub fn open(source: &PictureSource, scale: f32) -> Result<Loaded> {
    match source {
        PictureSource::Svg(text) => drawing(text.as_bytes(), scale),
        PictureSource::File { path, .. } => {
            // rules: allow(frame) a task of the background pool reads the file.
            let bytes: Arc<[u8]> = std::fs::read(path)?.into();
            match image::guess_format(&bytes) {
                Ok(ImageFormat::Gif) => film(bytes),
                Ok(format) => still(&bytes, format),
                Err(_) => drawing(&bytes, scale),
            }
        }
    }
}

fn loaded(pixels: RgbaImage, size: Size<Pixels>) -> Loaded {
    let is_clear = pixels.pixels().any(|pixel| pixel.0[3] < u8::MAX);
    let image = Arc::new(with_levels(pixels));
    Loaded { image, size, is_clear, is_drawing: false, film: None, pause: PAUSE }
}

fn own_size(pixels: &RgbaImage) -> Size<Pixels> {
    size(px(pixels.width() as f32), px(pixels.height() as f32))
}

fn drawing(bytes: &[u8], scale: f32) -> Result<Loaded> {
    let drawing = SafeSvg::parse(bytes)?;
    Ok(Loaded { is_drawing: true, ..loaded(drawing.pixels(scale)?, drawing.size()) })
}

fn still(bytes: &[u8], format: ImageFormat) -> Result<Loaded> {
    let pixels = still_pixels(bytes, format)?;
    let size = own_size(&pixels);
    Ok(loaded(pixels, size))
}

fn still_pixels(bytes: &[u8], format: ImageFormat) -> Result<RgbaImage> {
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format).into_decoder()?;
    let turned = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(turned);
    Ok(image.into_rgba8())
}

/// The pixels of an image that the user gives, or of its first frame.
#[tracing::instrument(name = "picture.pixels", skip_all)]
pub fn pixels(path: &Path) -> Result<RgbaImage> {
    // rules: allow(frame) a task of the background pool reads the file.
    let bytes: Arc<[u8]> = std::fs::read(path)?.into();
    match image::guess_format(&bytes) {
        Ok(ImageFormat::Gif) => Ok(Film::new(bytes)?.advance().context("the image has no frame")?.0),
        Ok(format) => {
            let (width, height) = ImageReader::with_format(Cursor::new(&bytes), format).into_dimensions()?;
            if u64::from(width) * u64::from(height) > PIXELS * 4 {
                bail!("the image has {width} × {height} pixels");
            }
            still_pixels(&bytes, format)
        }
        Err(_) => SafeSvg::parse(&bytes)?.pixels(SHARP),
    }
}

fn film(bytes: Arc<[u8]>) -> Result<Loaded> {
    let mut film = Film::new(bytes)?;
    let (pixels, pause) = film.advance().context("the image has no frame")?;
    let size = own_size(&pixels);
    Ok(Loaded { film: Some(film), pause, ..loaded(pixels, size) })
}

/// An image and its halves. The graphics card reads four pixels for each one that it draws, so it needs an image that is
/// less than two times too large.
pub fn with_levels(mut pixels: RgbaImage) -> RenderImage {
    let mut levels = Vec::new();
    loop {
        let (width, height) = pixels.dimensions();
        let next = (width.min(height) > 1 && width.max(height) > SMALLEST).then(|| half(&pixels));
        if width.max(height) <= SIDE {
            levels.push(frame(pixels));
        }
        let Some(next) = next else { return RenderImage::new(levels) };
        pixels = next;
    }
}

/// The graphics card wants the blue first.
pub fn frame(mut pixels: RgbaImage) -> Frame {
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Frame::new(pixels)
}

/// The smallest level that has at least one pixel for each one of the screen.
pub fn level(image: &RenderImage, width: f32) -> usize {
    let levels = 0..image.frame_count();
    levels.rev().find(|level| image.size(*level).width.0 as f32 >= width.floor()).unwrap_or(0)
}

/// Each color counts as much as its pixel shows: the color under a clear pixel does not come out on the edges.
fn half(pixels: &RgbaImage) -> RgbaImage {
    let (width, height) = ((pixels.width() / 2).max(1), (pixels.height() / 2).max(1));
    let rows: Vec<&[u8]> = pixels.as_raw().chunks_exact(pixels.width() as usize * 4).collect();
    let mut out = Vec::with_capacity(width as usize * height as usize * 4);
    for pair in rows.chunks(2).take(height as usize) {
        let (Some(top), Some(bottom)) = (pair.first(), pair.last()) else { continue };
        for (top, bottom) in top.chunks(8).zip(bottom.chunks(8)).take(width as usize) {
            let (mut colors, mut alphas, mut count) = ([0_u32; 3], 0, 0);
            for [red, green, blue, alpha] in top.as_chunks().0.iter().chain(bottom.as_chunks().0).copied() {
                let alpha = u32::from(alpha);
                for (sum, color) in colors.iter_mut().zip([red, green, blue]) {
                    *sum += u32::from(color) * alpha;
                }
                alphas += alpha;
                count += 1;
            }
            let mean = |sum: u32, of: u32| (sum + of / 2).checked_div(of).unwrap_or_default() as u8;
            out.extend(colors.map(|color| mean(color, alphas)));
            out.push(mean(alphas, count));
        }
    }
    RgbaImage::from_raw(width, height, out).unwrap_or_default()
}

/// The frames of a GIF, one at a time: all of them in the memory would take a hundred times the size of the file.
pub struct Film {
    bytes: Arc<[u8]>,
    decoder: Decoder<Cursor<Arc<[u8]>>>,
    page: RgbaImage,
    leaves: Leaves,
    /// The frames since the start, and the times that the film started again.
    frames: usize,
    turns: u16,
}

/// What the next frame finds under it.
enum Leaves {
    Itself,
    Hole { at: (i64, i64), size: (u32, u32) },
    Page(RgbaImage),
}

fn decoder(bytes: &Arc<[u8]>) -> Result<Decoder<Cursor<Arc<[u8]>>>> {
    let mut options = DecodeOptions::new();
    options.set_color_output(ColorOutput::RGBA);
    options.set_memory_limit(NonZeroU64::new(PIXELS * 4).map_or(MemoryLimit::Unlimited, MemoryLimit::Bytes));
    Ok(options.read_info(Cursor::new(bytes.clone()))?)
}

impl Film {
    fn new(bytes: Arc<[u8]>) -> Result<Self> {
        let decoder = decoder(&bytes)?;
        let (width, height) = (u32::from(decoder.width()), u32::from(decoder.height()));
        if width * height == 0 || u64::from(width) * u64::from(height) > PIXELS {
            bail!("the image has {width} × {height} pixels");
        }
        let page = RgbaImage::new(width, height);
        Ok(Self { bytes, decoder, page, leaves: Leaves::Itself, frames: 0, turns: 0 })
    }

    /// The next frame and its time. `None` after the last turn, and for a film of one frame.
    pub fn advance(&mut self) -> Option<(RgbaImage, Duration)> {
        if let Some(frame) = self.frame() {
            return Some(frame);
        }
        let again = match self.decoder.repeat() {
            Repeat::Infinite => true,
            Repeat::Finite(turns) => self.turns < turns,
        };
        if self.frames < 2 || !again {
            return None;
        }
        self.decoder = decoder(&self.bytes).ok()?;
        self.page.fill(0);
        self.leaves = Leaves::Itself;
        self.frames = 0;
        self.turns = self.turns.saturating_add(1);
        self.frame()
    }

    /// `None` at the end. A damaged part is an end too.
    fn frame(&mut self) -> Option<(RgbaImage, Duration)> {
        let frame = self.decoder.read_next_frame().ok()??;
        let at = (i64::from(frame.left), i64::from(frame.top));
        let size = (u32::from(frame.width), u32::from(frame.height));
        let (dispose, delay) = (frame.dispose, frame.delay);
        let pixels = RgbaImage::from_raw(size.0, size.1, frame.buffer.to_vec())?;
        match std::mem::replace(&mut self.leaves, Leaves::Itself) {
            Leaves::Itself => {}
            Leaves::Hole { at, size } => {
                imageops::replace(&mut self.page, &RgbaImage::new(size.0, size.1), at.0, at.1);
            }
            Leaves::Page(page) => self.page = page,
        }
        self.leaves = match dispose {
            DisposalMethod::Any | DisposalMethod::Keep => Leaves::Itself,
            DisposalMethod::Background => Leaves::Hole { at, size },
            DisposalMethod::Previous => Leaves::Page(self.page.clone()),
        };
        imageops::overlay(&mut self.page, &pixels, at.0, at.1);
        self.frames += 1;
        let pause = Duration::from_millis(u64::from(delay) * 10);
        Some((self.page.clone(), if pause < SHORTEST { PAUSE } else { pause }))
    }
}

/// An image that the user chose for a workspace. The windows keep it for as long as they run.
pub enum UserPicture {}

impl Asset for UserPicture {
    type Source = Arc<Path>;
    type Output = Option<Arc<RenderImage>>;

    fn load(path: Arc<Path>, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        user_picture(path)
    }
}

async fn user_picture(path: Arc<Path>) -> Option<Arc<RenderImage>> {
    let loaded = open(&PictureSource::File { path, version: "".into() }, SHARP);
    let loaded = loaded.inspect_err(|error| tracing::warn!(%error, "an image of a workspace is not readable"));
    Some(loaded.ok()?.image)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gif::{Encoder, Frame as Part};
    use image::Rgba;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const CLEAR: [u8; 4] = [0, 0, 0, 0];

    fn part(left: u16, side: u16, color: [u8; 4], delay: u16, dispose: DisposalMethod) -> Part<'static> {
        let mut pixels: Vec<u8> = color.repeat(usize::from(side) * usize::from(side));
        Part { left, delay, dispose, ..Part::from_rgba(side, side, &mut pixels) }
    }

    fn movie(repeat: Option<Repeat>, parts: &[Part]) -> Film {
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, 4, 4, &[]).unwrap();
        if let Some(repeat) = repeat {
            encoder.set_repeat(repeat).unwrap();
        }
        parts.iter().for_each(|part| encoder.write_frame(part).unwrap());
        drop(encoder);
        Film::new(bytes.into()).unwrap()
    }

    fn corners(pixels: &RgbaImage) -> ([u8; 4], [u8; 4]) {
        (pixels.get_pixel(0, 0).0, pixels.get_pixel(3, 0).0)
    }

    #[test]
    fn a_frame_changes_what_the_one_before_it_leaves() {
        use DisposalMethod::{Background, Keep, Previous};
        let parts = [part(0, 4, RED, 5, Keep), part(3, 1, BLUE, 0, Previous), part(0, 1, BLUE, 5, Background)];
        let mut film = movie(None, &[parts[0].clone(), parts[1].clone(), parts[2].clone(), part(3, 1, BLUE, 5, Keep)]);
        let mut seen = Vec::new();
        while let Some((page, pause)) = film.advance() {
            seen.push((corners(&page), pause.as_millis()));
        }
        let expected = [((RED, RED), 50), ((RED, BLUE), 100), ((BLUE, RED), 50), ((CLEAR, BLUE), 50)];
        assert_eq!(seen, expected, "it plays one time, and a frame without a time stays 100 ms");
    }

    #[test]
    fn a_film_turns_as_many_times_as_it_asks() {
        let parts = || [part(0, 4, RED, 5, DisposalMethod::Keep), part(0, 4, BLUE, 5, DisposalMethod::Keep)];
        let count = |repeat| {
            let mut film = movie(repeat, &parts());
            std::iter::from_fn(|| film.advance()).take(20).count()
        };
        assert_eq!(count(None), 2);
        assert_eq!(count(Some(Repeat::Finite(2))), 6);
        assert_eq!(count(Some(Repeat::Infinite)), 20);
        let mut one = movie(Some(Repeat::Infinite), &parts()[..1]);
        assert!(one.advance().is_some() && one.advance().is_none(), "one frame does not move");
    }

    #[test]
    fn each_level_is_half_of_the_one_before() {
        let image = with_levels(RgbaImage::from_pixel(1000, 600, Rgba(RED)));
        let sizes: Vec<_> = (0..image.frame_count()).map(|level| image.size(level).width.0).collect();
        assert_eq!(sizes, [1000, 500, 250]);
        assert_eq!(image.as_bytes(2).unwrap()[..4], [0, 0, 255, 255], "blue is the first byte");
        assert_eq!([1000., 700., 500.4, 300., 10.].map(|width| level(&image, width)), [0, 0, 1, 1, 2]);
        let wide = with_levels(RgbaImage::new(9000, 2));
        assert_eq!(wide.size(0).width.0, 4500, "the graphics card refuses a longer side");
    }

    #[test]
    fn a_clear_pixel_gives_no_color() {
        let mut pixels = RgbaImage::from_pixel(2, 2, Rgba([0, 255, 0, 0]));
        pixels.put_pixel(0, 0, Rgba(RED));
        assert_eq!(half(&pixels).get_pixel(0, 0).0, [255, 0, 0, 64]);
        assert_eq!(half(&RgbaImage::from_pixel(3, 1, Rgba(BLUE))).dimensions(), (1, 1));
    }

    #[test]
    fn a_source_is_read_from_its_bytes() {
        let place = tempfile::tempdir().unwrap();
        let read = |name: &str, bytes: &[u8]| {
            let path = place.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            open(&PictureSource::File { path: path.into(), version: "1".into() }, 2.)
        };
        let mut png = Cursor::new(Vec::new());
        RgbaImage::from_pixel(30, 20, Rgba(RED)).write_to(&mut png, ImageFormat::Png).unwrap();
        let image = read("a.gif", png.get_ref()).unwrap();
        assert_eq!((image.size, image.is_clear, image.is_drawing), (size(px(30.), px(20.)), false, false));
        let text = br#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20"/>"#;
        let drawing = read("a.png", text).unwrap();
        assert_eq!((drawing.size, drawing.is_clear, drawing.is_drawing), (size(px(30.), px(20.)), true, true));
        assert_eq!(drawing.image.size(0).width.0, 60);
        assert!(read("b.png", &png.get_ref()[..60]).is_err());
        assert!(read("c.png", b"").is_err());
    }
}
