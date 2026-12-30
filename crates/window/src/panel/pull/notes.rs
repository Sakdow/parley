//! What the diff shows between the lines: the comments of the review, the discussions of the forge, and what
//! the user writes.

use super::{
    Load, PullPanel, View,
    card::{Act, Card},
    writing::{Ended, Writing},
};
use crate::{
    client::Ask as _,
    panel::diff::{Note, Spot},
};
use protocol::{MessageId, MessageState, Query, Reply, ReviewMessage, Talk, TalkPlace};
use std::collections::{HashMap, HashSet};
use ui::prelude::*;

impl PullPanel {
    /// A message that the forge already shows comes from the forge, so it does not show two times.
    pub(super) fn place_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let talks = self.talks.read(cx).all();
        let published: HashSet<u64> =
            talks.iter().flat_map(|talk| talk.remarks.iter().map(|remark| remark.id)).collect();
        let on_lines = talks.iter().filter_map(|talk| {
            let place = talk.place.as_ref()?;
            Some(Note { key: talk_key(talk)?, spot: Some(spot_of(place)) })
        });
        let on_lines: Vec<Note> = on_lines.collect();
        let is_shown = |message: &&ReviewMessage| match message.state {
            MessageState::Sent { remote, .. } => !published.contains(&remote),
            _ => true,
        };
        let mut notes: Vec<_> = self
            .messages(cx)
            .into_iter()
            .filter(is_shown)
            .map(|message| {
                let is_lost = message.state == MessageState::Lost;
                Note { key: key_of(message), spot: (!is_lost).then(|| spot_of_message(message)) }
            })
            .collect();
        notes.extend(on_lines);
        notes.extend(self.writing.iter().map(|(spot, _)| Note { key: key_of_spot(spot), spot: Some(spot.clone()) }));
        self.diff.update(cx, |diff, cx| diff.set_notes(notes, cx));
        self.quote_talks(cx);
        self.sort_comments(window, cx);
    }

    /// The discussions show the line that they are about.
    fn quote_talks(&mut self, cx: &mut Context<Self>) {
        if self.load != Load::Ready || self.diff.read(cx).files().is_empty() {
            return;
        }
        let places: Vec<TalkPlace> = self.talks.read(cx).all().iter().filter_map(|talk| talk.place.clone()).collect();
        let code = self.diff.update(cx, |diff, cx| {
            let line = |place: TalkPlace| {
                let line = diff.around(&spot_of(&place), 0, 0, cx).pop();
                (place, line)
            };
            places.into_iter().map(line).collect()
        });
        self.talks.update(cx, |talks, _| talks.set_code(code));
    }

    pub(super) fn mark_files(&self, cx: &mut Context<Self>) {
        let mut notes: HashMap<SharedString, usize> = HashMap::new();
        let here = self
            .messages(cx)
            .into_iter()
            .filter(|message| !matches!(message.state, MessageState::Sent { .. } | MessageState::Discarded));
        let talks = self.talks.read(cx).all().iter().filter_map(|talk| talk.place.as_ref());
        for path in here.map(|message| &message.anchor.path).chain(talks.map(|place| &place.path)) {
            *notes.entry(path.clone().into()).or_default() += 1;
        }
        let read = self.shown(cx).map(|pull| pull.review.read.clone()).unwrap_or_default();
        let read = read.into_iter().map(SharedString::from).collect();
        self.files.update(cx, |files, cx| files.set_marks(notes, read, cx));
    }

    pub(super) fn unfold(&mut self, path: SharedString, block: u32, cx: &mut Context<Self>) {
        let Some(repo) = cx.replica().pulls.get(&self.pull).and_then(|pull| pull.repo.clone()) else { return };
        let file = cx.ask(Query::File { repo, path: path.to_string(), rev: Some(self.sha.clone()) });
        cx.spawn(async move |this, cx| {
            let Ok(Reply::File(file)) = file.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.diff.update(cx, |diff, cx| diff.unfold(&path, block, &file.text, cx));
            });
        })
        .detach();
    }

    pub(super) fn write(&mut self, spot: &Spot, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, writing)) = self.writing.iter().find(|(other, _)| other == spot) {
            return writing.focus_handle(cx).focus(window, cx);
        }
        self.writing.retain(|(_, writing)| !writing.read(cx).is_empty(cx));
        let line = self.diff.read(cx).text_at(spot).unwrap_or_default();
        let writing = Writing::new(self.pull.clone(), spot.clone(), line, window, cx);
        let place = spot.clone();
        cx.subscribe_in(&writing, window, move |this, _, ended: &Ended, window, cx| match ended {
            Ended::Done => {
                this.writing.retain(|(spot, _)| *spot != place);
                this.place_notes(window, cx);
                if this.view == View::Files {
                    this.diff.focus_handle(cx).focus(window, cx);
                }
                if this.sends {
                    this.send_review(window, cx);
                }
            }
            Ended::Refused if std::mem::take(&mut this.sends) => {
                this.show(Some(place.path.to_string()), Some(place.line), window, cx);
                this.write(&place, window, cx);
            }
            Ended::Refused => {}
        })
        .detach();
        self.writing.push((spot.clone(), writing));
        self.place_notes(window, cx);
    }

    /// What the diff shows for a note. A card is made the first time that it comes on screen.
    pub(super) fn note(&mut self, key: &SharedString, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(id) = talk_id(key) {
            let talk = self.talks.update(cx, |talks, cx| talks.note(id, window, cx));
            return talk.unwrap_or_else(|| gpui_kit::Empty.into_any_element());
        }
        if let Some((_, writing)) = self.writing.iter().find(|(spot, _)| key_of_spot(spot) == *key) {
            return writing.clone().into_any_element();
        }
        let id = MessageId::from(key.as_ref());
        let open = self.choose.open.as_ref() == Some(&id);
        self.card(&id, open, None, window, cx).into_any_element()
    }

    pub(super) fn card(
        &mut self,
        id: &MessageId,
        open: bool,
        code: Option<Vec<ExcerptLine>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Card> {
        let card = match self.cards.get(id) {
            Some(card) => card.clone(),
            None => {
                let card = Card::new(id.clone(), window, cx);
                let of = id.clone();
                cx.subscribe_in(&card, window, move |this, _, act: &Act, window, cx| this.act(&of, act, window, cx))
                    .detach();
                self.cards.insert(id.clone(), card.clone());
                card
            }
        };
        card.update(cx, |card, _| card.show(open, code));
        card
    }
}

fn talk_key(talk: &Talk) -> Option<SharedString> {
    talk.remarks.first().map(|remark| format!("talk {}", remark.id).into())
}

fn talk_id(key: &str) -> Option<u64> {
    key.strip_prefix("talk ")?.parse().ok()
}

fn spot_of(place: &TalkPlace) -> Spot {
    Spot { path: place.path.clone().into(), side: place.side, line: place.line }
}

pub(super) fn spot_of_message(message: &ReviewMessage) -> Spot {
    let anchor = &message.anchor;
    Spot { path: anchor.path.clone().into(), side: anchor.side, line: anchor.line }
}

fn key_of(message: &ReviewMessage) -> SharedString {
    message.id.as_str().to_string().into()
}

fn key_of_spot(spot: &Spot) -> SharedString {
    format!("new {:?} {} {}", spot.side, spot.line, spot.path).into()
}
