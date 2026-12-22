//! The only way from the text of an SVG to its pixels. An SVG can name any file of the disk, and the library would put
//! this file in the image. Here an image inside a drawing comes from the drawing itself, or it does not show.

use super::load;
use crate::assets::{self, MONO, SANS};
use anyhow::{Context as _, Result};
use gpui_kit::{Pixels, RenderImage, Size, px, size};
use image::RgbaImage;
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{
        FontFamily, FontResolver, ImageHrefResolver, Options, Tree,
        fontdb::{Database, Family, Query, Source, Style, Weight},
    },
};
use std::sync::{Arc, OnceLock};

/// An SVG that reads nothing outside its own text: no file, no network. Each drawing that is not an asset of this program
/// goes through it, a drawing that the window makes in memory too.
pub struct SafeSvg(Tree);

impl SafeSvg {
    #[tracing::instrument(name = "svg", skip_all, fields(bytes = bytes.len()))]
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        Ok(Self(Tree::from_data(bytes, options())?))
    }

    pub fn size(&self) -> Size<Pixels> {
        let own = self.0.size();
        size(px(own.width()), px(own.height()))
    }

    /// The pixels of the drawing, `scale` pixels for each point. A large drawing gets fewer of them.
    pub fn draw(&self, scale: f32) -> Result<Arc<RenderImage>> {
        Ok(Arc::new(RenderImage::new([load::frame(self.pixels(scale)?)])))
    }

    #[tracing::instrument(name = "svg_pixels", skip(self))]
    pub(super) fn pixels(&self, scale: f32) -> Result<RgbaImage> {
        let own = self.0.size();
        let by_side = load::SIDE as f32 / own.width().max(own.height());
        let by_pixels = (load::PIXELS as f32 / (own.width() * own.height())).sqrt();
        let scale = scale.min(by_side).min(by_pixels);
        let side = |side: f32| ((side * scale).round() as u32).clamp(1, load::SIDE);
        let (width, height) = (side(own.width()), side(own.height()));
        let mut pixels = Pixmap::new(width, height).context("the drawing has no size")?;
        let fit = Transform::from_scale(width as f32 / own.width(), height as f32 / own.height());
        resvg::render(&self.0, fit, &mut pixels.as_mut());
        RgbaImage::from_raw(width, height, pixels.take_demultiplied()).context("the drawing has the wrong size")
    }
}

fn options() -> &'static Options<'static> {
    static OPTIONS: OnceLock<Options> = OnceLock::new();
    OPTIONS.get_or_init(|| Options {
        image_href_resolver: ImageHrefResolver {
            resolve_data: ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _| None),
        },
        font_family: SANS.into(),
        font_resolver: FontResolver {
            select_font: Box::new(|font, faces| {
                // To list the fonts of the system takes time, so only a drawing with a text pays for it.
                if faces.is_empty() {
                    *faces = all_faces().clone();
                }
                let families = font.families().iter().map(|family| match family {
                    FontFamily::Serif => Family::Serif,
                    FontFamily::SansSerif => Family::SansSerif,
                    FontFamily::Cursive => Family::Cursive,
                    FontFamily::Fantasy => Family::Fantasy,
                    FontFamily::Monospace => Family::Monospace,
                    FontFamily::Named(name) => Family::Name(name),
                });
                let families: Vec<Family> = families.chain([Family::SansSerif]).collect();
                faces.query(&Query {
                    families: &families,
                    weight: Weight(font.weight()),
                    stretch: font.stretch().into(),
                    style: Style::from(font.style()),
                })
            }),
            select_fallback: FontResolver::default_fallback_selector(),
        },
        ..Options::default()
    })
}

fn all_faces() -> &'static Arc<Database> {
    static FACES: OnceLock<Arc<Database>> = OnceLock::new();
    FACES.get_or_init(|| {
        let mut faces = Database::new();
        for font in assets::fonts() {
            faces.load_font_source(Source::Binary(Arc::new(font)));
        }
        faces.load_system_fonts();
        faces.set_sans_serif_family(SANS);
        faces.set_monospace_family(MONO);
        Arc::new(faces)
    })
}

