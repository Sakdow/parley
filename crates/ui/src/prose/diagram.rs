//! A Mermaid block as a drawing. The work runs beside the window: a frame only looks for a drawing that is ready.

use super::code;
use crate::{
    Button, CopyButton, Design, Icon, Layout as _, Look, Palette, Tokens as _, Type as _, assets, size, style,
};
use diagram::{Drawing, Fault, Painter, Part, Picture, Style};
use gpui_kit::{
    Action, AnyElement, App, Bounds, Div, Global, Hsla, Pixels, RenderImage, Rgba, SharedString, Task, Window, canvas,
    component::text::{MarkdownExtensions, MarkdownNode, MarkdownParseContext, markdown_ast::Node},
    div,
    prelude::*,
    px,
};
use image::{Frame, RgbaImage};
use std::{
    borrow::Cow,
    collections::HashMap,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    sync::{Arc, LazyLock},
};

/// Opens a diagram in its own page. The window does it.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = prose, no_json)]
pub struct ExpandDiagram(pub SharedString);

const NAME: &str = "diagram";
/// A taller diagram is cut in the text, and its own page shows it whole.
const TALLEST: f32 = 480.;
/// The place of a diagram that is not drawn yet.
const WAITING: f32 = 120.;
/// How many diagrams stay ready, and the bytes of their pictures.
const KEPT: usize = 120;
const KEPT_BYTES: usize = 96 * 1024 * 1024;

/// The fonts of the app, and those of the system if a diagram needs them. Only a task beside the window reads it.
pub(super) static PAINTER: LazyLock<Painter> = LazyLock::new(|| {
    let own = assets::fonts().into_iter().filter_map(|font| match font {
        Cow::Borrowed(font) => Some(font),
        Cow::Owned(_) => None,
    });
    Painter::new(own.collect())
});

/// The text of one diagram, with the name of its drawing.
#[derive(Clone, PartialEq)]
pub struct Source {
    pub text: SharedString,
    key: u64,
}

impl Source {
    pub fn new(text: impl Into<SharedString>) -> Self {
        let text = text.into();
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        Self { key: hasher.finish(), text }
    }
}

/// The drawings with the colors that are on screen now.
struct Diagrams {
    style: Arc<Style>,
    known: HashMap<u64, Known>,
    clock: u64,
}

impl Global for Diagrams {}

struct Known {
    state: State,
    /// The sizes that the screen asked for. The last one is the newest.
    pictures: Vec<Painted>,
    painting: Option<Task<()>>,
    as_source: bool,
    used: u64,
}

#[derive(Clone)]
enum State {
    Drawing,
    Ready(Arc<Drawing>),
    Failed(Arc<Fault>),
}

struct Painted {
    width: u32,
    image: Arc<RenderImage>,
    bytes: usize,
}

/// Takes the colors and the fonts of a look. The drawings of the look before go.
pub fn follow(look: &Look, c: &Palette, cx: &mut App) {
    let style = Arc::new(style_of(look, c));
    if cx.try_global::<Diagrams>().is_some_and(|diagrams| diagrams.style == style) {
        return;
    }
    let before = cx.try_global::<Diagrams>().is_some().then(|| cx.remove_global::<Diagrams>());
    cx.set_global(Diagrams { style, known: HashMap::new(), clock: 0 });
    for painted in before.into_iter().flat_map(|before| before.known.into_values()).flat_map(|known| known.pictures) {
        cx.drop_image(painted.image, None);
    }
}

fn style_of(look: &Look, c: &Palette) -> Style {
    let between = |one: Hsla, other: Hsla, part: f32| {
        let (one, other) = (Rgba::from(one), Rgba::from(other));
        let mix = |one: f32, other: f32| ((one + (other - one) * part) * 255.).round() as u8;
        [mix(one.r, other.r), mix(one.g, other.g), mix(one.b, other.b)]
    };
    let plain = |color: Hsla| between(color, color, 0.);
    Style {
        dark: look.dark,
        sans: style::sans().into(),
        mono: style::mono().into(),
        canvas: plain(c.pane),
        node: plain(c.raised),
        group: between(c.pane, c.raised, 0.5),
        note: plain(c.hover),
        marked: between(c.pane, c.hues.blue, 0.16),
        border: plain(c.line_strong),
        line: plain(c.text_faint),
        text: plain(c.text),
        soft: plain(c.text_soft),
        accent: plain(c.hues.blue),
        info: plain(c.link),
        success: plain(c.added),
        warning: plain(c.hues.amber),
        danger: plain(c.removed),
    }
}

impl Diagrams {
    fn touch(&mut self, key: u64) -> Option<&mut Known> {
        self.clock += 1;
        let known = self.known.get_mut(&key)?;
        known.used = self.clock;
        Some(known)
    }

