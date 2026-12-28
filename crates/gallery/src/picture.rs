//! An image that fits its place, the same one at its real size, a clear drawing on its board, an image among the lines
//! of a thread, and the viewer that opens it at the size of the window.

use std::path::Path;
use ui::prelude::*;

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../demo/assets");
const FACTS: [&[&str]; 3] = [&["PNG", "2400 × 1400", "95 KB"], &["PNG", "2400 × 1400", "95 KB"], &["SVG", "1.1 KB"]];

pub fn load(cx: &mut App) -> Vec<Entity<Picture>> {
    let picture = |name: &'static str, is_full: bool, cx: &mut App| {
        cx.new(|cx| {
            let mut picture = Picture::new(name, cx);
            let path = Path::new(ASSETS).join(name).into();
            picture.show(PictureSource::File { path, version: name.into() }, None, cx);
            picture.set_full(is_full, cx);
            picture
        })
    };
    vec![picture("pipeline.png", false, cx), picture("pipeline.png", true, cx), picture("flow.svg", false, cx)]
}

pub fn load_block(cx: &mut App) -> Entity<Picture> {
    cx.new(|cx| {
        let mut picture = Picture::new("pipeline.png", cx).without_margin();
        let path = Path::new(ASSETS).join("pipeline.png").into();
        picture.show(PictureSource::File { path, version: "".into() }, Some((2400, 1400)), cx);
        picture
    })
}

pub fn block(picture: &Entity<Picture>, cx: &App) -> impl IntoElement + use<> {
    picture_block(picture, FACTS[0].iter().copied(), cx)
}

pub fn page(pictures: &[Entity<Picture>], cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let frame = || div().h(px(230.)).rounded(px(size::RADIUS_CARD)).border_1().border_color(c.line).overflow_hidden();
    let pages = pictures
        .iter()
        .zip(FACTS)
        .map(|(picture, facts)| frame().flex_1().min_w_0().child(picture_page(picture, facts.iter().copied(), cx)));
    div().flex().gap(px(12.)).children(pages.collect::<Vec<_>>())
}

pub fn load_viewers(cx: &mut App) -> Vec<Entity<PictureViewer>> {
    let viewer = |zoom: Option<f32>, cx: &mut App| {
        cx.new(|cx| {
            let path = Path::new(ASSETS).join("pipeline.png").into();
            let mut viewer = PictureViewer::new(path, Some((2400, 1400)), FACTS[0].join(" · "), cx);
            viewer.set_zoom(zoom, cx);
            viewer
        })
    };
    vec![viewer(None, cx), viewer(Some(1.), cx)]
}

/// The viewer where the picture fits, and where it shows at its real size.
pub fn viewers(viewers: &[Entity<PictureViewer>], cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let frames = viewers.iter().map(|viewer| {
        let frame = div().h(px(320.)).flex_1().min_w_0().rounded(px(size::RADIUS_CARD)).border_1().border_color(c.line);
        frame.overflow_hidden().child(viewer.clone())
    });
    div().flex().gap(px(12.)).children(frames.collect::<Vec<_>>())
}
