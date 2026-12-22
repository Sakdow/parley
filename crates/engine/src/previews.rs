//! What a window needs to show an image of a repository: its kind and its size. An image that is too large for the memory
//! of a window or for the graphics card gets a smaller copy in the folder of the engine.

use crate::{failed, files};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, metadata::Orientation};
use protocol::{ImageInfo, ImageKind, Refusal, RefusalCode};
use std::{
    fs,
    io::{self, Cursor, ErrorKind},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// The largest file of an image. A picture without compression is often larger than any text.
const LARGEST: u64 = 128 << 20;
/// All the graphics cards that the window supports accept an image of this side.
const SIDE: u32 = 8192;
/// A window keeps the pixels of an image in its memory and in the one of the graphics card, 64 MB in each.
const PIXELS: u64 = 16 << 20;
/// The memory that the engine takes for one moment to make a copy.
const DECODED: u64 = 512 << 20;
/// All the copies together, and the time that one stays after its last use.
const COPIES: u64 = 256 << 20;
const AGE: Duration = Duration::from_secs(7 * 24 * 3600);

pub fn folder(state: &Path) -> PathBuf {
    state.join("previews")
}

/// The largest file that the engine reads for this name.
pub fn largest(path: &str) -> u64 {
    match ImageKind::of_path(path) {
        None | Some(ImageKind::Svg) => git::limits::SHOW_BYTES,
        Some(_) => LARGEST,
    }
}

/// `None` if the file is not an image. The first bytes give the kind, then the name if they say nothing: a file cut in
/// its first bytes is a broken image and not an unknown file.
#[tracing::instrument(skip_all, fields(bytes = bytes.len()))]
pub fn describe(file: &Path, bytes: &[u8], hash: &str, copies: &Path) -> Result<Option<ImageInfo>, Refusal> {
    let promised = file.to_str().and_then(ImageKind::of_path);
    let info = |kind, shown: &Path, size| {
        Ok(Some(ImageInfo { kind, shown: shown.to_path_buf(), size, bytes: bytes.len() as u64 }))
    };
    if !git::is_binary(bytes) && !bytes.is_empty() {
        return if promised == Some(ImageKind::Svg) { info(ImageKind::Svg, file, None) } else { Ok(None) };
    }
    let promised = promised.filter(|kind| *kind != ImageKind::Svg);
    let known = image::guess_format(bytes).ok().and_then(|format| Some((format, kind_of(format)?)));
    let opened = known.and_then(|(format, kind)| Some((kind, open(bytes, format)?)));
    let Some((kind, (decoder, turned))) = opened else {
        return promised.map_or(Ok(None), |kind| info(kind, file, None));
    };
    let (width, height) = decoder.dimensions();
    let is_side = matches!(
        turned,
        Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH
    );
    let size = Some(if is_side { (height, width) } else { (width, height) });
    let Some(small) = smaller((width, height)) else { return info(kind, file, size) };
    if decoder.total_bytes() > DECODED {
        let detail = format!("this image has {width} × {height} pixels");
        return Err(Refusal::new(RefusalCode::TooLarge, detail));
    }
    let copy = copies.join(format!("{hash}.png"));
    if touch(&copy).is_err() {
        let Ok(image) = DynamicImage::from_decoder(decoder) else { return info(kind, file, size) };
        let mut image = DynamicImage::ImageRgba8(image.thumbnail_exact(small.0, small.1).into_rgba8());
        image.apply_orientation(turned);
        let mut png = Cursor::new(Vec::new());
        image.write_to(&mut png, ImageFormat::Png).map_err(failed)?;
        files::replace(&copy, &png.into_inner()).map_err(failed)?;
        sweep(copies).map_err(failed)?;
    }
    info(kind, &copy, size)
}

fn kind_of(format: ImageFormat) -> Option<ImageKind> {
    Some(match format {
        ImageFormat::Png => ImageKind::Png,
        ImageFormat::Jpeg => ImageKind::Jpeg,
        ImageFormat::Gif => ImageKind::Gif,
        ImageFormat::WebP => ImageKind::WebP,
        ImageFormat::Bmp => ImageKind::Bmp,
        ImageFormat::Ico => ImageKind::Ico,
        ImageFormat::Tiff => ImageKind::Tiff,
        ImageFormat::Qoi => ImageKind::Qoi,
        _ => return None,
    })
}

/// Reads the header only. A photo of a phone also says how to turn it.
fn open(bytes: &[u8], format: ImageFormat) -> Option<(impl ImageDecoder + '_, Orientation)> {
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format).into_decoder().ok()?;
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    Some((decoder, turned))
}

/// The box of the copy, if the image needs one.
fn smaller((width, height): (u32, u32)) -> Option<(u32, u32)> {
    let pixels = u64::from(width) * u64::from(height);
    if width.max(height) <= SIDE && pixels <= PIXELS {
        return None;
    }
    let by_side = f64::from(SIDE) / f64::from(width.max(height));
    let scale = by_side.min((PIXELS as f64 / pixels as f64).sqrt());
    let side = |side: u32| ((f64::from(side) * scale) as u32).max(1);
    Some((side(width), side(height)))
}

