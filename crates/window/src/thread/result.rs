//! What a tool gave back, under its line: the text, then the images. The engine keeps a long text and each image apart,
//! so the view asks for them when the user opens the line. A command that failed shows its end, and a way to give it to
//! Claude.

use super::{command, composer::Composer, draw::quiet_line};
use crate::{
    client::Ask as _,
    go::{Open, Overlay},
    words,
};
use protocol::{Blob, ImageInfo, Query, Refusal, RefusalCode, Reply, StepId};
use std::sync::Arc;
use ui::prelude::*;

type OnResize = Box<dyn Fn(&mut App)>;

/// A command that failed, and the box that takes its output.
pub(super) struct Failure {
    pub command: String,
    pub composer: Entity<Composer>,
    /// Its place in the turn.
    pub index: u32,
}

pub(crate) struct ResultView {
    step: StepId,
    text: SharedString,
    /// The name of the whole text, while `text` is only its start.
    rest: Option<String>,
    is_rest_lost: bool,
    is_whole: bool,
    images: Vec<Image>,
    failure: Option<Failure>,
    resized: Option<OnResize>,
}

enum Image {
    Kept(String),
    Asked,
    Shown(Entity<Picture>, [String; 3]),
    /// The reason that the user reads.
    Missing(&'static str),
}

const NOT_KEPT: &str = "Image not kept";
const NOT_READABLE: &str = "Can’t read this image";

impl ResultView {
    pub fn new(step: StepId, blob: &Blob) -> Self {
        let is_lost = blob.images.is_empty() && blob.head.trim() == Blob::LOST_IMAGE;
        let images = blob.images.iter().cloned().map(Image::Kept);
        Self {
            step,
            text: if is_lost { "".into() } else { blob.head.clone().into() },
            rest: blob.hash.clone(),
            is_rest_lost: false,
            is_whole: false,
            images: images.chain(is_lost.then_some(Image::Missing(NOT_KEPT))).collect(),
            failure: None,
            resized: None,
        }
    }

    /// Runs when the height changes, before the next frame. An event comes after it, and a list that follows its end
    /// goes there in this frame.
    pub(super) fn on_resize(mut self, resized: impl Fn(&mut App) + 'static) -> Self {
        self.resized = Some(Box::new(resized));
        self
    }

    pub(super) fn failed(mut self, failure: Option<Failure>) -> Self {
        self.failure = failure;
        let text = self.text.to_string();
        self.set_text(&text);
        self
    }

    /// The line of a failed command has its exit code.
    fn set_text(&mut self, text: &str) {
        let text = if self.failure.is_some() { command::exit_code(text).1 } else { text };
        self.text = text.to_string().into();
    }

    /// Asks for what the engine keeps apart, one time.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        if let Some(hash) = self.rest.take() {
            let answer = cx.ask(Query::Blob { hash });
            cx.spawn(async move |this, cx| {
                let answer = answer.await;
                this.update(cx, |this, cx| {
                    match answer {
                        Ok(Reply::Text(text)) => this.set_text(&text),
                        _ => this.is_rest_lost = true,
                    }
                    this.changed(cx);
                })
            })
            .detach();
        }
        for (at, image) in self.images.iter_mut().enumerate() {
            let Image::Kept(hash) = image else { continue };
            let answer = cx.ask(Query::OutputImage { hash: std::mem::take(hash) });
            *image = Image::Asked;
            cx.spawn(async move |this, cx| {
                let answer = answer.await;
                this.update(cx, |this, cx| {
                    let image = Self::image(answer, cx);
                    if let Some(place) = this.images.get_mut(at) {
                        *place = image;
                    }
                    this.changed(cx);
                })
            })
            .detach();
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        if let Some(resized) = &self.resized {
            resized(cx);
        }
        cx.notify();
    }

    fn image(answer: Result<Reply, Refusal>, cx: &mut Context<Self>) -> Image {
        let info: ImageInfo = match answer {
            Ok(Reply::Image(info)) => info,
            Err(refusal) if refusal.code == RefusalCode::NotFound => return Image::Missing(NOT_KEPT),
            _ => return Image::Missing(NOT_READABLE),
        };
        let Some(facts) = words::image(&info) else { return Image::Missing(NOT_READABLE) };
        let viewed = Overlay::Image(info.clone());
        let open = move |window: &mut Window, cx: &mut App| window.dispatch_action(Box::new(Open(viewed.clone())), cx);
        let picture = cx.new(|cx| {
            let mut picture = Picture::new("Image", cx).without_margin().on_open(open);
            let path = Arc::from(info.shown.as_path());
            picture.show(PictureSource::File { path, version: "".into() }, info.size, cx);
            picture
        });
        cx.subscribe(&picture, |this, _, _: &PictureChanged, cx| this.changed(cx)).detach();
        Image::Shown(picture, facts)
    }

    fn block(&self, cx: &mut Context<Self>) -> OutputBlock {
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.is_whole = !this.is_whole;
            this.open(cx);
            this.changed(cx);
        });
        let id = SharedString::from(format!("output-{}", self.step));
        let lines = cx.replica().settings.output_lines as usize;
        let block =
            OutputBlock::new(id, self.text.clone(), lines).start(self.rest.is_some()).whole(self.is_whole, toggle);
        let Some(Failure { command, composer, index }) = &self.failure else { return block };
        let (command, composer, output) = (command.clone(), composer.clone(), self.text.clone());
        let index = *index as usize;
        let join =
            Button::new(("join-output", index), "Add to message").small().quiet().on_click(move |_, window, cx| {
                composer.update(cx, |composer, cx| composer.quote(&command::quote(&command, &output), window, cx));
            });
        let copy = CopyButton::new(("copy-output", index), self.text.clone(), "Copy output");
        block.tail().actions([join.into_any_element(), copy.into_any_element()])
    }
}

impl Render for ResultView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut parts = Vec::new();
        let missing = |text: &str, cx: &App| quiet_line(Icon::Hide, text.to_string(), cx).into_any_element();
        if !self.text.trim().is_empty() {
            parts.push(self.block(cx).into_any_element());
        }
        if self.is_rest_lost {
            parts.push(missing("Rest not kept", cx));
        }
        for image in &self.images {
            match image {
                Image::Shown(picture, ..) if picture.read(cx).is_broken() => parts.push(missing(NOT_READABLE, cx)),
                Image::Shown(picture, facts) => parts.push(picture_block(picture, facts.clone(), cx)),
                Image::Missing(reason) => parts.push(missing(reason, cx)),
                Image::Kept(_) | Image::Asked => {}
            }
        }
        plain_rows(parts).gap(px(6.))
    }
}
