//! The letters of a diagram: which fonts draw them and how wide they are.

use crate::Style;
use resvg::usvg::{
    FontdbResolver,
    fontdb::{Database, Family, Query, Source, Style as Slant, Weight},
};
use skrifa::{
    FontRef, MetadataProvider as _,
    instance::{LocationRef, Size},
};
use std::sync::{Arc, OnceLock};

/// The fonts that a drawing uses, and the same ones for the library that turns it into pixels.
pub struct Faces {
    known: Arc<Database>,
    pub resolver: FontdbResolver,
}

impl Faces {
    fn new(known: Database) -> Self {
        let known = Arc::new(known);
        let shared = known.clone();
        Self { known, resolver: FontdbResolver::new(move || shared) }
    }
}

pub struct Fonts {
    own: Faces,
    /// With the fonts of the system. To list them takes some time, so only a text that needs them pays for it.
    all: OnceLock<Faces>,
}

impl Fonts {
    pub fn new(fonts: Vec<&'static [u8]>) -> Self {
        let mut own = Database::new();
        for font in fonts {
            own.load_font_source(Source::Binary(Arc::new(font)));
        }
        Self { own: Faces::new(own), all: OnceLock::new() }
    }

    pub fn for_text(&self, text: &str, style: &Style) -> &Faces {
        let own = |family: &str| {
            let covers = |face: &FontRef| {
                let letters = face.charmap();
                text.chars().all(|c| c.is_control() || letters.map(c).is_some())
            };
            with_face(&self.own.known, family, 400, false, covers).unwrap_or_default()
        };
        if own(&style.sans) && own(&style.mono) {
            return &self.own;
        }
        self.all.get_or_init(|| {
            let mut all = Database::clone(&self.own.known);
            all.load_system_fonts();
            Faces::new(all)
        })
    }
}

/// The letters that a text asks for, in the words of CSS.
pub struct Letters<'a> {
    pub family: Option<&'a str>,
    pub weight: Option<&'a str>,
    pub slant: Option<&'a str>,
    pub size: f64,
}

/// Gives the width of a text, so a box has the size of its label.
pub struct Ruler {
    known: Arc<Database>,
}

impl Ruler {
    pub fn new(faces: &Faces) -> Self {
        Self { known: faces.known.clone() }
    }

    /// `None` if a letter comes from another font than the one of the style.
    pub fn width(&self, text: &str, letters: &Letters) -> Option<f64> {
        let family = letters.family?.split(',').next()?.trim().trim_matches(['"', '\'']);
        let weight = match letters.weight {
            Some("bold") => 700,
            Some(weight) => weight.parse().unwrap_or(400),
            None => 400,
        };
        let italic = letters.slant == Some("italic");
        with_face(&self.known, family, weight, italic, |face| {
            let (glyphs, sizes) = (face.charmap(), face.glyph_metrics(Size::unscaled(), LocationRef::default()));
            let advance = |c| sizes.advance_width(glyphs.map(c)?).map(f64::from);
            let sum: Option<f64> = text.chars().map(advance).sum();
            let em = face.metrics(Size::unscaled(), LocationRef::default()).units_per_em;
            sum.map(|sum| sum * letters.size / f64::from(em))
        })?
    }
}

fn with_face<T>(
    faces: &Database,
    family: &str,
    weight: u16,
    italic: bool,
    read: impl FnOnce(&FontRef) -> T,
) -> Option<T> {
    let id = faces.query(&Query {
        families: &[Family::Name(family)],
        weight: Weight(weight),
        style: if italic { Slant::Italic } else { Slant::Normal },
        ..Query::default()
    })?;
    faces.with_face_data(id, |data, index| FontRef::from_index(data, index).ok().map(|face| read(&face)))?
}
