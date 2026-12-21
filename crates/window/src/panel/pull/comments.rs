//! All the comments of a pull request in one list: the drafts of the review, and what people wrote on the forge.

use super::{GENERAL, PullPanel, key_of};
use crate::panel::diff::Item;
use protocol::{MessageState, ReviewMessage, Talk};
use std::collections::{HashMap, HashSet};
use ui::prelude::*;

/// Where the user writes on the pull request, outside the code.
pub(super) const COMPOSER: &str = "talk-writer";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Filter {
    All,
    Drafts,
    Mine,
    Others,
}

pub(super) const FILTERS: [(Filter, &str); 4] =
    [(Filter::All, "All"), (Filter::Drafts, "Drafts"), (Filter::Mine, "Mine"), (Filter::Others, "Others")];

pub(super) fn talk_key(talk: &Talk) -> Option<SharedString> {
    talk.remarks.first().map(|remark| format!("talk {}", remark.id).into())
}

pub(super) fn talk_id(key: &str) -> Option<u64> {
    key.strip_prefix("talk ")?.parse().ok()
}

/// A message of the review that is not on the forge yet.
pub(super) fn is_draft(message: &ReviewMessage) -> bool {
    !matches!(message.state, MessageState::Sent { .. } | MessageState::Discarded)
}

/// The ids of the comments that the forge gives back.
pub(super) fn published(talks: &[Talk]) -> HashSet<u64> {
    talks.iter().flat_map(|talk| talk.remarks.iter().map(|remark| remark.id)).collect()
}

/// A sent message stays in the list until the forge gives its comment back. A forge that does not answer can keep it
/// there a long time.
pub(super) fn is_on_its_way(message: &ReviewMessage, published: &HashSet<u64>) -> bool {
    matches!(message.state, MessageState::Sent { remote, .. } if !published.contains(&remote))
}

/// A discussion belongs to the one who opened it.
fn is_mine(talk: &Talk) -> bool {
    talk.remarks.first().is_some_and(|remark| remark.mine)
}

impl Filter {
    fn takes(self, talk: &Talk) -> bool {
        match self {
            Self::All => true,
            Self::Drafts => false,
            Self::Mine => is_mine(talk),
            Self::Others => !is_mine(talk),
        }
    }

    fn takes_drafts(self) -> bool {
        matches!(self, Self::All | Self::Drafts)
    }

    /// What the list says when the filter keeps nothing.
    pub(super) fn nothing(self) -> (&'static str, &'static str) {
        match self {
            Self::All | Self::Drafts => ("No drafts", "Claude writes drafts during a review."),
            Self::Mine => ("No comments from you", "Your Gitea comments appear here."),
            Self::Others => ("No comments from others", "Reviewer comments appear here."),
        }
    }
}

pub(super) struct Counts {
    pub drafts: usize,
    pub mine: usize,
    pub others: usize,
    /// A discussion waits for an answer, or a draft waits to be read.
    pub waits: bool,
}

impl Counts {
    pub fn all(&self) -> usize {
        self.drafts + self.mine + self.others
    }

    pub fn of(&self, filter: Filter) -> usize {
        match filter {
            Filter::All => self.all(),
            Filter::Drafts => self.drafts,
            Filter::Mine => self.mine,
            Filter::Others => self.others,
        }
    }
}

impl PullPanel {
    pub(super) fn counts(&self, cx: &App) -> Counts {
        let talks = self.talks.read(cx).all();
        let mine = talks.iter().filter(|talk| is_mine(talk)).count();
        let waits = talks.iter().any(|talk| talk.waits) || self.ready(cx) > 0;
        let published = published(talks);
        let listed = |message: &&ReviewMessage| is_draft(message) || is_on_its_way(message, &published);
        let drafts = self.messages(cx).into_iter().filter(listed).count();
        Counts { drafts, mine, others: talks.len() - mine, waits }
    }

    /// The comments that the filter keeps: those outside the code, those on the code in the order of the diff, then
    /// the drafts whose line left the pull request.
    pub(super) fn comment_items(&self, cx: &App) -> Vec<Item> {
        let filter = self.filter;
        let talks = self.talks.read(cx).all();
        let published = published(talks);
        let listed = |message: &&ReviewMessage| is_draft(message) || is_on_its_way(message, &published);
        let drafts: Vec<&ReviewMessage> = match filter.takes_drafts() {
            true => self.messages(cx).into_iter().filter(listed).collect(),
            false => Vec::new(),
        };
        let mut items = Vec::new();
        let mut outside = Vec::new();
        if filter.takes_drafts() && self.has_review(cx) {
            outside.push(Item::Note(GENERAL.into()));
        }
        let talks_outside = talks.iter().filter(|talk| talk.place.is_none() && filter.takes(talk));
        outside.extend(talks_outside.filter_map(talk_key).map(Item::Note));
        if filter == Filter::All {
            outside.push(Item::Note(COMPOSER.into()));
        }
        if !outside.is_empty() {
            items.push(Item::Title("On the PR".into()));
            items.extend(outside);
        }
        let order: HashMap<&str, usize> =
            self.diff.read(cx).files().iter().enumerate().map(|(index, file)| (file.path.as_ref(), index)).collect();
        let at = |path: &str, line: u32| (order.get(path).copied().unwrap_or(usize::MAX), line);
        let is_lost = |message: &&&ReviewMessage| message.state == MessageState::Lost;
        let mut placed: Vec<((usize, u32), SharedString)> = drafts
            .iter()
            .filter(|message| !is_lost(message))
            .map(|message| (at(&message.anchor.path, message.anchor.line), key_of(message)))
            .collect();
        for talk in talks.iter().filter(|talk| filter.takes(talk)) {
            if let (Some(place), Some(key)) = (&talk.place, talk_key(talk)) {
                placed.push((at(&place.path, place.line), key));
            }
        }
        placed.sort_by_key(|(at, _)| *at);
        if !placed.is_empty() {
            items.push(Item::Title("In the code".into()));
            items.extend(placed.into_iter().map(|(_, key)| Item::Excerpt(key)));
        }
        let mut group = |title: &'static str, group: Vec<SharedString>| {
            if !group.is_empty() {
                items.push(Item::Title(title.into()));
                items.extend(group.into_iter().map(Item::Note));
            }
        };
        group("Line gone from the PR", drafts.iter().filter(is_lost).map(|message| key_of(message)).collect());
        items
    }

    /// The count of comments on each file, for the tree.
    pub(super) fn file_notes(&self, cx: &App) -> HashMap<SharedString, usize> {
        let mut notes: HashMap<SharedString, usize> = HashMap::new();
        let drafts = self.messages(cx).into_iter().filter(|message| is_draft(message));
        for path in drafts.map(|message| message.anchor.path.clone()) {
            *notes.entry(path.into()).or_default() += 1;
        }
        for place in self.talks.read(cx).all().iter().filter_map(|talk| talk.place.as_ref()) {
            *notes.entry(place.path.clone().into()).or_default() += 1;
        }
        notes
    }
}
