use crate::style::{self, Fonts};
use gpui_kit::{
    App, Global, Hsla, Rgba, SharedString,
    component::{Theme, ThemeMode, highlighter::HighlightTheme, scroll::ScrollbarMode},
    px, rgb,
};
use serde_json::json;
use std::sync::Arc;

/// The sizes that more than one screen uses, in pixels.
pub mod size {
    /// The width of the sidebar when it opens. The user drags its edge to change it.
    pub const SIDEBAR: f32 = 268.;
    pub const TOP_BAR: f32 = 44.;
    pub const TAB_BAR: f32 = 40.;
    pub const SUBJECT_HEAD: f32 = 64.;
    pub const NAV_ROW: f32 = 30.;
    pub const TREE_ROW: f32 = 26.;
    pub const CODE_LINE: f32 = 21.;
    pub const BUTTON: f32 = 28.;
    /// A button with a text.
    pub const BUTTON_TEXT: f32 = 30.;
    pub const BUTTON_SMALL: f32 = 26.;
    /// A row of a page that lists works: a question under a title, or one line.
    pub const ROW_TWO: f32 = 60.;
    pub const ROW_ONE: f32 = 40.;
    pub const ICON: f32 = 16.;
    pub const ICON_SMALL: f32 = 14.;
    /// The band of the workspace at the top of the sidebar.
    pub const BAND: f32 = 84.;
    pub const EMBLEM: f32 = 24.;
    pub const EMBLEM_SMALL: f32 = 20.;
    pub const TAG: f32 = 20.;
    /// The width of a text that fills a page. A longer line is hard to read.
    pub const READING: f32 = 720.;
    /// The width of a conversation, and of the box where the user writes. The text in the box starts where the
    /// conversation starts.
    pub const TALK: f32 = 660.;
    pub const WRITE: f32 = 688.;
    /// The width of a page that the user reads, in the middle of the window: an error, a pull request, a list.
    pub const PAGE: f32 = 1000.;
    pub const PAGE_MARGIN: f32 = 24.;
    /// The width of a page that lists works, whose rows have columns.
    pub const BOARD: f32 = 1040.;
    pub const BOARD_MARGIN: f32 = 28.;
    /// The column of facts beside the text of a page.
    pub const PAGE_SIDE: f32 = 236.;

    pub const RADIUS_SMALL: f32 = 5.;
    pub const RADIUS: f32 = 6.;
    /// A field, and a row of a page.
    pub const RADIUS_FIELD: f32 = 8.;
    pub const RADIUS_CARD: f32 = 10.;
    pub const RADIUS_FLOATING: f32 = 12.;
}

/// The colors by role. A role has one use, so a change of one color touches no other part.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Behind everything: the top bar and the sidebar.
    pub window: Hsla,
    /// The work area.
    pub pane: Hsla,
    /// Above the pane: a message, a card, a menu.
    pub raised: Hsla,
    pub hover: Hsla,
    pub active: Hsla,
    pub line: Hsla,
    /// The edge of something that the user can act on.
    pub line_strong: Hsla,

    /// What the eye finds first: a title, the name of a row, a button.
    pub text_strong: Hsla,
    pub text: Hsla,
    pub text_soft: Hsla,
    pub text_faint: Hsla,
    /// The only accent. It says that something waits for the user.
    pub signal: Hsla,
    pub signal_text: Hsla,
    /// The voice of Claude in the mark of the app and in the waits.
    pub claude: Hsla,
    /// A build for development, in its mark and at the top of its windows, so that the user never confuses it with the app.
    pub dev_build: Hsla,
    /// The body of an agent and its eyes.
    pub face: Hsla,
    pub eyes: Hsla,
    /// The main action of a screen.
    pub inverse: Hsla,
    pub on_inverse: Hsla,

    pub added: Hsla,
    pub added_back: Hsla,
    pub removed: Hsla,
    pub removed_back: Hsla,
    pub link: Hsla,
    pub selection: Hsla,
    pub shadow: Hsla,
    pub hues: Hues,

    pub keyword: Hsla,
    pub string: Hsla,
    pub function: Hsla,
    pub number: Hsla,
    pub type_name: Hsla,
    pub comment: Hsla,
    pub punctuation: Hsla,
}