#[cfg(test)]
mod tests {
    use super::{super::PictureSource, *};
    use image::Rgba;
    use std::path::Path;

    const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);

    fn svg(inside: &str) -> String {
        let spaces = r#"xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink""#;
        format!(r#"<svg {spaces} width="8" height="8">{inside}</svg>"#)
    }

    fn center(tree: SafeSvg) -> Rgba<u8> {
        *tree.pixels(1.).unwrap().get_pixel(4, 4)
    }

    /// Each way of an SVG to name a file.
    fn thieves(file: &Path) -> Vec<String> {
        let file = file.display();
        let place = r#"width="8" height="8""#;
        let image = svg(&format!(r#"<image href="{file}" {place}/>"#));
        vec![
            image.clone(),
            svg(&format!(r#"<image xlink:href="{file}" {place}/>"#)),
            svg(&format!(r#"<image href="file://{file}" {place}/>"#)),
            svg(&format!(r#"<defs><image id="a" href="{file}" {place}/></defs><use href="{0}a"/>"#, '#')),
            svg(&format!(r#"<filter id="f"><feImage href="{file}"/></filter><rect {place} filter="url({0}f)"/>"#, '#')),
            svg(&format!(
                r#"<pattern id="p" {place} patternUnits="userSpaceOnUse"><image href="{file}" {place}/></pattern>
                <rect {place} fill="url({0}p)"/>"#,
                '#'
            )),
            svg(&format!(r#"<image href="data:image/svg+xml;utf8,{}" {place}/>"#, image.replace('"', "'"))),
        ]
    }

    #[test]
    fn a_drawing_never_shows_a_file_of_the_disk() {
        let place = tempfile::tempdir().unwrap();
        let file = place.path().join("secret.png");
        RgbaImage::from_pixel(8, 8, RED).save(&file).unwrap();
        let red = [0, 0, 255, 255];
        for text in thieves(&file) {
            let seen = SafeSvg::parse(text.as_bytes()).map(center);
            assert_ne!(seen.ok(), Some(RED), "{text}");
            let path = place.path().join("picture.svg");
            std::fs::write(&path, &text).unwrap();
            // The images of a workspace come this way.
            let seen = load::open(&PictureSource::File { path: path.into(), version: "1".into() }, 1.);
            let stolen = seen.is_ok_and(|seen| seen.image.as_bytes(0).unwrap().chunks(4).any(|pixel| pixel == red));
            assert!(!stolen, "{text}");
        }
        let open = Tree::from_data(thieves(&file)[0].as_bytes(), &Options::default()).unwrap();
        assert_eq!(center(SafeSvg(open)), RED, "the library opens the file without the guard");
    }

    #[test]
    fn an_image_inside_the_drawing_shows() {
        let red = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";
        let text = svg(&format!(r#"<image href="data:image/png;base64,{red}" width="8" height="8"/>"#));
        assert_eq!(center(SafeSvg::parse(text.as_bytes()).unwrap()), RED);
    }

    #[test]
    fn an_unknown_font_draws_its_text() {
        let text = svg(r#"<text x="0" y="8" font-size="12" font-family="No Such Font">M</text>"#);
        let pixels = SafeSvg::parse(text.as_bytes()).unwrap().pixels(2.).unwrap();
        assert!(pixels.pixels().any(|pixel| pixel.0[3] > 200));
    }

    #[test]
    fn a_huge_drawing_has_a_limit_of_pixels() {
        let text = r#"<svg xmlns="http://www.w3.org/2000/svg" width="90000" height="30"/>"#;
        let drawing = SafeSvg::parse(text.as_bytes()).unwrap();
        assert_eq!(drawing.size().width, px(90_000.));
        assert_eq!(drawing.pixels(2.).unwrap().width(), load::SIDE);
        assert!(SafeSvg::parse(b"<svg").is_err());
    }
}
