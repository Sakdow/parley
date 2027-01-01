//! The files that go with a message: a picture that develops, or a line for each file. The user brings them from the
//! dialog, from the clipboard or from another window.

use super::{Composer, ComposerEvent};
use crate::{client::Ask as _, words};
use protocol::Attachment;
use std::{ops::Range, path::PathBuf, sync::Arc};
use ui::{pixel::drop_zone, prelude::*};

/// The view of a file of the message.
pub(crate) struct Card {
    of: Attachment,
    pub(crate) file: Entity<Attached>,
    _watch: Subscription,
}

/// The place that shows while the user carries a file over the window.
#[derive(Clone, PartialEq)]
pub(crate) struct Zone {
    pub(crate) name: SharedString,
    pub(crate) near: bool,
}

impl Composer {
    /// Files from the dialog or from another window. `from` is the place of the drop in the zone.
    pub(crate) fn attach_from(
        &mut self,
        paths: impl IntoIterator<Item = PathBuf>,
        from: Option<(i32, i32)>,
        cx: &mut Context<Self>,
    ) {
        for path in paths {
            let repos = cx.replica().repos.values().map(|repo| (repo.id.clone(), repo.path.clone()));
            let attachment = Attachment::of_path(path.clone(), repos.collect::<Vec<_>>());
            self.show_file(&attachment, path, from, cx);
            self.attach(attachment, cx);
        }
    }

    pub(super) fn show_file(
        &mut self,
        attachment: &Attachment,
        path: PathBuf,
        from: Option<(i32, i32)>,
        cx: &mut Context<Self>,
    ) {
        if self.cards.iter().any(|card| card.of == *attachment) {
            return;
        }
        let file = cx.new(|cx| Attached::open(Arc::from(path), words::bytes, from, cx));
        let watch = cx.observe(&file, |_, _, cx| cx.notify());
        self.cards.push(Card { of: attachment.clone(), file, _watch: watch });
    }

    /// The files of the message that left, for the conversation.
    pub(crate) fn take_cards(&mut self) -> Vec<(Attachment, Entity<Attached>)> {
        std::mem::take(&mut self.sent_cards).into_iter().map(|card| (card.of, card.file)).collect()
    }

    pub(crate) fn set_zone(&mut self, zone: Option<Zone>, cx: &mut Context<Self>) {
        if self.zone != zone {
            self.zone = zone;
            cx.notify();
        }
    }

    fn card_of(&self, attachment: &Attachment) -> Option<&Card> {
        self.cards.iter().find(|card| card.of == *attachment)
    }

    pub(super) fn remove(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.attachments.len() {
            return;
        }
        let gone = self.attachments.remove(index);
        if let Some(at) = self.cards.iter().position(|card| card.of == gone) {
            let card = self.cards.remove(at);
            let is_alone = self.cards.is_empty() && card.file.read(cx).is_picture();
            if is_alone && !motion::is_still(cx) {
                card.file.update(cx, Attached::leave);
                let end = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(ATTACHED_LEAVES).await;
                    let _ = this.update(cx, |this, cx| {
                        this.leaving = None;
                        cx.notify();
                    });
                });
                self.leaving = Some((card, end));
            }
        }
        cx.emit(ComposerEvent::Changed);
        cx.notify();
    }

    /// The files of the message, above its text.
    pub(super) fn files(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts = Vec::new();
        if let Some(zone) = self.zone.clone() {
            parts.push(drop_zone(zone.name, "Drop to attach", zone.near, window, cx));
        }
        let files = || self.attachments.iter().enumerate();
        let carded: Vec<usize> = files().filter(|(_, of)| self.card_of(of).is_some()).map(|(at, _)| at).collect();
        let chips: Vec<AnyElement> = files()
            .filter(|(at, _)| !carded.contains(at))
            .map(|(at, of)| {
                let remove = cx.listener(move |this, _: &ClickEvent, _, cx| this.remove(at, cx));
                super::chip(("chip", at), of, Some(Box::new(remove)), cx).into_any_element()
            })
            .collect();
        if let [at] = carded.as_slice()
            && let Some(card) = self.attachments.get(*at).and_then(|of| self.card_of(of))
            && card.file.read(cx).is_picture()
        {
            let at = *at;
            let remove = cx.listener(move |this, _: &ClickEvent, _, cx| this.remove(at, cx));
            parts.push(attached_picture(("chip", at), &card.file, Some(std::rc::Rc::new(remove)), cx));
        } else if !carded.is_empty() {
            let count = carded.len();
            // Half a line at the end says that more files come under it.
            let lines = if count > ATTACHED_LINES { ATTACHED_LINES as f32 + 0.5 } else { count as f32 };
            let high = lines * ATTACHED_LINE;
            let line = cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
                let lines = carded.get(range).unwrap_or_default().iter();
                let line = |at: &usize| {
                    let at = *at;
                    let card = this.card_of(this.attachments.get(at)?)?;
                    let remove = cx.listener(move |this, _: &ClickEvent, _, cx| this.remove(at, cx));
                    Some(attached_line(("chip", at), &card.file, Some(std::rc::Rc::new(remove)), cx))
                };
                lines.filter_map(line).collect::<Vec<_>>()
            });
            parts.push(uniform_list("files", count, line).h(px(high)).into_any_element());
        } else if let Some((card, _)) = &self.leaving {
            parts.push(attached_picture("leaves", &card.file, None, cx));
        }
        if !chips.is_empty() {
            parts.push(attached_row(chips).into_any_element());
        }
        parts
    }
}