/// The marks that tell things apart: a person, a repository, the kind of change of a file. Each one is small and
/// comes with a word. None of them says that something waits: only the signal says it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hues {
    pub blue: Hsla,
    pub violet: Hsla,
    pub rose: Hsla,
    pub amber: Hsla,
    pub sage: Hsla,
    /// The opacity of a hue behind its text.
    pub back: f32,
    /// The opacity of a hue over a large surface, such as the band of a workspace.
    pub tint: f32,
}

impl Hues {
    fn all_mut(&mut self) -> [&mut Hsla; 5] {
        [&mut self.blue, &mut self.violet, &mut self.rose, &mut self.amber, &mut self.sage]
    }

    /// The same name has the same hue in each window and after each start.
    pub fn of(&self, name: &str) -> Hsla {
        self.at(Self::index_of(name))
    }

    /// The place of the hue of a name among the five.
    pub fn index_of(name: &str) -> usize {
        let hash = name.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte.to_ascii_lowercase())).wrapping_mul(0x0100_0193)
        });
        // Short names differ in few bits. The mix spreads them over the five hues.
        let hash = (hash ^ (hash >> 16)).wrapping_mul(0x85eb_ca6b);
        let hash = (hash ^ (hash >> 13)).wrapping_mul(0xc2b2_ae35);
        ((hash ^ (hash >> 16)) % 5) as usize
    }

    /// The five hues in a fixed order. A larger index starts again from the first.
    pub fn at(&self, index: usize) -> Hsla {
        match index % 5 {
            0 => self.blue,
            1 => self.violet,
            2 => self.rose,
            3 => self.amber,
            _ => self.sage,
        }
    }

    /// The background of a mark in this hue.
    pub fn behind(&self, hue: Hsla) -> Hsla {
        hue.opacity(self.back)
    }
}

fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

fn clear(value: u32, alpha: f32) -> Hsla {
    hex(value).opacity(alpha)
}

impl Palette {
    /// The veil over the page under a layer that takes the focus.
    pub fn veil(&self) -> Hsla {
        clear(0x000000, 0.28)
    }

    /// Behind the banner of a workspace: the night, or a sheet of paper.
    pub fn banner(&self) -> Hsla {
        hex(if self.pane.l < 0.5 { 0x000000 } else { 0xF6F7F9 })
    }

    /// A small text on a banner.
    pub fn on_banner(&self) -> Hsla {
        if self.pane.l < 0.5 { hex(0xB4BAC3) } else { self.text_soft }
    }

    /// Behind a text to write: a hollow on a dark pane, a white sheet on a light one.
    pub fn field(&self) -> Hsla {
        if self.pane.l < 0.5 { self.window } else { self.raised }
    }

    /// The edge of a card on the pane. A dark card shows by its light alone.
    pub fn edge(&self) -> Hsla {
        if self.pane.l < 0.5 { self.raised } else { self.line }
    }

    /// The back of a switch that is on. The grey says a state and not an action, so it is not the color of a button.
    pub fn switch_on(&self) -> Hsla {
        hex(if self.pane.l < 0.5 { 0x646A75 } else { 0x6D747C })
    }

    /// The knob of a switch: white on, and a hole in the page off.
    pub fn knob(&self, on: bool) -> Hsla {
        if on { hex(0xFFFFFF) } else { self.pane }
    }

    /// A text on the accent. It is dark on each window.
    pub fn on_signal(&self) -> Hsla {
        if self.window.l < self.text_strong.l { self.window } else { self.text_strong }
    }

    /// The words that a search finds in a text.
    pub fn found(&self) -> Hsla {
        self.link.opacity(0.22)
    }

    /// The word that the search shows now.
    pub fn found_here(&self) -> Hsla {
        self.link.opacity(0.5)
    }

