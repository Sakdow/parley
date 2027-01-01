//! A file that goes with a message: a picture that develops in its frame, or a line with the name and the size.

use super::{OnClick, icon, picture::picture_pixels};
use crate::{
    Icon, Layout as _, Tokens as _, Type as _, motion,
    pixel::{Develop, DevelopFacts, Points, Progress, SHOT_HIGH, SHOT_WIDE, Shot},
    size,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Corners, Div, ElementId, Entity, FontWeight, ObjectFit, SharedString, Task,
    TestSupportExt as _, Window, accesskit::Role, div, img, prelude::*, px,
};
use std::{path::Path, sync::Arc, time::Duration};

/// The names of the files that the window can draw.
const PICTURES: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "tiff"];
/// A larger file shows its name and its size.
const LARGEST: u64 = 64 << 20;
const SMALL: (f32, f32) = (SHOT_WIDE as f32 / 4., SHOT_HIGH as f32 / 4.);
/// The height of a line of the list, and the lines that show before the list scrolls.
pub const ATTACHED_LINE: f32 = 47.;
pub const ATTACHED_LINES: usize = 4;
/// How long a picture takes to go away.
pub const ATTACHED_LEAVES: Duration = Duration::from_millis(200);

enum State {
    Reads,
    Picture(Arc<Shot>),
    /// The window cannot draw it.
    File,
    Folder,
    Missing,
}

/// The view of one file. Its parts are [`attached_picture`] and [`attached_line`].
pub struct Attached {
    name: SharedString,
    /// The size of a picture in pixels, and the size of the file.
    facts: SharedString,
    state: State,
    from: Option<(i32, i32)>,
    leaves: bool,
    /// The name says that it is a picture.
    drawable: bool,
    path: Arc<Path>,
    size: Option<(u32, u32)>,
    bytes: u64,
    _read: Task<()>,
}

struct Read {
    shot: Option<Shot>,
    size: Option<(u32, u32)>,
    bytes: u64,
    folder: bool,
}

impl Attached {
    /// Reads the file on the background pool. `weight` gives the words of a number of bytes. A picture that the user
    /// drops develops `from` a place of its frame.
    pub fn open(path: Arc<Path>, weight: fn(u64) -> String, from: Option<(i32, i32)>, cx: &mut Context<Self>) -> Self {
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let drawable = is_drawable(&path);
        let read = {
            let path = path.clone();
            cx.background_spawn(async move { read(&path) })
        };
        let read = cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| this.put(read, weight, cx));
        });
        cx.on_release(|this, cx| {
            if let State::Picture(shot) = &this.state {
                cx.drop_image(shot.image.clone(), None);
            }
        })
        .detach();
        Self {
            name: name.into(),
            facts: "".into(),
            state: State::Reads,
            from,
            leaves: false,
            drawable,
            path,
            size: None,
            bytes: 0,
            _read: read,
        }
    }

    fn put(&mut self, read: Option<Read>, weight: fn(u64) -> String, cx: &mut Context<Self>) {
        let Some(read) = read else {
            (self.state, self.facts) = (State::Missing, "Not found".into());
            return cx.notify();
        };
        let weight = weight(read.bytes);
        (self.size, self.bytes) = (read.size, read.bytes);
        self.facts = match read.size {
            Some((width, height)) => format!("{width} × {height}, {weight}").into(),
            None if read.folder => "Folder".into(),
            None => weight.into(),
        };
        let without = if read.folder { State::Folder } else { State::File };
        self.state = read.shot.map_or(without, |shot| State::Picture(Arc::new(shot)));
        cx.notify();
    }

    /// The file has a picture, or it can have one.
    pub fn is_picture(&self) -> bool {
        match self.state {
            State::Reads => self.drawable,
            State::Picture(_) => true,
            State::File | State::Folder | State::Missing => false,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The size of the picture in pixels, and the size of the file.
    pub fn size(&self) -> (Option<(u32, u32)>, u64) {
        (self.size, self.bytes)
    }

    pub fn name(&self) -> SharedString {
        self.name.clone()
    }

    /// The picture goes away the way that it came.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.leaves = true;
        cx.notify();
    }

    fn develops(&self) -> bool {
        self.from.is_some()
    }

    fn frame(&self, small: bool, cx: &App) -> AnyElement {
        let (width, height) = if small { SMALL } else { (SHOT_WIDE as f32, SHOT_HIGH as f32) };
        let radius = px(if small { 4. } else { size::RADIUS_FIELD });
        let shot = match &self.state {
            State::Picture(shot) => Some(shot.clone()),
            State::Reads => None,
            State::File | State::Folder | State::Missing => {
                let glyph = match self.state {
                    State::File => Icon::File,
                    State::Folder => Icon::Folder,
                    _ => Icon::Warning,
                };
                let sheet = div().flex().items_center().justify_center().flex_none();
                let glyph = icon(glyph).size(px(size::ICON)).text_color(cx.colors().text_soft);
                return sheet
                    .w(px(width))
                    .h(px(height))
                    .rounded(radius)
                    .bg(cx.colors().hover)
                    .child(glyph)
                    .into_any_element();
            }
        };
        let under = shot.as_ref().filter(|_| !self.leaves).map(|shot| {
            let picture = img(shot.image.clone()).object_fit(ObjectFit::Cover).size_full().rounded(radius);
            div().absolute().top_0().left_0().size_full().child(picture)
        });
        let facts = DevelopFacts { shot, from: self.from, leaves: self.leaves, small };
        let develops = self.develops() || self.leaves || matches!(self.state, State::Reads);
        let over = develops.then(|| Points::<Develop>::new("develops", facts).corners(Corners::all(radius)));
        let frame = div().relative().flex_none().w(px(width)).h(px(height)).children(under);
        frame.children(over.map(|over| div().absolute().top_0().left_0().child(over))).into_any_element()
    }
}

