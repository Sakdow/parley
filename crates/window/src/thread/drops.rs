//! A file that the user carries over the conversation and drops on it, then its place in the message that left.

use super::{ThreadView, composer::Zone, work::folder_of};
use crate::{
    go::{Open, Overlay},
    words,
};
use protocol::{Attachment, ImageInfo, ImageKind, Turn};
use std::{path::PathBuf, sync::Arc};
use ui::{
    pixel::{drop_floor, drop_halo, spot_of},
    prelude::*,
};

/// How far from the zone the file counts as over it.
const NEAR: f32 = 40.;

/// Where the file is now.
#[derive(Clone, Copy)]
pub(super) struct Carry {
    at: Point<Pixels>,
    near: bool,
}

impl ThreadView {
    fn zone(&self) -> SharedString {
        format!("drop-zone-{}", self.id).into()
    }

    pub(super) fn carried(
        &mut self,
        event: &DragMoveEvent<ExternalPaths>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = event.event.position;
        if !event.bounds.contains(&at) {
            return self.end_carry(cx);
        }
        let near = spot_of(self.zone(), window, cx).is_some_and(|zone| zone.dilate(px(NEAR)).contains(&at));
        self.carry = Some(Carry { at, near });
        let zone = Zone { name: self.zone(), near };
        self.composer.update(cx, |composer, cx| composer.set_zone(Some(zone), cx));
        cx.notify();
    }

    fn end_carry(&mut self, cx: &mut Context<Self>) {
        if self.carry.take().is_some() {
            self.composer.update(cx, |composer, cx| composer.set_zone(None, cx));
            cx.notify();
        }
    }

    pub(super) fn dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.carry.map(|carry| carry.at);
        let zone = spot_of(self.zone(), window, cx);
        self.end_carry(cx);
        // The picture takes the left of the zone, so a drop on the right develops from its edge.
        let from = at.map(|at| {
            let place = zone.map_or(point(px(0.), px(0.)), |zone| at - zone.origin);
            (f32::from(place.x) as i32, f32::from(place.y) as i32)
        });
        let paths = paths.paths().to_vec();
        self.composer.update(cx, |composer, cx| composer.attach_from(paths, from, cx));
        self.composer.focus_handle(cx).focus(window, cx);
    }

    /// The floor under the page and the halo over it. A file that leaves the window takes them away.
    pub(super) fn carry_parts(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Option<AnyElement>, Option<AnyElement>) {
        if self.carry.is_some() && !cx.has_active_drag() {
            self.end_carry(cx);
        }
        let Some(Carry { at, near }) = self.carry else { return (None, None) };
        let words = spot_of(format!("{}-label", self.zone()), window, cx).filter(|_| near);
        (Some(drop_floor("drop-floor", window, cx)), Some(drop_halo("drop-halo", at, near, words, window, cx)))
    }

    /// The files of a message in the conversation. A picture shows, and another file has its name.
    pub(super) fn sent_files(&mut self, at: u32, turn: &Turn, cx: &mut Context<Self>) -> Option<AnyElement> {
        if turn.attachments.is_empty() {
            return None;
        }
        let files = turn.attachments.iter().enumerate().map(|(index, attachment)| {
            let shown = place_of(attachment, cx).map(|path| {
                let key = (turn.id.clone(), index);
                let make = || {
                    let file = cx.new(|cx| Attached::open(Arc::from(path), words::bytes, None, cx));
                    cx.observe(&file, move |this, _, cx| this.sent_changed(at, cx)).detach();
                    file
                };
                self.pictures.take(key, at, make)
            });
            match shown.filter(|file| file.read(cx).is_picture()) {
                Some(file) => {
                    let open = open_of(file.read(cx));
                    attached_sent(("sent", index), &file, open, cx)
                }
                None => super::composer::chip(("sent", index), attachment, None, cx).into_any_element(),
            }
        });
        let files: Vec<AnyElement> = files.collect();
        Some(attached_row(files).into_any_element())
    }

    /// A file that is not a picture after all takes less room.
    fn sent_changed(&mut self, at: u32, cx: &mut Context<Self>) {
        let is_here = |piece: &super::Piece| matches!(piece, super::Piece::You { turn, .. } if *turn == at);
        if let Some(index) = self.pieces.iter().position(is_here) {
            self.list.remeasure_items(index..index + 1);
        }
        cx.notify();
    }
}

/// The picture on the disk, by its name.
fn place_of(attachment: &Attachment, cx: &App) -> Option<PathBuf> {
    let path = match attachment {
        Attachment::Image { path } => path.clone(),
        Attachment::Path { path } => path.clone(),
        Attachment::File { repo, path } => folder_of(repo, cx)?.join(path),
        Attachment::Lines { .. } | Attachment::Skill { .. } => return None,
    };
    ImageKind::of_path(&path.to_string_lossy()).map(|_| path)
}

type OpenPicture = std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

fn open_of(file: &Attached) -> Option<OpenPicture> {
    let (size, bytes) = file.size();
    let kind = ImageKind::of_path(&file.path().to_string_lossy())?;
    let info = ImageInfo { kind, shown: file.path().to_path_buf(), size: Some(size?), bytes };
    Some(std::rc::Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        window.dispatch_action(Box::new(Open(Overlay::Image(info.clone()))), cx);
    }))
}
