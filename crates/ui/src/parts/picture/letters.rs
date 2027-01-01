//! The fonts of the texts inside an SVG: the ones of the app, then the ones of the system.

use crate::assets::{self, MONO, SANS};
use resvg::usvg::{
    Font, FontData, FontFamily, FontKey, FontResolver,
    fontdb::{Database, FaceInfo, Family, ID, Query, Source, Style, Weight},
};
use skrifa::{FontRef, MetadataProvider as _};
use std::sync::{Arc, OnceLock};

/// To list the fonts of the system takes time, so only a drawing with a text pays for it.
pub struct Letters;

/// The key of a font is its place in this list.
struct Faces {
    known: Database,
    ids: Vec<ID>,
}

impl FontResolver for Letters {
    fn select_font(&self, font: &Font) -> Option<FontKey> {
        let families = font.families().iter().map(|family| match family {
            FontFamily::Serif => Family::Serif,
            FontFamily::SansSerif => Family::SansSerif,
            FontFamily::Cursive => Family::Cursive,
            FontFamily::Fantasy => Family::Fantasy,
            FontFamily::Monospace => Family::Monospace,
            FontFamily::Named(name) => Family::Name(name),
        });
        let families: Vec<Family> = families.chain([Family::SansSerif]).collect();
        let Faces { known, ids } = faces();
        let found = known.query(&Query {
            families: &families,
            weight: Weight(font.weight()),
            stretch: font.stretch().into(),
            style: Style::from(font.style()),
        })?;
        ids.iter().zip(0..).find(|(id, _)| **id == found).map(|(_, key)| FontKey(key))
    }

    fn select_fallback(&self, letter: char, _: &Font, used: &[FontKey]) -> Option<FontKey> {
        let Faces { known, .. } = faces();
        let first = known.face(id(*used.first()?)?)?;
        let is_near =
            |face: &FaceInfo| face.style == first.style || face.weight == first.weight || face.stretch == first.stretch;
        let has_letter = |face: &FaceInfo| {
            let read = |data: &[u8], index| FontRef::from_index(data, index).ok()?.charmap().map(letter);
            known.with_face_data(face.id, read).flatten().is_some()
        };
        let mut others = known.faces().zip(0..).filter(|(_, key)| !used.contains(&FontKey(*key)));
        others.find(|(face, _)| is_near(face) && has_letter(face)).map(|(_, key)| FontKey(key))
    }

    fn load(&self, key: FontKey) -> Option<FontData> {
        let (known, id) = (&faces().known, id(key)?);
        match known.face_source(id)? {
            (Source::Binary(data) | Source::SharedFile(_, data), index) => Some(FontData { data, index }),
            (Source::File(_), _) => known.with_face_data(id, |data, index| FontData::new(data.to_vec(), index)),
        }
    }
}

fn id(key: FontKey) -> Option<ID> {
    faces().ids.get(usize::try_from(key.0).ok()?).copied()
}

fn faces() -> &'static Faces {
    static FACES: OnceLock<Faces> = OnceLock::new();
    FACES.get_or_init(|| {
        let mut known = Database::new();
        for font in assets::fonts() {
            known.load_font_source(Source::Binary(Arc::new(font)));
        }
        known.load_system_fonts();
        known.set_sans_serif_family(SANS);
        known.set_monospace_family(MONO);
        let ids = known.faces().map(|face| face.id).collect();
        Faces { known, ids }
    })
}
