//! The images that the user gives to a workspace. The engine keeps a copy in its folder, so an image stays when the user
//! moves or deletes the file that they chose.

use crate::{Shared, blocking, failed};
use protocol::{ImageSlot, Refusal, RefusalCode, WorkspaceId};
use std::{
    collections::HashSet,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// The kinds of files that the window can show.
const KINDS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"];
/// The largest file that the user can choose.
const LARGEST: u64 = 16 << 20;
/// The longest side of a copy, in pixels. A window keeps each image whole in its memory, so a photo gets smaller first.
/// The band takes the width of the sidebar, at twice its size for a dense screen.
const SIDE_EMBLEM: u32 = 256;
const SIDE_BAND: u32 = 1024;
/// A copy younger than this can wait for its fact, so a cleanup at the same time leaves it.
const FRESH: Duration = Duration::from_secs(60);

pub async fn keep(engine: &Shared, workspace: WorkspaceId, slot: ImageSlot, source: PathBuf) -> Result<(), Refusal> {
    let folder = folder(engine);
    let file = blocking(move || copy(&source, &folder, slot)).await?;
    engine.brain.told(core_logic::Fact::ImageKept { workspace, slot, file }).await
}

/// Deletes the copies that no workspace needs.
pub async fn sweep(engine: &Shared) -> Result<(), Refusal> {
    let shown: HashSet<PathBuf> = engine
        .state()
        .workspaces
        .values()
        .flat_map(|workspace| workspace.look.files())
        .map(Path::to_path_buf)
        .collect();
    let folder = folder(engine);
    blocking(move || remove_unshown(&folder, &shown, FRESH)).await.map_err(failed)
}

fn folder(engine: &Shared) -> PathBuf {
    engine.options.folder.join("images")
}

/// The copy takes its name from the content and the place, so the same image twice is one file. A drawing in SVG keeps
/// its file, the other images become a PNG of the size of their place.
fn copy(source: &Path, folder: &Path, slot: ImageSlot) -> Result<PathBuf, Refusal> {
    let shown = source.display();
    let kind = source
        .extension()
        .and_then(|kind| kind.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|kind| KINDS.contains(&kind.as_str()))
        .ok_or_else(|| {
            let message =
                format!("{shown} is not an image that the app can show. Use PNG, JPEG, GIF, WebP, BMP or SVG.");
            Refusal::new(RefusalCode::Invalid, message)
        })?;
    let size =
        fs::metadata(source).map_err(|error| Refusal::new(RefusalCode::NotFound, format!("{shown}: {error}")))?;
    if size.len() > LARGEST {
        let message = format!("{shown} is larger than {} MB.", LARGEST >> 20);
        return Err(Refusal::new(RefusalCode::TooLarge, message));
    }
    let bytes = fs::read(source).map_err(failed)?;
    let side = match slot {
        ImageSlot::Emblem => SIDE_EMBLEM,
        ImageSlot::Band => SIDE_BAND,
    };
    let (file, bytes) = if kind == "svg" {
        if !is_drawing(&bytes) {
            return Err(Refusal::new(RefusalCode::Invalid, format!("{shown} cannot be read as a drawing.")));
        }
        (folder.join(format!("{:016x}.svg", fnv(&bytes))), bytes)
    } else {
        (folder.join(format!("{:016x}-{side}.png", fnv(&bytes))), shrink(&bytes, side, &shown)?)
    };
    fs::create_dir_all(folder).map_err(failed)?;
    if file.exists() {
        fs::File::options()
            .write(true)
            .open(&file)
            .and_then(|copy| copy.set_modified(SystemTime::now()))
            .map_err(failed)?;
    } else {
        let part = file.with_extension("part");
        fs::write(&part, &bytes).and_then(|()| fs::rename(&part, &file)).map_err(failed)?;
    }
    Ok(file)
}

fn is_drawing(bytes: &[u8]) -> bool {
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let text = std::str::from_utf8(bytes).ok();
    let read = text.and_then(|text| roxmltree::Document::parse_with_options(text, options).ok());
    read.is_some_and(|read| read.root_element().has_tag_name(("http://www.w3.org/2000/svg", "svg")))
}

fn shrink(bytes: &[u8], side: u32, shown: &impl std::fmt::Display) -> Result<Vec<u8>, Refusal> {
    let image = image::load_from_memory(bytes)
        .map_err(|error| Refusal::new(RefusalCode::Invalid, format!("{shown} cannot be read as an image. {error}")))?;
    let image = if image.width().max(image.height()) > side { image.thumbnail(side, side) } else { image };
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).map_err(failed)?;
    Ok(png.into_inner())
}

