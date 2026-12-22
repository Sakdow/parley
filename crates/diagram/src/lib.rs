//! A Mermaid diagram as a picture. The crate reads no file of a diagram and asks no server: an image that a diagram
//! names stays out of the picture.

mod contrast;
mod fonts;
mod style;

pub use style::{Rgb, Style};

use fonts::{Letters, Ruler};
use merman::{
    OperationControl, RenderError, RenderOutput, RenderRequest, Renderer, SvgRequest, render::SvgEnvironment,
};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{ImageHrefResolver, Options, Tree},
};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

pub mod limits {
    /// Bytes of the text of one diagram.
    pub const SOURCE: usize = 256 * 1024;
    /// Pixels of one side of a picture. The graphics card takes no larger one.
    pub const SIDE: u32 = 8192;
}

/// Why a text gives no picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    pub text: String,
    /// The line of the text, from 1.
    pub line: Option<usize>,
}

impl Fault {
    fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), line: None }
    }
}

pub struct Painter {
    fonts: fonts::Fonts,
}

/// A diagram with its place for each shape. It gives a sharp picture at any size.
pub struct Drawing {
    tree: Tree,
}

/// What a picture shows of a drawing, in the pixels of the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub scale: f32,
    pub left: f32,
    pub top: f32,
    pub width: u32,
    pub height: u32,
}

/// The pixels go from the top left, in the order blue, green, red, opacity.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Painter {
    pub fn new(fonts: Vec<&'static [u8]>) -> Self {
        Self { fonts: fonts::Fonts::new(fonts) }
    }

    #[tracing::instrument(skip_all, fields(bytes = source.len()))]
    pub fn draw(&self, source: &str, style: &Style) -> Result<Drawing, Fault> {
        if source.len() > limits::SOURCE {
            return Err(Fault::new("the diagram is too long"));
        }
        // A fault of the library must cost one picture, not the window.
        catch_unwind(AssertUnwindSafe(|| self.lay_out(source, style)))
            .unwrap_or_else(|_| Err(Fault::new("the diagram has a shape that the app cannot draw")))
    }

    fn lay_out(&self, source: &str, style: &Style) -> Result<Drawing, Fault> {
        let source = contrast::readable(source, style);
        let fonts = self.fonts.for_text(&source, style);
        let ruler = Ruler::new(fonts.clone());
        let theme = style.theme().map_err(|error| Fault::new(error.to_string()))?;
        let request = SvgRequest::default()
            .with_environment(SvgEnvironment::default().with_line_width_measurer(move |text, style| {
                let (family, weight) = (style.font_family.as_deref(), style.font_weight.as_deref());
                ruler
                    .width(text, &Letters { family, weight, slant: style.font_style.as_deref(), size: style.font_size })
            }))
            .with_native_theme(theme)
            .with_auto_output_profile();
        let output = Renderer::new().render(RenderRequest::svg(source.as_ref(), OperationControl::new(), request));
        let svg = match output {
            Ok(RenderOutput::Svg(Some(svg))) => svg,
            Ok(_) | Err(RenderError::NoDiagram) => return Err(Fault::new("the first line names no kind of diagram")),
            Err(RenderError::Parse(error)) => {
                let start = error.terminal_diagnostic_details().span.map(|span| span.start.min(source.len()));
                let line = start.map(|start| source.bytes().take(start).filter(|byte| *byte == b'\n').count());
                return Err(Fault { text: one_line(&error.to_string()), line: line.map(|line| line + 1) });
            }
            Err(error) => return Err(Fault::new(one_line(&error.to_string()))),
        };
        let options = Options {
            font_family: style.sans.clone(),
            fontdb: fonts,
            image_href_resolver: ImageHrefResolver {
                resolve_data: Box::new(|_, _, _| None),
                resolve_string: Box::new(|_, _| None),
            },
            ..Options::default()
        };
        let tree = Tree::from_str(svg.svg(), &options).map_err(|error| Fault::new(error.to_string()))?;
        Ok(Drawing { tree })
    }
}

impl Drawing {
    pub fn width(&self) -> f32 {
        self.tree.size().width()
    }

    pub fn height(&self) -> f32 {
        self.tree.size().height()
    }

    /// The picture of a part of the drawing. A side larger than the graphics card takes is cut.
    #[tracing::instrument(skip_all, fields(scale = part.scale, width = part.width, height = part.height))]
    pub fn picture(&self, part: Part) -> Option<Picture> {
        let mut pixmap = Pixmap::new(part.width.min(limits::SIDE), part.height.min(limits::SIDE))?;
        let place = Transform::from_scale(part.scale, part.scale).post_translate(-part.left, -part.top);
        resvg::render(&self.tree, place, &mut pixmap.as_mut());
        let (width, height) = (pixmap.width(), pixmap.height());
        let mut pixels = Vec::with_capacity(pixmap.data().len());
        for pixel in pixmap.pixels() {
            let color = pixel.demultiply();
            pixels.extend([color.blue(), color.green(), color.red(), color.alpha()]);
        }
        Some(Picture { width, height, pixels })
    }
}

fn one_line(text: &str) -> String {
    text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default().to_string()
}

/// The fonts that a drawing uses. The app shares them between the diagrams.
pub(crate) type Faces = Arc<resvg::usvg::fontdb::Database>;