/// A copy that a window shows again is young again.
fn touch(copy: &Path) -> io::Result<()> {
    fs::File::options().write(true).open(copy)?.set_modified(SystemTime::now())
}

/// Deletes the copies that nobody opened for a long time, then the oldest ones over the limit of size.
pub fn sweep(copies: &Path) -> io::Result<()> {
    keep(copies, COPIES, AGE)
}

fn keep(copies: &Path, limit: u64, age: Duration) -> io::Result<()> {
    let entries = match fs::read_dir(copies) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        let meta = entry.metadata()?;
        files.push((meta.modified()?, meta.len(), entry.path()));
    }
    files.sort_by_key(|(at, ..)| std::cmp::Reverse(*at));
    let now = SystemTime::now();
    let mut total = 0;
    for (at, size, path) in files {
        total += size;
        if total > limit || now.duration_since(at).is_ok_and(|old| old > age) {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image::GrayImage::new(width, height).write_to(&mut bytes, ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    fn read(name: &str, bytes: &[u8]) -> Option<ImageInfo> {
        let place = tempfile::tempdir().unwrap();
        describe(&Path::new("/repo").join(name), bytes, "hash", place.path()).unwrap()
    }

    #[test]
    fn the_first_bytes_give_the_kind_and_the_size() {
        for (format, kind) in [
            (ImageFormat::Png, ImageKind::Png),
            (ImageFormat::Jpeg, ImageKind::Jpeg),
            (ImageFormat::Gif, ImageKind::Gif),
            (ImageFormat::WebP, ImageKind::WebP),
            (ImageFormat::Bmp, ImageKind::Bmp),
            (ImageFormat::Ico, ImageKind::Ico),
            (ImageFormat::Tiff, ImageKind::Tiff),
            (ImageFormat::Qoi, ImageKind::Qoi),
        ] {
            let mut bytes = Cursor::new(Vec::new());
            let image = DynamicImage::ImageRgba8(image::RgbaImage::new(30, 20));
            let image = if format == ImageFormat::Jpeg { image.to_rgb8().into() } else { image };
            image.write_to(&mut bytes, format).unwrap();
            let found = read("wrong.name", bytes.get_ref()).unwrap_or_else(|| panic!("{format:?} is not an image"));
            assert_eq!((found.kind, found.size), (kind, Some((30, 20))));
            assert_eq!(found.shown, Path::new("/repo/wrong.name"), "a small image shows from its place");
        }
    }

    #[test]
    fn a_text_that_starts_as_an_image_stays_a_text() {
        for text in ["BM is short for bitmap\n", "P1 comes before P2\n", "GIF89a is a header\n"] {
            assert_eq!(read("notes.md", text.as_bytes()), None);
        }
        assert_eq!(read("logo.png", b"version 1\nsize 120\n"), None, "a pointer to a large file is a text");
        assert_eq!(read("data.bin", b"BM\0\0\0"), None);
        let drawing = read("logo.SVG", b"<svg/>").unwrap();
        assert_eq!((drawing.kind, drawing.size, drawing.bytes), (ImageKind::Svg, None, 6));
    }

    #[test]
    fn a_broken_image_is_an_image_without_a_size() {
        let bytes = png(30, 20);
        for cut in [&bytes[..12], &[], b"\0\0\0"] {
            let found = read("shot.png", cut).unwrap();
            assert_eq!((found.kind, found.size), (ImageKind::Png, None));
        }
    }

    #[test]
    fn a_large_image_gets_a_smaller_copy_and_keeps_its_size() {
        let place = tempfile::tempdir().unwrap();
        let bytes = png(9000, 30);
        let found = describe(Path::new("/repo/wide.png"), &bytes, "wide", place.path()).unwrap().unwrap();
        assert_eq!(found.size, Some((9000, 30)));
        assert_eq!(found.shown, place.path().join("wide.png"));
        assert_eq!(image::image_dimensions(&found.shown).unwrap(), (SIDE, 27));
        assert_eq!(smaller((8192, 2048)), None);
        let (width, height) = smaller((8000, 8000)).unwrap();
        assert!(u64::from(width) * u64::from(height) <= PIXELS && width > 4000);
    }

    #[test]
    fn the_copies_have_a_limit_of_size_and_of_age() {
        let place = tempfile::tempdir().unwrap();
        let now = SystemTime::now();
        for (name, days) in [("new", 0), ("recent", 1), ("old", 30)] {
            let path = place.path().join(name);
            fs::write(&path, [0; 10]).unwrap();
            let at = now - Duration::from_secs(days * 24 * 3600);
            fs::File::options().write(true).open(&path).unwrap().set_modified(at).unwrap();
        }
        let left = || {
            let names = fs::read_dir(place.path()).unwrap().map(|entry| entry.unwrap().file_name());
            let mut names: Vec<_> = names.map(|name| name.into_string().unwrap()).collect();
            names.sort();
            names
        };
        keep(place.path(), 100, AGE).unwrap();
        assert_eq!(left(), ["new", "recent"]);
        keep(place.path(), 15, AGE).unwrap();
        assert_eq!(left(), ["new"]);
        keep(&place.path().join("none"), 0, AGE).unwrap();
    }
}