    pub fn dark() -> Self {
        Self {
            window: hex(0x101113),
            pane: hex(0x17181A),
            raised: hex(0x1F2023),
            hover: hex(0x292B2F),
            active: hex(0x26282C),
            line: hex(0x27292D),
            line_strong: hex(0x3B3E44),
            text_strong: hex(0xECEDEF),
            // Pure white tires the eyes on a dark pane. This stays above 12 on the pane.
            text: hex(0xD5D7DB),
            text_soft: hex(0xA8ACB3),
            text_faint: hex(0x9297A0),
            signal: hex(0xFF6A2B),
            signal_text: hex(0xFF8E5E),
            claude: hex(0x45D3BF),
            dev_build: hex(0xFCA247),
            face: hex(0x565C66),
            eyes: hex(0x45D3BF),
            inverse: hex(0xECEDEF),
            on_inverse: hex(0x121315),
            added: hex(0x57B97A),
            added_back: clear(0x57B97A, 0.11),
            removed: hex(0xEC6A5E),
            removed_back: clear(0xEC6A5E, 0.12),
            link: hex(0x7DB2F5),
            selection: clear(0x7DB2F5, 0.24),
            shadow: clear(0x000000, 0.6),
            hues: Hues {
                blue: hex(0x6FA6E8),
                violet: hex(0xA893E8),
                rose: hex(0xE08AB5),
                amber: hex(0xD6B25A),
                sage: hex(0x79BE9A),
                back: 0.16,
                tint: 0.05,
            },
            keyword: hex(0xD291B7),
            string: hex(0xA3C98A),
            function: hex(0x86B5F2),
            number: hex(0xE2AC78),
            type_name: hex(0x7CC7C0),
            comment: hex(0x868B93),
            punctuation: hex(0x9BA0A8),
        }
    }

    pub fn light() -> Self {
        Self {
            window: hex(0xECEEF0),
            pane: hex(0xFFFFFF),
            raised: hex(0xFFFFFF),
            hover: hex(0xE4E7EA),
            active: hex(0xD8DDE2),
            line: hex(0xD3D8DC),
            line_strong: hex(0xA9B0B7),
            text_strong: hex(0x0C0E10),
            text: hex(0x1A1D21),
            text_soft: hex(0x3A4047),
            text_faint: hex(0x4D545C),
            signal: hex(0xE04306),
            signal_text: hex(0xA33204),
            claude: hex(0x04695B),
            dev_build: hex(0xC2620B),
            face: hex(0x4E545B),
            eyes: hex(0x45D3BF),
            inverse: hex(0x16181B),
            on_inverse: hex(0xFCFCFD),
            added: hex(0x146C37),
            added_back: clear(0x146C37, 0.13),
            removed: hex(0xAD2A1F),
            removed_back: clear(0xAD2A1F, 0.11),
            link: hex(0x1F62B8),
            selection: clear(0x1F62B8, 0.18),
            shadow: clear(0x14181C, 0.28),
            hues: Hues {
                blue: hex(0x245FAE),
                violet: hex(0x6440C4),
                rose: hex(0xA83770),
                amber: hex(0x7C5D08),
                sage: hex(0x256B49),
                back: 0.1,
                tint: 0.05,
            },
            keyword: hex(0x9A2F70),
            string: hex(0x336B1E),
            function: hex(0x1F58AD),
            number: hex(0x93500C),
            type_name: hex(0x0E6A62),
            comment: hex(0x5B6269),
            punctuation: hex(0x565C64),
        }
    }

    /// Moves the greys away from the background, or closer to it.
    fn spread(mut self, contrast: f32) -> Self {
        let base = self.pane.l;
        for color in [
            &mut self.text_soft,
            &mut self.text_faint,
            &mut self.line,
            &mut self.line_strong,
            &mut self.raised,
            &mut self.hover,
            &mut self.active,
            &mut self.comment,
            &mut self.punctuation,
        ] {
            color.l = (base + (color.l - base) * contrast).clamp(0., 1.);
        }
        self
    }

    /// Gives the colors of the user to the greys and to the accent. Each text stays readable.
    fn tinted(mut self, base: Option<Hsla>, accent: Option<Hsla>) -> Self {
        if let Some(base) = base {
            let dark = self.pane.l < 0.5;
            let light = if dark { base.l.min(0.2) } else { base.l.max(0.9) };
            let (moved, grey) = (light - self.pane.l, self.pane.s.max(0.01));
            let tint = |color: &mut Hsla, most: f32| {
                color.h = base.h;
                color.s = (base.s * color.s / grey).min(base.s).min(most);
            };
            for back in [
                &mut self.window,
                &mut self.pane,
                &mut self.raised,
                &mut self.hover,
                &mut self.active,
                &mut self.line,
                &mut self.line_strong,
            ] {
                tint(back, 0.6);
                back.l = (back.l + moved).clamp(0., 1.);
            }
            for text in [&mut self.text_soft, &mut self.text_faint, &mut self.comment, &mut self.punctuation] {
                tint(text, 0.2);
            }
        }
        if let Some(accent) = accent {
            (self.signal, self.signal_text) = (accent, accent);
        }
        if base.is_some() || accent.is_some() {
            let (pane, raised) = (self.pane, self.raised);
            for mark in [&mut self.signal, &mut self.claude, &mut self.dev_build] {
                *mark = readable(*mark, pane, 3.);
            }
            for text in [&mut self.text_soft, &mut self.text_faint, &mut self.signal_text] {
                *text = readable(readable(*text, raised, 4.5), pane, 4.5);
            }
            for text in [
                &mut self.link,
                &mut self.added,
                &mut self.removed,
                &mut self.keyword,
                &mut self.string,
                &mut self.function,
                &mut self.number,
                &mut self.type_name,
                &mut self.comment,
                &mut self.punctuation,
            ] {
                *text = readable(*text, pane, 4.5);
            }
            let back = self.hues.back;
            for hue in self.hues.all_mut() {
                *hue = readable_mark(*hue, pane, back);
            }
        }
        self
    }
}

