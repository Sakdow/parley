//! What a file shows in place of its text: an image, or the page or the drawing that its text makes.

use super::{Changed, FileView, State, Way};
use crate::{thread::work, words};
use protocol::{FileText, ImageInfo, ImageKind};
use std::{sync::Arc, time::Duration};
use ui::{DiagramView, Document, Folder, prelude::*};

/// What the text of a file makes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Made {
    Page,
    Diagram,
    Image,
}

impl Made {
    fn of(path: &str) -> Option<Self> {
        let end = path.rsplit_once('.').map(|(_, end)| end.to_ascii_lowercase());
        match end.as_deref()? {
            "md" | "markdown" => Some(Self::Page),
            "mmd" | "mermaid" => Some(Self::Diagram),
            _ => (ImageKind::of_path(path) == Some(ImageKind::Svg)).then_some(Self::Image),
        }
    }
}

/// The page or the diagram of a file. It comes with the first look at it.
#[derive(Clone)]
pub(super) enum Sheet {
    Page(Entity<Document>),
    Diagram(Entity<DiagramView>),
}

/// The name does not promise an image, which has no language and no problem.
pub fn has_text(path: &str) -> bool {
    matches!(ImageKind::of_path(path), None | Some(ImageKind::Svg))
}

impl FileView {
    /// How the file shows. `None` if it has only one way.
    pub fn way(&self) -> Option<Way> {
        (matches!(self.state, State::Ready) && Made::of(&self.path).is_some()).then_some(self.way)
    }

    pub fn show_as(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        self.forget(cx);
        self.way = way;
        self.draw_preview(cx);
        self.focused(cx).focus(window, cx);
        cx.emit(Changed);
        cx.notify();
    }

    pub fn shows_text(&self) -> bool {
        matches!(self.state, State::Ready) && self.way() != Some(Way::Preview)
    }

    /// The file has lines for a language server, or its text is on its way.
    pub fn has_lines(&self) -> bool {
        self.shows_text() || (matches!(self.state, State::Loading) && has_text(&self.path))
    }

    /// The place to come back to, from 1. Only a text has one.
    pub fn spot(&self, cx: &App) -> Option<(u32, u32)> {
        if self.shows_text() { Some(self.place(cx)) } else { self.wanted }
    }

    /// The image has its real size and scrolls. `None` if the file has no size to choose.
    pub fn is_full(&self, cx: &App) -> Option<bool> {
        let picture = self.picture.read(cx);
        let can_choose = match (&self.state, self.way()) {
            (State::Image(info), _) => info.size.is_some() && !picture.is_broken(),
            (_, Some(Way::Preview)) => picture.is_larger(),
            _ => false,
        };
        can_choose.then(|| picture.is_full())
    }

    pub fn set_full(&mut self, is_full: bool, cx: &mut Context<Self>) {
        self.picture.update(cx, |picture, cx| picture.set_full(is_full, cx));
    }

    /// The state of a file that has no text.
    pub(super) fn without_text(&mut self, file: FileText, cx: &mut Context<Self>) -> State {
        let Some(info) = file.image else { return State::Binary };
        let source = PictureSource::File { path: Arc::from(info.shown.as_path()), version: file.hash.into() };
        self.picture.update(cx, |picture, cx| picture.show(source, info.size, cx));
        State::Image(info)
    }

    /// Gives the text of the editor to the page or to the drawing, if the user looks at it.
    pub(super) fn draw_preview(&mut self, cx: &mut Context<Self>) {
        let Some(made) = Made::of(&self.path).filter(|_| self.way() == Some(Way::Preview)) else { return };
        let text = self.editor.read(cx).text().to_string();
        match (made, &self.sheet) {
            (Made::Image, _) => {
                self.picture.update(cx, |picture, cx| picture.show(PictureSource::Svg(text.into()), None, cx));
            }
            (_, Some(Sheet::Page(page))) => page.update(cx, |page, cx| page.set_text(&text, cx)),
            (_, Some(Sheet::Diagram(diagram))) => diagram.update(cx, |diagram, cx| diagram.set_text(text, cx)),
            (Made::Page, None) => {
                let folder = work::folder_of(&self.repo, cx).map(|root| Folder {
                    root: root.into(),
                    path: self.path.rsplit_once('/').map_or("", |(folder, _)| folder).to_string().into(),
                });
                let page = cx.new(Document::new);
                page.update(cx, |page, cx| page.show(&text, folder, cx));
                self.sheet = Some(Sheet::Page(page));
            }
            (Made::Diagram, None) => self.sheet = Some(Sheet::Diagram(DiagramView::new(text, cx))),
        }
    }

    /// The keyboard goes to what shows: the text, the page, or the place around an image.
    pub(super) fn focused(&self, cx: &App) -> FocusHandle {
        match &self.sheet {
            _ if self.shows_text() => self.editor.focus_handle(cx),
            Some(Sheet::Page(page)) => page.focus_handle(cx),
            Some(Sheet::Diagram(diagram)) => diagram.focus_handle(cx),
            None => self.focus.clone(),
        }
    }

    /// Another page takes the place of this one.
    pub fn rest(&mut self, cx: &mut Context<Self>) {
        self.picture.update(cx, |picture, cx| picture.rest(cx));
    }

    /// The user opens this page again. The engine follows no file of an ignored folder, and images often live there.
    pub fn wake(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.state, State::Image(_)) || self.way().is_some() {
            self.check(Duration::ZERO, window, cx);
        }
    }

    pub(super) fn preview(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.sheet {
            Some(Sheet::Page(page)) => return page.clone().into_any_element(),
            Some(Sheet::Diagram(diagram)) => return diagram.clone().into_any_element(),
            None => {}
        }
        let size = self.editor.read(cx).text().len() as u64;
        self.picture_page([ImageKind::Svg.name().into(), words::bytes(size)], cx)
    }

    pub(super) fn image(&self, info: &ImageInfo, cx: &mut Context<Self>) -> AnyElement {
        let Some(facts) = words::image(info) else { return self.broken(cx) };
        self.picture_page(facts, cx)
    }

    fn picture_page<const N: usize>(&self, facts: [String; N], cx: &mut Context<Self>) -> AnyElement {
        if self.picture.read(cx).is_broken() {
            return self.broken(cx);
        }
        picture_page(&self.picture, facts, cx)
    }

    fn broken(&self, cx: &mut Context<Self>) -> AnyElement {
        let empty = Empty::new(Icon::File, words::file_name(&self.path).to_string(), "Can’t read this image.");
        empty.child(self.copy_path(cx)).into_any_element()
    }
}
