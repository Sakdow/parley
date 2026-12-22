use merman::theme::{Appearance, ThemeCompiler, ThemeError, ThemeSelection};
use serde_json::json;

pub type Rgb = [u8; 3];

/// The colors and the fonts of the app, by their role in a diagram.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Style {
    pub dark: bool,
    pub sans: String,
    pub mono: String,
    pub canvas: Rgb,
    pub node: Rgb,
    pub group: Rgb,
    pub note: Rgb,
    pub marked: Rgb,
    pub border: Rgb,
    pub line: Rgb,
    pub text: Rgb,
    pub soft: Rgb,
    pub accent: Rgb,
    pub info: Rgb,
    pub success: Rgb,
    pub warning: Rgb,
    pub danger: Rgb,
}

impl Style {
    pub(crate) fn theme(&self) -> Result<ThemeSelection, ThemeError> {
        let theme = json!({
            "schema_version": 2, "id": "app", "name": "app", "extends": "studio",
            "typography": {
                "sans": [self.sans, "sans-serif"], "mono": [self.mono, "monospace"],
                "base_size_px": 13, "title_weight": 500, "label_weight": 400,
            },
            "form": {
                "density": "balanced", "radius": 8, "container_radius": 10, "stroke_width": 1, "connector_width": 1.35,
                "edge_style": "curved", "marker_style": "filled", "edge_label_bg": "canvas", "elevation": "flat",
            },
            "appearances": { "dark": self.appearance(), "light": self.appearance() },
        });
        let appearance = if self.dark { Appearance::Dark } else { Appearance::Light };
        ThemeCompiler::new().compile_json(theme.to_string().as_bytes(), Some(appearance)).map(ThemeSelection::compiled)
    }

    fn appearance(&self) -> serde_json::Value {
        json!({
            "seed": { "canvas": hex(self.canvas), "accent": hex(self.accent) },
            "roles": {
                "canvas": hex(self.canvas),
                "surface.node": hex(self.node),
                "surface.container": hex(self.group),
                "surface.callout": hex(self.note),
                "surface.emphasis": hex(self.marked),
                "stroke.border": hex(self.border),
                "stroke.connector": hex(self.line),
                "stroke.guide": hex(self.border),
                "text.primary": hex(self.text),
                "text.muted": hex(self.soft),
                "text.title": hex(self.text),
                "text.callout": hex(self.text),
                "text.on_emphasis": hex(self.text),
                "status.info": hex(self.info),
                "status.success": hex(self.success),
                "status.warn": hex(self.warning),
                "status.danger": hex(self.danger),
            },
        })
    }
}

pub(crate) fn hex([red, green, blue]: Rgb) -> String {
    format!("#{red:02X}{green:02X}{blue:02X}")
}