/// Moves a hue away from the pane until it reads on its own mark, whose background moves with it.
fn readable_mark(mut hue: Hsla, pane: Hsla, back: f32) -> Hsla {
    let step = if luminance(pane) < 0.18 { 0.01 } else { -0.01 };
    while ratio(hue, over(hue.opacity(back), pane)) < 4.5 && (0.0..=1.).contains(&(hue.l + step)) {
        hue.l += step;
    }
    hue
}

/// The color that the eye sees: `front`, with its opacity, over `back`.
fn over(front: Hsla, back: Hsla) -> Hsla {
    let (f, b): (Rgba, Rgba) = (front.into(), back.into());
    let mix = |f: f32, b: f32| f * front.a + b * (1. - front.a);
    Rgba { r: mix(f.r, b.r), g: mix(f.g, b.g), b: mix(f.b, b.b), a: 1. }.into()
}

/// `#rrggbb`, with or without the first character.
pub fn parse_color(text: &str) -> Option<Hsla> {
    let digits = text.trim().trim_start_matches('#');
    let value = u32::from_str_radix(digits, 16).ok().filter(|_| digits.len() == 6)?;
    Some(hex(value))
}

fn luminance(color: Hsla) -> f32 {
    let Rgba { r, g, b, .. } = color.into();
    let part = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b)
}

/// The contrast ratio of WCAG, from 1 to 21.
fn ratio(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Moves the color away from what is behind it until the two have this ratio.
fn readable(mut color: Hsla, behind: Hsla, wanted: f32) -> Hsla {
    let step = if luminance(behind) < 0.18 { 0.01 } else { -0.01 };
    while ratio(color, behind) < wanted && (0.0..=1.).contains(&(color.l + step)) {
        color.l += step;
    }
    color
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub dark: bool,
    /// From 0.8 to 1.3.
    pub contrast: f32,
    /// From 0.85 to 1.2.
    pub text: f32,
    pub fonts: Fonts,
    /// The color of the greys and the accent. `None` gives the ones of the app.
    pub base: Option<Hsla>,
    pub accent: Option<Hsla>,
    /// The system asks for no movement.
    pub still: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self { dark: true, contrast: 1., text: 1., fonts: Fonts::default(), base: None, accent: None, still: false }
    }
}

/// The look that is on screen now.
pub struct Design {
    pub look: Look,
    pub palette: Palette,
    pub syntax: Arc<HighlightTheme>,
}

impl Global for Design {}

impl Design {
    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }
}

pub trait Tokens {
    fn colors(&self) -> &Palette;
}

impl Tokens for App {
    fn colors(&self) -> &Palette {
        &Design::global(self).palette
    }
}

impl Look {
    pub fn palette(&self) -> Palette {
        let palette = if self.dark { Palette::dark() } else { Palette::light() };
        palette.spread(self.contrast.clamp(0.8, 1.3)).tinted(self.base, self.accent)
    }

    pub fn apply(self, cx: &mut App) {
        style::set(self.text.clamp(0.85, 1.2), self.fonts);
        let palette = self.palette();
        let syntax = Arc::new(syntax(&palette, self.dark));
        toolkit(&palette, &syntax, self, cx);
        crate::code::block::install(syntax.clone(), cx);
        crate::prose::diagram::follow(&self, &palette, cx);
        cx.set_global(Design { look: self, palette, syntax });
        cx.refresh_windows();
    }
}