    /// Takes out the drawings and the pictures that the screen did not use for the longest time.
    fn make_room(&mut self) -> Vec<Arc<RenderImage>> {
        let mut out = Vec::new();
        let bytes = |known: &Known| known.pictures.iter().map(|painted| painted.bytes).sum::<usize>();
        let mut total: usize = self.known.values().map(bytes).sum();
        while self.known.len() > KEPT || (total > KEPT_BYTES && self.known.len() > 1) {
            let Some(oldest) = self.known.iter().min_by_key(|(_, known)| known.used).map(|(key, _)| *key) else {
                break;
            };
            let Some(known) = self.known.remove(&oldest) else { break };
            total -= bytes(&known);
            out.extend(known.pictures.into_iter().map(|painted| painted.image));
        }
        out
    }
}

/// Starts the drawing if nobody asked for it yet.
fn state(source: &Source, cx: &mut App) -> State {
    if let Some(known) = cx.global_mut::<Diagrams>().touch(source.key) {
        return known.state.clone();
    }
    let (style, text, key) = (cx.global::<Diagrams>().style.clone(), source.text.clone(), source.key);
    let work = cx.background_executor().spawn({
        let style = style.clone();
        async move { PAINTER.draw(&text, &style) }
    });
    let task = cx.spawn(async move |cx| {
        let state = match work.await {
            Ok(drawing) => State::Ready(Arc::new(drawing)),
            Err(fault) => State::Failed(Arc::new(fault)),
        };
        cx.update(|cx| {
            let diagrams = cx.global_mut::<Diagrams>();
            if let Some(known) = diagrams.known.get_mut(&key).filter(|_| diagrams.style == style) {
                known.state = state;
                known.painting = None;
                cx.refresh_windows();
            }
        });
    });
    let diagrams = cx.global_mut::<Diagrams>();
    let used = diagrams.clock;
    let known = Known { state: State::Drawing, pictures: Vec::new(), painting: Some(task), as_source: false, used };
    diagrams.known.insert(key, known);
    for image in diagrams.make_room() {
        cx.drop_image(image, None);
    }
    State::Drawing
}

/// The picture at this width, or the nearest one until it is ready.
fn picture(key: u64, drawing: &Arc<Drawing>, part: Part, cx: &mut App) -> Option<Arc<RenderImage>> {
    let known = cx.global_mut::<Diagrams>().touch(key)?;
    if let Some(painted) = known.pictures.iter().find(|painted| painted.width == part.width) {
        return Some(painted.image.clone());
    }
    let nearest = known.pictures.last().map(|painted| painted.image.clone());
    if known.painting.is_some() {
        return nearest;
    }
    let style = cx.global::<Diagrams>().style.clone();
    let work = cx.background_executor().spawn({
        let drawing = drawing.clone();
        async move { drawing.picture(part).and_then(image_of) }
    });
    let task = cx.spawn(async move |cx| {
        let image = work.await;
        cx.update(|cx| {
            let diagrams = cx.global_mut::<Diagrams>();
            let Some(known) = diagrams.known.get_mut(&key).filter(|_| diagrams.style == style) else { return };
            known.painting = None;
            let Some((image, bytes)) = image else { return };
            // The same diagram can show in two windows with two widths.
            let mut out = Vec::new();
            if known.pictures.len() > 1 {
                out.push(known.pictures.remove(0).image);
            }
            known.pictures.push(Painted { width: part.width, image, bytes });
            out.extend(diagrams.make_room());
            for image in out {
                cx.drop_image(image, None);
            }
            cx.refresh_windows();
        });
    });
    if let Some(known) = cx.global_mut::<Diagrams>().known.get_mut(&key) {
        known.painting = Some(task);
    }
    nearest
}

/// The picture for the graphics card, and its bytes.
pub(super) fn image_of(picture: Picture) -> Option<(Arc<RenderImage>, usize)> {
    let bytes = picture.pixels.len();
    let pixels = RgbaImage::from_raw(picture.width, picture.height, picture.pixels)?;
    Some((Arc::new(RenderImage::new(vec![Frame::new(pixels)])), bytes))
}

pub fn install(blocks: MarkdownExtensions) -> MarkdownExtensions {
    blocks.block_parser(read).block_renderer(NAME, |node, window, cx| match node.data::<Source>() {
        Some(source) => block(source, window, cx),
        None => div().into_any_element(),
    })
}

/// A block stays code until its last fence, so a text that Claude writes now shows the source first.
fn read(node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
    let Node::Code(code) = node else { return None };
    let written = cx.node_source(node)?;
    if !is_diagram(code.lang.as_deref()?) || !is_closed(written) {
        return None;
    }
    let source = Source::new(code.value.clone());
    let text = source.text.clone();
    Some(MarkdownNode::new(NAME, source).text(text).markdown(written.to_string()).accessibility_label("Diagram"))
}

pub fn is_diagram(language: &str) -> bool {
    ["mermaid", "mmd"].iter().any(|name| language.eq_ignore_ascii_case(name))
}

fn is_closed(written: &str) -> bool {
    let fence = |line: &str| {
        let line = line.trim_matches(|c: char| c.is_whitespace() || c == '>');
        line.len() >= 3 && (line.bytes().all(|byte| byte == b'`') || line.bytes().all(|byte| byte == b'~'))
    };
    written.lines().count() > 1 && written.lines().last().is_some_and(fence)
}