fn is_drawable(path: &Path) -> bool {
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase());
    extension.is_some_and(|extension| PICTURES.contains(&extension.as_str()))
}

fn read(path: &Path) -> Option<Read> {
    // rules: allow(frame) a task of the background pool reads the file.
    let facts = std::fs::metadata(path).ok()?;
    let (folder, bytes) = (facts.is_dir(), facts.len());
    let pixels = (!folder && is_drawable(path) && bytes <= LARGEST).then(|| picture_pixels(path)).and_then(|pixels| {
        pixels.inspect_err(|error| tracing::info!(%error, "a file of the message is not an image")).ok()
    });
    let size = pixels.as_ref().map(|pixels| pixels.dimensions());
    Some(Read { shot: pixels.as_ref().map(Shot::of), size, bytes, folder })
}

fn cross(name: &SharedString, remove: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, cx: &App) -> AnyElement {
    let c = *cx.colors();
    div()
        .id("remove")
        .test_support()
        .role(Role::Button)
        .aria_label(format!("Remove {name}"))
        .tab_index(0)
        .flex_none()
        .p(px(6.))
        .rounded(px(size::RADIUS))
        .text_color(c.text_soft)
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover).text_color(c.text))
        .focus_visible(move |s| s.bg(c.hover))
        .child(icon(Icon::Close).size(px(size::ICON_SMALL)))
        .on_click(remove)
        .into_any_element()
}

fn words(file: &Attached, cx: &App) -> Div {
    let c = cx.colors();
    let facts =
        div().type_small().text_color(if matches!(file.state, State::Missing) { c.removed } else { c.text_faint });
    let name = div().w_full().truncate().font_weight(FontWeight::MEDIUM).text_color(c.text_strong);
    div().col().fill().gap(px(1.)).child(name.child(file.name.clone())).child(facts.child(file.facts.clone()))
}

/// The only picture of a message, with its name beside it. Without `remove`, the picture goes away.
pub fn attached_picture(
    id: impl Into<ElementId>,
    file: &Entity<Attached>,
    remove: Option<OnClick>,
    cx: &App,
) -> AnyElement {
    let own = file.read(cx);
    let is_ready = matches!(own.state, State::Picture(_));
    let bar = (own.develops() && is_ready && !own.leaves && !motion::is_still(cx))
        .then(|| Points::<Progress>::new("progress", true));
    let words = words(own, cx).child(div().h(px(4.)).mt(px(8.)).children(bar));
    let cross = remove.map(|remove| cross(&own.name, move |event, window, cx| remove(event, window, cx), cx));
    div()
        .id(id)
        .test_support()
        .aria_label(own.name.clone())
        .flex()
        .items_start()
        .gap(px(14.))
        .w_full()
        .child(own.frame(false, cx))
        .child(words.when(own.leaves, |words| words.opacity(0.)))
        .children(cross)
        .into_any_element()
}

/// A file of a message on its line. `remove` is absent for a message that left.
pub fn attached_line(
    id: impl Into<ElementId>,
    file: &Entity<Attached>,
    remove: Option<OnClick>,
    cx: &App,
) -> AnyElement {
    let own = file.read(cx);
    let cross = remove.map(|remove| cross(&own.name, move |event, window, cx| remove(event, window, cx), cx));
    let label = match own.state {
        State::Folder => format!("{}, folder", own.name).into(),
        _ => own.name.clone(),
    };
    div()
        .id(id)
        .test_support()
        .aria_label(label)
        .row()
        .gap(px(12.))
        .w_full()
        .h(px(ATTACHED_LINE))
        .child(own.frame(true, cx))
        .child(words(own, cx))
        .children(cross)
        .into_any_element()
}

/// The files of a message, one after the other.
pub fn attached_row(files: Vec<AnyElement>) -> Div {
    div().row().flex_wrap().gap(px(6.)).children(files)
}

/// A picture of a message that left. A click opens it.
pub fn attached_sent(id: impl Into<ElementId>, file: &Entity<Attached>, open: Option<OnClick>, cx: &App) -> AnyElement {
    let (own, c) = (file.read(cx), *cx.colors());
    div()
        .id(id)
        .test_support()
        .role(Role::Image)
        .aria_label(own.name.clone())
        .rounded(px(size::RADIUS_FIELD))
        .child(own.frame(false, cx))
        .when_some(open, |el, open| {
            el.cursor_pointer()
                .tab_index(0)
                .border_1()
                .border_color(c.line.opacity(0.))
                .focus_visible(move |s| s.border_color(c.text_strong))
                .on_click(move |event, window, cx| open(event, window, cx))
        })
        .into_any_element()
}