/// Gives our colors to the components of the toolkit: the inputs, the editor, the Markdown, the scrollbars.
fn toolkit(p: &Palette, syntax: &Arc<HighlightTheme>, look: Look, cx: &mut App) {
    Theme::change(if look.dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    Theme::update(cx, |theme| {
        // A scrollbar that fades after a scroll moves on its own.
        if look.still {
            theme.scrollbar_mode = ScrollbarMode::Always;
        }
        theme.font_family = SharedString::from(style::sans());
        theme.font_size = style::text(13.);
        theme.mono_font_family = SharedString::from(style::mono());
        theme.mono_font_size = style::text(12.5);
        theme.radius = px(size::RADIUS);
        theme.radius_lg = px(size::RADIUS_FLOATING);
        theme.shadow = false;
        theme.focus_ring = false;
        theme.highlight_theme = syntax.clone();

        let c = &mut theme.colors;
        c.background = p.pane;
        c.foreground = p.text;
        c.muted = p.raised;
        c.muted_foreground = p.text_faint;
        c.border = p.line;
        c.input = p.line_strong;
        c.ring = p.link;
        c.caret = p.text;
        c.selection = p.selection;
        c.link = p.link;
        c.link_hover = p.link;
        c.link_active = p.link;
        c.accent = p.hover;
        c.accent_foreground = p.text;
        c.primary = p.inverse;
        c.primary_hover = p.inverse;
        c.primary_active = p.inverse;
        c.primary_foreground = p.on_inverse;
        c.secondary = p.raised;
        c.secondary_hover = p.hover;
        c.secondary_active = p.active;
        c.secondary_foreground = p.text;
        c.popover = p.raised;
        c.popover_foreground = p.text;
        c.danger = p.removed;
        c.warning = p.number;
        c.success = p.added;
        c.info = p.link;
        c.list = p.raised;
        c.list_hover = p.hover;
        c.list_active = p.active;
        c.list_active_border = p.line_strong;
        c.scrollbar = p.pane.opacity(0.);
        c.scrollbar_thumb = p.line_strong;
        c.scrollbar_thumb_hover = p.text_faint;
        c.table = p.pane;
        c.table_head = p.raised;
        c.table_head_foreground = p.text_soft;
        c.table_row_border = p.line;
        c.table_hover = p.raised;
        c.overlay = p.window.opacity(0.5);
        c.window_border = p.line;
    });
}

fn syntax(p: &Palette, dark: bool) -> HighlightTheme {
    let code = |color: Hsla| {
        let Rgba { r, g, b, a } = color.into();
        let [r, g, b, a] = [r, g, b, a].map(|v| (v * 255.).round() as u8);
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    };
    let of = |color: Hsla| json!({ "color": code(color) });
    let theme = json!({
        "name": "app",
        "appearance": if dark { "dark" } else { "light" },
        "style": {
            "editor.background": code(p.pane),
            "editor.foreground": code(p.text),
            "editor.active_line.background": code(p.raised),
            "editor.line_number": code(p.text_faint),
            "editor.active_line_number": code(p.text),
            "error": code(p.removed),
            "warning": code(p.number),
            "info": code(p.link),
            "syntax": {
                "attribute": of(p.type_name), "boolean": of(p.number), "comment": of(p.comment),
                "comment_doc": of(p.comment), "constant": of(p.number), "constructor": of(p.type_name),
                "enum": of(p.type_name), "function": of(p.function), "keyword": of(p.keyword),
                "label": of(p.keyword), "number": of(p.number), "operator": of(p.punctuation),
                "preproc": of(p.keyword), "property": of(p.text), "punctuation": of(p.punctuation),
                "punctuation.bracket": of(p.punctuation), "punctuation.delimiter": of(p.punctuation),
                "punctuation.special": of(p.keyword), "string": of(p.string), "string.escape": of(p.number),
                "string.regex": of(p.string), "string.special": of(p.string), "tag": of(p.keyword),
                "title": json!({ "color": code(p.text), "font_weight": 600 }), "type": of(p.type_name),
                "variable": of(p.text), "variable.special": of(p.keyword), "variant": of(p.type_name),
                "link_text": of(p.link), "link_uri": of(p.link), "text.literal": of(p.string),
            },
        },
    });
    serde_json::from_value(theme).expect("the syntax theme follows the format of the toolkit")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_text_is_readable_on_each_background() {
        for (name, palette) in [("dark", Palette::dark()), ("light", Palette::light())] {
            for contrast in [1.0, 1.3] {
                let p = palette.spread(contrast);
                let texts = [
                    ("text", p.text),
                    ("soft", p.text_soft),
                    ("faint", p.text_faint),
                    ("signal", p.signal_text),
                    ("link", p.link),
                    ("added", p.added),
                    ("removed", p.removed),
                    ("keyword", p.keyword),
                    ("string", p.string),
                    ("function", p.function),
                    ("number", p.number),
                    ("type", p.type_name),
                    ("comment", p.comment),
                ];
                for (text, color) in texts {
                    let found = ratio(color, p.pane);
                    assert!(found >= 4.5, "{text} in {name} at {contrast} has a ratio of {found}");
                }
                for hue in [p.hues.blue, p.hues.violet, p.hues.rose, p.hues.amber, p.hues.sage] {
                    let found = ratio(hue, over(p.hues.behind(hue), p.pane));
                    assert!(found >= 4.5, "a hue in {name} at {contrast} has a ratio of {found} on its mark");
                    assert!(ratio(hue, p.raised) >= 4.5, "a hue in {name} on a card");
                }
                assert!(ratio(p.text_faint, p.window) >= 4.5 && ratio(p.text_faint, p.raised) >= 4.5, "{name}");
                assert!(ratio(p.on_inverse, p.inverse) >= 7.);
                for (mark, color) in [("claude", p.claude), ("dev", p.dev_build)] {
                    assert!(ratio(color, p.pane) >= 3. && ratio(color, p.window) >= 3., "{mark} in {name}");
                }
            }
        }
    }

    #[test]
    fn the_colors_of_the_user_stay_readable() {
        let bases = ["#1b2430", "#2a1f14", "#ffffff", "#000000", "#ff0000", "#fdf6e3"];
        let accents = ["#7c5cff", "#111111", "#fefefe", "#00c2a8"];
        for palette in [Palette::dark(), Palette::light()] {
            for (base, accent) in bases.iter().flat_map(|base| accents.iter().map(move |accent| (base, accent))) {
                let p = palette.tinted(parse_color(base), parse_color(accent));
                let dark = palette.pane.l < 0.5;
                assert_eq!(p.pane.l < 0.5, dark, "{base}: a dark theme stays dark");
                for text in [p.text, p.text_soft, p.text_faint, p.signal_text, p.link, p.keyword, p.comment, p.added] {
                    assert!(ratio(text, p.pane) >= 4.5, "{base} and {accent}: {}", ratio(text, p.pane));
                }
                for mark in [p.signal, p.claude, p.dev_build] {
                    assert!(ratio(mark, p.pane) >= 3., "{base} and {accent}");
                }
                for hue in [p.hues.blue, p.hues.violet, p.hues.rose, p.hues.amber, p.hues.sage] {
                    assert!(ratio(hue, over(p.hues.behind(hue), p.pane)) >= 4.5, "{base} and {accent}");
                }
            }
        }
        assert_eq!(Palette::dark().tinted(None, None), Palette::dark());
    }

    #[test]
    fn a_name_keeps_its_hue_and_the_names_use_each_hue() {
        let hues = Palette::dark().hues;
        assert_eq!(hues.of("sacha"), hues.of("Sacha"));
        let used: Vec<String> = (0..40).map(|at| format!("{:?}", hues.of(&format!("name{at}")))).collect();
        for hue in [hues.blue, hues.violet, hues.rose, hues.amber, hues.sage] {
            assert!(used.contains(&format!("{hue:?}")), "{hue:?} is never used");
        }
    }

    #[test]
    fn a_color_has_six_digits() {
        assert_eq!(parse_color("#FF6A2B"), Some(hex(0xFF6A2B)));
        assert_eq!(parse_color(" ff6a2b "), Some(hex(0xFF6A2B)));
        for wrong in ["", "#fff", "#ff6a2", "#gg6a2b", "red"] {
            assert_eq!(parse_color(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_syntax_theme_is_valid() {
        use gpui_kit::base::input::HighlightStyleResolver as _;
        let palette = Palette::dark();
        let theme = syntax(&palette, true);
        for name in ["keyword", "string", "function", "comment", "type", "number"] {
            assert!(theme.style(name).and_then(|s| s.color).is_some(), "{name}");
        }
    }
}
