//! What the text on screen is: a file of a repository, whose links and images start in its folder, or a message.

use super::{
    Document,
    link::{self, Link, OpenPath},
};
use crate::{
    parts::{PictureSource, open_picture, picture_level},
    size,
};
use anyhow::{Context as _, Result, ensure};
use gpui_kit::{
    App, Asset, ClickEvent, Global, ImageCacheError, ImageSource, RenderImage, SharedString, WeakEntity, Window,
};
use image::{Frame, RgbaImage};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

/// The folder of a page, in its repository.
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub root: Arc<Path>,
    /// From the root. Empty for the root.
    pub path: SharedString,
}

/// The page that draws itself now. A text in a part that folds finds its folder here.
#[derive(Clone)]
pub struct Place {
    pub page: WeakEntity<Document>,
    pub folder: Option<Folder>,
    /// The images that the page asked for. They go with it.
    pub images: Arc<Mutex<Vec<PageImage>>>,
}

#[derive(Default)]
struct Here(Option<Place>);

impl Global for Here {}

pub fn enter(place: Option<Place>, cx: &mut App) {
    cx.set_global(Here(place));
}

pub fn here(cx: &App) -> Option<Place> {
    cx.try_global::<Here>().and_then(|here| here.0.clone())
}

pub fn follow(place: Option<&Place>, url: &SharedString, window: &mut Window, cx: &mut App) {
    match link::read(url) {
        Some(Link::Web) => cx.open_url(url),
        Some(Link::Title(title)) => {
            if let Some(page) = place.and_then(|place| place.page.upgrade()) {
                page.update(cx, |page, cx| page.reveal(&title, cx));
            }
        }
        Some(Link::File { path, line }) => {
            let folder = place.and_then(|place| place.folder.as_ref());
            let path = match folder {
                Some(folder) if !Path::new(&path).starts_with(&folder.root) => {
                    let Some(path) = link::inside(&folder.path, &path) else { return };
                    folder.root.join(path).to_string_lossy().into_owned()
                }
                _ => path,
            };
            window.dispatch_action(Box::new(OpenPath { path: path.into(), line }), cx);
        }
        None => {}
    }
}

/// Only an image of the repository of the page loads. A text must not tell a server that someone reads it.
pub fn image(place: Option<&Place>, url: &str) -> ImageSource {
    let found = place.and_then(|place| {
        let folder = place.folder.as_ref()?;
        let Some(Link::File { path, .. }) = link::read(url) else { return None };
        let image = PageImage { root: folder.root.clone(), path: link::inside(&folder.path, &path)?.into() };
        Some((image, place.images.clone()))
    });
    ImageSource::from(move |window: &mut Window, cx: &mut App| {
        let Some((image, asked)) = &found else {
            return Some(Err(ImageCacheError::Asset("not in the repository".into())));
        };
        if let Ok(mut asked) = asked.lock()
            && !asked.contains(image)
        {
            asked.push(image.clone());
        }
        let image = window.use_asset::<PageImage>(image, cx)?;
        Some(image.ok_or_else(|| ImageCacheError::Asset("not readable".into())))
    })
}

pub fn on_click(place: Option<Place>) -> impl Fn(&SharedString, &ClickEvent, &mut Window, &mut App) + 'static {
    move |url, _, window, cx| follow(place.as_ref(), url, window, cx)
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct PageImage {
    root: Arc<Path>,
    /// From the root.
    path: SharedString,
}

impl PageImage {
    /// Gives back the memory of the image.
    pub fn forget(&self, cx: &mut App) {
        if let Some(Some(image)) = cx.fetch_asset::<Self>(self) {
            cx.drop_image(image, None);
        }
        cx.remove_asset::<Self>(self);
    }

    fn open(&self) -> Result<Arc<RenderImage>> {
        // A link of the file system can leave the repository too.
        let root = self.root.canonicalize()?;
        let path = root.join(&*self.path).canonicalize()?;
        ensure!(path.starts_with(&root), "the image is not in the repository");
        let source = PictureSource::File { path: path.into(), version: "".into() };
        let image = open_picture(&source, 1.)?.image;
        // The toolkit plays the levels of an image as a film, so it gets one of them.
        let level = picture_level(&image, size::READING * 2.);
        let (width, height) = (image.size(level).width.0 as u32, image.size(level).height.0 as u32);
        let pixels = image.as_bytes(level).context("the image has no pixels")?.to_vec();
        let pixels = RgbaImage::from_raw(width, height, pixels).context("the image has no pixels")?;
        Ok(Arc::new(RenderImage::new([Frame::new(pixels)])))
    }
}

impl Asset for PageImage {
    type Source = Self;
    type Output = Option<Arc<RenderImage>>;

    fn load(image: Self, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        page_image(image)
    }
}

async fn page_image(image: PageImage) -> Option<Arc<RenderImage>> {
    image.open().inspect_err(|error| tracing::debug!(%error, "an image of a page is not readable")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_outside_the_repository_does_not_open() {
        let place = tempfile::tempdir().unwrap();
        let (root, secret) = (place.path().join("repo"), place.path().join("secret.png"));
        std::fs::create_dir(&root).unwrap();
        RgbaImage::new(3, 2).save(&secret).unwrap();
        std::fs::copy(&secret, root.join("own.png")).unwrap();
        std::os::unix::fs::symlink(&secret, root.join("link.png")).unwrap();
        let open = |path: &'static str| PageImage { root: root.clone().into(), path: path.into() }.open();
        assert_eq!(open("own.png").unwrap().size(0).width.0, 3);
        for refused in ["link.png", "../secret.png", "none.png"] {
            assert!(open(refused).is_err(), "{refused}");
        }
    }
}