/// One diagram in a text.
pub fn block(source: &Source, window: &mut Window, cx: &mut App) -> AnyElement {
    let c = *cx.colors();
    let key = source.key;
    let copy = CopyButton::new("copy-diagram", source.text.clone(), "Copy source");
    let drawing = match state(source, cx) {
        State::Failed(fault) => {
            let head = code::line("mermaid".into(), cx).child(copy);
            return code::plain(head, source.text.clone(), Some(why(&fault).into()), cx).into_any_element();
        }
        State::Drawing => return frame(&c).h(px(WAITING)).into_any_element(),
        State::Ready(drawing) => drawing,
    };
    let turn = move |as_source: bool| {
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            if let Some(known) = cx.global_mut::<Diagrams>().known.get_mut(&key) {
                known.as_source = as_source;
            }
            cx.refresh_windows();
        }
    };
    if cx.global::<Diagrams>().known.get(&key).is_some_and(|known| known.as_source) {
        let back = Button::new("show-diagram", "Diagram").small().quiet().on_click(turn(false));
        let head = code::line("mermaid".into(), cx).child(back).child(copy);
        return code::plain(head, source.text.clone(), None, cx).into_any_element();
    }
    let expand = ExpandDiagram(source.text.clone());
    let open = move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
        window.dispatch_action(Box::new(expand.clone()), cx);
    };
    let is_cut = drawing.height() > TALLEST;
    let tools = div()
        .absolute()
        .top(px(8.))
        .right(px(8.))
        .row()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(8.))
        .bg(c.raised)
        .border_1()
        .border_color(c.line)
        .type_small()
        .when(!is_cut, |el| el.opacity(0.).group_hover(NAME, |s| s.opacity(1.)))
        .child(Button::new("show-source", "Source").small().quiet().on_click(turn(true)))
        .child(copy)
        .child(Button::icon("expand-diagram", Icon::Expand, "Open diagram").small().on_click(open.clone()));
    let scale = window.scale_factor();
    let (width, height) = (drawing.width(), drawing.height());
    let shown = canvas(
        move |bounds: Bounds<Pixels>, _, cx| {
            let wide = (f32::from(bounds.size.width) * scale).round();
            let zoom = wide / width;
            let tall = (height * zoom).min(TALLEST * scale).ceil();
            let part = Part { scale: zoom, left: 0., top: 0., width: wide as u32, height: tall as u32 };
            picture(key, &drawing, part, cx)
        },
        |bounds, image, window, _| {
            let Some(image) = image else { return };
            let size = image.size(0);
            let tall = bounds.size.width * (size.height.0 as f32 / size.width.0.max(1) as f32);
            let place = Bounds { size: gpui_kit::size(bounds.size.width, tall), ..bounds };
            let _ = window.paint_image(place, place, Default::default(), image, 0, false);
        },
    );
    frame(&c)
        .id(("diagram", key))
        .group(NAME)
        .relative()
        // A cut drawing goes on to the edge of its frame.
        .when(is_cut, |el| el.pb_0().overflow_hidden())
        .child(
            div()
                .w_full()
                .max_h(px(TALLEST))
                .overflow_hidden()
                .flex()
                .justify_center()
                .child(shown.w(px(width)).max_w_full().aspect_ratio(width / height).flex_none()),
        )
        .child(tools)
        .cursor_pointer()
        .on_click(open)
        .into_any_element()
}

fn frame(c: &Palette) -> Div {
    div().w_full().p(px(18.)).rounded(px(size::RADIUS_CARD)).border_1().border_color(c.line).bg(c.pane)
}

pub(super) fn why(fault: &Fault) -> String {
    // The library starts with the kind of the diagram, which the source shows already.
    let text = fault.text.strip_prefix("Diagram parse error").and_then(|text| text.split_once(": "));
    let text = text.map_or(fault.text.as_str(), |(_, text)| text).trim_end_matches('.');
    match fault.line {
        Some(line) => format!("Can’t draw line {line}: {text}"),
        None => format!("Can’t draw: {text}"),
    }
}

/// The colors of the drawings on screen now, for the page of one diagram.
pub(super) fn style_now(cx: &App) -> Arc<Style> {
    match cx.try_global::<Diagrams>() {
        Some(diagrams) => diagrams.style.clone(),
        None => {
            let design = Design::global(cx);
            Arc::new(style_of(&design.look, &design.palette))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_a_diagram_after_its_last_fence() {
        assert!(is_closed("```mermaid\nflowchart LR\n```"));
        assert!(is_closed("> ```mermaid\n> flowchart LR\n> ```"));
        assert!(is_closed("~~~mermaid\nflowchart LR\n~~~\n"));
        assert!(!is_closed("```mermaid"));
        assert!(!is_closed("```mermaid\nflowchart LR"));
        assert!(!is_closed("```mermaid\nflowchart LR\n``"));
    }

    #[test]
    fn a_fault_names_its_line_and_not_its_library() {
        let fault = Fault { text: "Diagram parse error (flowchart-v2): expected ]".into(), line: Some(3) };
        assert_eq!(why(&fault), "Can’t draw line 3: expected ]");
        assert_eq!(why(&Fault { text: "too long".into(), line: None }), "Can’t draw: too long");
    }
}
