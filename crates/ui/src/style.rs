use crate::{
    assets::{MONO, SANS},
    size,
    tokens::{Palette, Tokens as _},
};
use gpui_kit::{App, BoxShadow, FontFeatures, FontWeight, Pixels, Styled, point, px};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    sync::{Arc, LazyLock},
};

/// Numbers of the same width, so a count does not move the text beside it.
static EVEN_NUMBERS: LazyLock<FontFeatures> =
    LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".into(), 1), ("calt".into(), 1)])));
static NO_LIGATURES: LazyLock<FontFeatures> =
    LazyLock::new(|| FontFeatures(Arc::new(vec![("calt".into(), 0), ("liga".into(), 0)])));

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.) };
    static FONTS: Cell<Fonts> = const { Cell::new(Fonts { text: SANS, code: MONO }) };
    static NAMES: RefCell<BTreeSet<&'static str>> = const { RefCell::new(BTreeSet::new()) };
}

/// The names of the two fonts. A name stays in memory, so a style copies it without an allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fonts {
    text: &'static str,
    code: &'static str,
}

impl Default for Fonts {
    fn default() -> Self {
        Self { text: SANS, code: MONO }
    }
}

impl Fonts {
    /// `None` and an empty name give the fonts of the app.
    pub fn named(text: Option<&str>, code: Option<&str>) -> Self {
        let name = |name: Option<&str>, default: &'static str| {
            let name = name.map(str::trim).filter(|name| !name.is_empty() && *name != default);
            name.map_or(default, |name| {
                NAMES.with_borrow_mut(|names| {
                    names.get(name).copied().unwrap_or_else(|| {
                        let kept: &'static str = Box::leak(name.into());
                        names.insert(kept);
                        kept
                    })
                })
            })
        };
        Self { text: name(text, SANS), code: name(code, MONO) }
    }
}

pub(crate) fn set(scale: f32, fonts: Fonts) {
    SCALE.set(scale);
    FONTS.set(fonts);
}

pub fn sans() -> &'static str {
    FONTS.get().text
}

pub fn mono() -> &'static str {
    FONTS.get().code
}

/// The size of a text with the choice of the user. The lines keep their height, so nothing moves.
pub(crate) fn text(size: f32) -> Pixels {
    px(size * SCALE.get())
}

/// The text roles. There is no other size of text in the app.
pub trait Type: Styled + Sized {
    /// The interface: rows, buttons, labels.
    fn type_body(self) -> Self {
        self.font_family(sans()).text_size(text(13.)).line_height(px(20.)).font_features(EVEN_NUMBERS.clone())
    }
    /// The second line of a row, and what helps to read.
    fn type_small(self) -> Self {
        self.text_size(text(12.)).line_height(px(17.))
    }
    /// What people and Claude write.
    fn type_message(self) -> Self {
        self.text_size(text(15.)).line_height(px(24.))
    }
    fn type_title(self) -> Self {
        self.text_size(text(14.)).line_height(px(20.)).font_weight(FontWeight::MEDIUM)
    }
    /// The name of a work in a list, and the body of a page.
    fn type_row(self) -> Self {
        self.text_size(text(14.)).line_height(px(20.))
    }
    /// The text of a page in Markdown, such as the description of a ticket or a file.
    fn type_page_text(self) -> Self {
        self.text_size(text(14.)).line_height(px(22.))
    }
    /// The title of a subject, over its tabs.
    fn type_subject(self) -> Self {
        self.text_size(text(17.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD)
    }
    /// The title of a page.
    fn type_page(self) -> Self {
        self.text_size(text(22.)).line_height(px(28.)).font_weight(FontWeight::SEMIBOLD)
    }
    fn type_code(self) -> Self {
        self.font_family(mono())
            .text_size(text(12.5))
            .line_height(px(size::CODE_LINE))
            .font_features(NO_LIGATURES.clone())
    }
    /// A key of the keyboard.
    fn type_key(self) -> Self {
        self.font_family(mono()).text_size(text(12.)).line_height(px(16.))
    }
    /// The name of the app beside its mark. Its size follows the mark.
    fn type_brand(self, mark: f32) -> Self {
        self.font_family(sans()).text_size(text(mark * 0.8)).line_height(px(mark)).font_weight(FontWeight::SEMIBOLD)
    }
    fn strong(self) -> Self {
        self.font_weight(FontWeight::MEDIUM)
    }
}

impl<T: Styled> Type for T {}

pub trait Layout: Styled + Sized {
    /// Children on one line, centered.
    fn row(self) -> Self {
        self.flex().items_center()
    }
    fn col(self) -> Self {
        self.flex().flex_col()
    }
    /// Takes the space that remains. A long text in it can be cut.
    fn fill(self) -> Self {
        self.flex_1().min_w_0()
    }
    /// The surface of a menu, of a dialog and of a toast.
    fn floating(self, cx: &App) -> Self {
        let Palette { raised, line_strong, shadow, .. } = *cx.colors();
        self.bg(raised).border_1().border_color(line_strong).rounded(px(size::RADIUS_FLOATING)).shadow(vec![
            BoxShadow {
                color: shadow.opacity(0.55),
                offset: point(px(0.), px(1.)),
                blur_radius: px(2.),
                ..shadowless()
            },
            BoxShadow {
                color: shadow,
                offset: point(px(0.), px(18.)),
                blur_radius: px(48.),
                spread_radius: px(-12.),
                ..shadowless()
            },
        ])
    }
    fn card(self, cx: &App) -> Self {
        self.border_1().border_color(cx.colors().line).rounded(px(size::RADIUS_CARD)).overflow_hidden()
    }
}

fn shadowless() -> BoxShadow {
    BoxShadow {
        color: Default::default(),
        offset: Default::default(),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: false,
    }
}

impl<T: Styled> Layout for T {}