fn remove_unshown(folder: &Path, shown: &HashSet<PathBuf>, fresh: Duration) -> std::io::Result<()> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    let now = SystemTime::now();
    for entry in entries {
        let path = entry?.path();
        let old = fs::metadata(&path)?.modified().is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age >= fresh));
        if path.is_file() && old && !shown.contains(&path) {
            fs::remove_file(&path)?;
        }
    }
    Ok(())
}

/// FNV-1a: stable from one version of Rust to the next, so a copy keeps its name.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(place: &Path, name: &str, width: u32, height: u32) -> PathBuf {
        let path = place.join(name);
        image::RgbaImage::from_pixel(width, height, image::Rgba([200, 80, 40, 255])).save(&path).unwrap();
        path
    }

    #[test]
    fn an_image_gets_one_small_copy_named_by_its_content_and_a_text_is_refused() {
        let place = tempfile::tempdir().unwrap();
        let folder = place.path().join("images");
        let source = picture(place.path(), "Photo.PNG", 3000, 1000);
        let first = copy(&source, &folder, ImageSlot::Band).unwrap();
        assert_eq!(copy(&source, &folder, ImageSlot::Band).unwrap(), first);
        assert!(first.starts_with(&folder));
        assert_eq!(image::image_dimensions(&first).unwrap(), (SIDE_BAND, 341));
        let emblem = copy(&source, &folder, ImageSlot::Emblem).unwrap();
        assert_eq!(image::image_dimensions(&emblem).unwrap().0, SIDE_EMBLEM);
        fs::remove_file(&source).unwrap();
        assert!(first.exists(), "the copy stays when the file of the user goes");
        let text = place.path().join("notes.txt");
        fs::write(&text, b"hello").unwrap();
        assert_eq!(copy(&text, &folder, ImageSlot::Band).unwrap_err().code, RefusalCode::Invalid);
        let fake = place.path().join("fake.png");
        fs::write(&fake, b"not a png").unwrap();
        assert_eq!(copy(&fake, &folder, ImageSlot::Band).unwrap_err().code, RefusalCode::Invalid);
        assert_eq!(
            copy(&place.path().join("gone.png"), &folder, ImageSlot::Band).unwrap_err().code,
            RefusalCode::NotFound
        );
    }

    #[test]
    fn a_drawing_is_an_svg_that_reads() {
        let drawing = r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#;
        let old = format!(r#"<?xml version="1.0"?><!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "a.dtd">{drawing}"#);
        assert!([drawing, &old].iter().all(|text| is_drawing(text.as_bytes())));
        assert!(["", "hello", "<html/>", "<svg/>", &drawing[1..]].iter().all(|text| !is_drawing(text.as_bytes())));
    }

    #[test]
    fn a_cleanup_leaves_the_images_shown_and_the_fresh_ones() {
        let place = tempfile::tempdir().unwrap();
        let folder = place.path().join("images");
        let source =
            |name: &str, width: u32| copy(&picture(place.path(), name, width, 8), &folder, ImageSlot::Emblem).unwrap();
        let (shown, unshown) = (source("a.png", 8), source("b.png", 9));
        remove_unshown(&folder, &HashSet::from([shown.clone()]), FRESH).unwrap();
        assert!(unshown.exists(), "a fresh copy waits for its fact");
        remove_unshown(&folder, &HashSet::from([shown.clone()]), Duration::ZERO).unwrap();
        assert!(shown.exists() && !unshown.exists());
        remove_unshown(&place.path().join("none"), &HashSet::new(), Duration::ZERO).unwrap();
    }
}
