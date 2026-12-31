//! A file in Markdown, as a page that scrolls. The toolkit draws only the blocks on screen.

use super::{
    Body, dressed, has_wide_table,
    place::{self, Folder, PageImage, Place},
    source,
};
use crate::{Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable, KeyDownEvent, ListOffset, Pixels, ScrollEvent,
    Subscription, TestSupportExt as _, Window,
    base::TextView,
    canvas,
    component::text::{CaretAffinity, TextViewState},
    div,
    prelude::*,
    px,
};
use std::{
    ops::Range,
    sync::{Arc, Mutex},
};

/// On each side of the text, in a narrow place.
const MARGIN: f32 = 24.;
/// Above a title that a link opens.
const ABOVE_TITLE: f32 = 12.;
/// The frames that a title has to come on screen.
const TRIES: u8 = 8;
/// An arrow moves the page by this, and the keys of a page keep this much of the one before.
const STEP: f32 = 60.;
const OVERLAP: f32 = 48.;

pub struct Document {
    text: String,
    anchors: Vec<(String, Range<usize>)>,
    state: Entity<TextViewState>,
    folder: Option<Folder>,
    images: Arc<Mutex<Vec<PageImage>>>,
    /// The title to put at the top, and the frames that stay to find it.
    wanted: Option<(usize, u8)>,
    focus: FocusHandle,
    _changes: Subscription,
    _release: Subscription,
}

impl Document {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let state = Self::state(cx);
        Self {
            text: String::new(),
            anchors: Vec::new(),
            _changes: cx.observe(&state, |_, _, cx| cx.notify()),
            _release: cx.on_release(|this, cx| this.forget_images(cx)),
            state,
            folder: None,
            images: Arc::default(),
            wanted: None,
            focus: cx.focus_handle(),
        }
    }

    fn state(cx: &mut Context<Self>) -> Entity<TextViewState> {
        cx.new(|cx| TextViewState::markdown("", cx).hit_testable(true))
    }

    /// Shows a file. Its links and its images start in `folder`.
    pub fn show(&mut self, text: &str, folder: Option<Folder>, cx: &mut Context<Self>) {
        self.forget_images(cx);
        self.state = Self::state(cx);
        self._changes = cx.observe(&self.state, |_, _, cx| cx.notify());
        self.folder = folder;
        self.wanted = None;
        self.text.clear();
        self.set_text(text, cx);
    }

    /// The same file with another text. The page stays where the user reads.
    #[tracing::instrument(name = "document", skip_all)]
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.text == text && !text.is_empty() {
            return;
        }
        self.text = text.into();
        let page = source::page(text);
        self.anchors = page.anchors;
        self.state.update(cx, |state, cx| state.set_text(&page.text, cx));
        cx.notify();
    }

    /// Puts a title at the top of the page, by its name in a link. Says if the page has it.
    pub fn reveal(&mut self, title: &str, cx: &mut Context<Self>) -> bool {
        let Some((_, place)) = self.anchors.iter().find(|(name, _)| name == title) else { return false };
        let shown = self.state.update(cx, |state, cx| {
            let range = state.rendered_text().range_for_source(place.clone())?;
            state.reveal_range(range.start..range.start, cx).ok()
        });
        self.wanted = shown.map(|()| (place.start, TRIES));
        cx.notify();
        shown.is_some()
    }

    /// The same for the words of a title. `before` counts the titles above it with the same words.
    pub fn reveal_title(&mut self, words: &str, before: usize, cx: &mut Context<Self>) -> bool {
        let name = source::slug(words);
        let name = if before == 0 { name } else { format!("{name}-{before}") };
        self.reveal(&name, cx)
    }

    fn forget_images(&mut self, cx: &mut App) {
        let images = self.images.lock().map(|mut images| std::mem::take(&mut *images)).unwrap_or_default();
        images.into_iter().for_each(|image| image.forget(cx));
    }

    /// The toolkit brings a title on screen. This puts it at the top.
    fn align(&mut self, view: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((offset, tries)) = self.wanted else { return };
        let state = self.state.read(cx);
        match state.bounds_for_source_offset(offset, CaretAffinity::Downstream) {
            Some(at) => {
                state.list_state().scroll_by(at.top() - view.top() - px(ABOVE_TITLE));
                self.wanted = None;
            }
            None => self.wanted = tries.checked_sub(1).map(|tries| (offset, tries)),
        }
        window.request_animation_frame();
    }

    /// The keys that move a page. The list keeps the place in its limits.
    fn press(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let list = self.state.read(cx).list_state();
        let page = list.viewport_bounds().size.height - px(OVERLAP);
        if event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "down" => list.scroll_by(px(STEP)),
            "up" => list.scroll_by(px(-STEP)),
            "pagedown" | "space" => list.scroll_by(page),
            "pageup" => list.scroll_by(-page),
            "home" => list.scroll_to(ListOffset::default()),
            "end" => list.scroll_to_end(),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn page(this: &Entity<Self>, view: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> AnyElement {
        this.update(cx, |this, cx| this.align(view, window, cx));
        let (state, folder, images) = {
            let this = this.read(cx);
            (this.state.clone(), this.folder.clone(), this.images.clone())
        };
        let wide = has_wide_table(&this.read(cx).text);
        let list = state.read(cx).list_state().clone();
        let before = list.logical_scroll_top();
        place::enter(Some(Place { page: this.downgrade(), folder, images }), cx);
        let side = ((view.size.width - px(size::READING)) / 2.).max(px(MARGIN));
        let text = dressed(TextView::new(&state), Body::Page, cx.colors().text, wide, cx).scrollable(true).px(side);
        let mut page = div().size_full().type_page_text().child(text).into_any_element();
        page.layout_as_root(view.size.map(Into::into), window, cx);
        // A new text puts the list at its top.
        if list.logical_scroll_top() != before {
            list.scroll_to(before);
        }
        page.prepaint_at(view.origin, window, cx);
        place::enter(None, cx);
        page
    }
}

impl Focusable for Document {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Document {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let list = self.state.read(cx).list_state().clone();
        div()
            .id("document")
            .test_support()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::press))
            .size_full()
            // The list has the wheel over the text. The margins scroll too.
            .on_scroll(cx.listener(move |_, event: &ScrollEvent, window, cx| {
                if !list.viewport_bounds().contains(&event.position) {
                    list.scroll_by(-event.delta.pixel_delta(window.line_height()).y);
                    cx.notify();
                }
            }))
            .child(
                canvas(
                    move |view, window, cx| Self::page(&this, view, window, cx),
                    |_, mut page, window, cx| page.paint(window, cx),
                )
                .size_full(),
            )
    }
}
