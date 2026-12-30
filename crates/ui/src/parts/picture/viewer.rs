//! One picture at the size of its place. The user zooms in it, moves it, copies it, or opens it in the image app of the
//! system.

use super::{Picture, PictureChanged, PictureMouse, PictureSource, copy};
use crate::{Button, Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    App, ClickEvent, Context, DismissEvent, Div, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    SharedString, Subscription, Task, TestSupportExt as _, Window, div, prelude::*, px,
};
use std::{path::Path, sync::Arc, time::Duration};

/// How long the button says how the copy went.
const SAID: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Copying {
    Ready,
    Done,
    Failed,
}

pub struct PictureViewer {
    path: Arc<Path>,
    picture: Entity<Picture>,
    facts: String,
    focus: FocusHandle,
    copying: Copying,
    said: Task<()>,
    _changed: Subscription,
}

impl EventEmitter<DismissEvent> for PictureViewer {}

impl PictureViewer {
    /// `real` is the size of the image in the file, and `facts` is the line that the bar shows about it.
    pub fn new(path: Arc<Path>, real: Option<(u32, u32)>, facts: String, cx: &mut Context<Self>) -> Self {
        let picture = cx.new(|cx| {
            let mut picture = Picture::new("Image", cx).mouse(PictureMouse::Viewer);
            picture.show(PictureSource::File { path: path.clone(), version: "".into() }, real, cx);
            picture
        });
        let changed = cx.subscribe(&picture, |_, _, _: &PictureChanged, cx| cx.notify());
        let focus = cx.focus_handle();
        Self { path, picture, facts, focus, copying: Copying::Ready, said: Task::ready(()), _changed: changed }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let copied = copy::copy_image(self.path.to_path_buf(), cx);
        self.said = cx.spawn(async move |this, cx| {
            let copying = match copied.await {
                Ok(()) => Copying::Done,
                Err(error) => {
                    tracing::warn!(code = "ui.copy_image", %error, "The image was not copied");
                    Copying::Failed
                }
            };
            let _ = this.update(cx, |this, cx| this.say(copying, cx));
            cx.background_executor().timer(SAID).await;
            let _ = this.update(cx, |this, cx| this.say(Copying::Ready, cx));
        });
    }

    fn say(&mut self, copying: Copying, cx: &mut Context<Self>) {
        self.copying = copying;
        cx.notify();
    }

    /// `None` fits the picture to its place.
    pub fn set_zoom(&mut self, zoom: Option<f32>, cx: &mut Context<Self>) {
        self.picture.update(cx, |picture, cx| picture.set_zoom(zoom, cx));
    }

    fn step(&mut self, steps: f32, cx: &mut Context<Self>) {
        self.picture.update(cx, |picture, cx| picture.step(steps, cx));
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "c" if modifiers.secondary(cx) => self.copy(cx),
            _ if modifiers.modified() && !modifiers.shift => return,
            "0" => self.set_zoom(None, cx),
            "1" => self.set_zoom(Some(1.), cx),
            "+" | "=" => self.step(1., cx),
            "-" => self.step(-1., cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn bar(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let picture = self.picture.read(cx);
        let (zoom, fits) = (picture.zoom(), !picture.is_full());
        let is_real = !fits && (zoom - 1.).abs() < 0.001;
        let (glyph, said) = match self.copying {
            Copying::Ready => (Icon::Copy, "Copy"),
            Copying::Done => (Icon::Check, "Copied"),
            Copying::Failed => (Icon::Warning, "Not copied"),
        };
        let level = SharedString::from(format!("{:.0} %", zoom * 100.));
        let open = cx.listener(|this, _: &ClickEvent, _, cx| cx.open_with_system(&this.path));
        let close = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DismissEvent));
        let zooms = div()
            .row()
            .gap(px(2.))
            .child(
                Button::icon("zoom-out", Icon::Minus, "Zoom out")
                    .small()
                    .key("-")
                    .on_click(cx.listener(|this, _, _, cx| this.step(-1., cx))),
            )
            .child(
                div()
                    .id("zoom-level")
                    .test_support()
                    .w(px(52.))
                    .flex()
                    .justify_center()
                    .type_small()
                    .text_color(c.text_soft)
                    .aria_label(level.clone())
                    .child(level),
            )
            .child(
                Button::icon("zoom-in", Icon::Plus, "Zoom in")
                    .small()
                    .key("+")
                    .on_click(cx.listener(|this, _, _, cx| this.step(1., cx))),
            )
            .child(
                Button::new("zoom-fit", "Fit")
                    .small()
                    .quiet()
                    .selected(fits)
                    .key("0")
                    .on_click(cx.listener(|this, _, _, cx| this.set_zoom(None, cx))),
            )
            .child(
                Button::new("zoom-real", "100 %")
                    .small()
                    .quiet()
                    .selected(is_real)
                    .key("1")
                    .on_click(cx.listener(|this, _, _, cx| this.set_zoom(Some(1.), cx))),
            );
        div()
            .row()
            .flex_none()
            .h(px(size::TOP_BAR + 8.))
            .px(px(16.))
            .gap(px(8.))
            .border_b_1()
            .border_color(c.line)
            .child(div().fill().truncate().type_small().text_color(c.text_faint).child(self.facts.clone()))
            .child(zooms)
            .child(div().w(px(1.)).h(px(18.)).mx(px(4.)).bg(c.line_strong))
            .child(
                Button::new("copy-image", said)
                    .before(glyph)
                    .small()
                    .key("Ctrl C")
                    .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
            )
            .child(Button::new("open-image", "Open").before(Icon::External).small().on_click(open))
            .child(Button::icon("close", Icon::Close, "Close").small().key("Esc").on_click(close))
    }
}

impl Focusable for PictureViewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PictureViewer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        div()
            .id("image-viewer")
            .test_support()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .col()
            .bg(c.window)
            .child(self.bar(cx))
            .child(div().fill().min_h_0().child(self.picture.clone()))
    }
}
