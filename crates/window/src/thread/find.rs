//! Ctrl F in a thread: a bar over the log, and marks in the messages of the user and the texts of Claude.

use super::{Piece, ThreadView};
use crate::{client::Ask as _, go::Close};
use gpui_kit::{
    EntityId,
    component::{
        input::{InputEvent, InputState},
        text::{RangeHighlight, RenderedText, TextViewState},
    },
};
use protocol::{Step, StepBody, StepId, TurnId};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};
use ui::prelude::*;

actions!(thread, [FindInThread]);

/// The name that the thread gives to `key_context`.
pub const CONTEXT: &str = "Thread";

pub(super) struct Find {
    input: Entity<InputState>,
    hits: Vec<Hit>,
    current: usize,
    /// The log shows the current hit once its text is drawn.
    reveal: bool,
    /// The texts with a hit. A text marks itself again when its words change.
    marked: HashMap<EntityId, Marked>,
    _input: Subscription,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum Place {
    You(TurnId),
    Say(StepId),
}

struct Hit {
    piece: usize,
    place: Place,
    /// The rank of the hit in its text.
    ordinal: usize,
}

struct Marked {
    view: WeakEntity<TextViewState>,
    place: Place,
    /// What the marks show. The view tells about each change, also about its own marks.
    shown: Option<(RenderedText, String, Option<usize>)>,
    _watch: Subscription,
}

impl ThreadView {
    /// Opens the bar, or gives it the focus back with its text selected.
    pub(super) fn open_find(&mut self, _: &FindInThread, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Chercher dans le fil"));
            let watch = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.search(true, cx),
                InputEvent::PressEnter { shift, .. } => this.next_hit(if *shift { -1 } else { 1 }, window, cx),
                _ => {}
            });
            let marked = HashMap::new();
            self.find = Some(Find { input, hits: Vec::new(), current: 0, reveal: false, marked, _input: watch });
            self.read_whole(cx);
        }
        if let Some(find) = &self.find {
            find.input.update(cx, |input, cx| {
                input.select_all(window, cx);
                input.focus(window, cx);
            });
        }
        cx.notify();
    }

    pub(super) fn close_find(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        self.end_find(window, cx);
    }

    fn end_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = self.find.take() else { return };
        for view in find.marked.into_values().filter_map(|marked| marked.view.upgrade()) {
            view.update(cx, |view, cx| view.clear_range_highlights(cx));
        }
        self.composer.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// The search covers the whole thread, so the older turns load while the bar is open.
    pub(super) fn read_whole(&mut self, cx: &mut Context<Self>) {
        let Some(open) = cx.replica().open.get(&self.id) else { return };
        if self.find.is_some() && open.more && !self.loading {
            let first = open.turns.keys().next().copied();
            self.load(first, cx);
        }
    }

    /// Looks for the text of the bar again. `moved` is a new text: the log goes to the first hit on the screen.
    pub(super) fn search(&mut self, moved: bool, cx: &mut Context<Self>) {
        let Some(find) = &self.find else { return };
        let query = find.input.read(cx).value().to_string();
        let was = find.hits.get(find.current).map(|hit| (hit.place.clone(), hit.ordinal));
        let mut hits = Vec::new();
        for (piece, place, text) in self.texts(cx) {
            let found = occurrences(text, &query).len();
            hits.extend((0..found).map(|ordinal| Hit { piece, place: place.clone(), ordinal }));
        }
        let top = self.list.logical_scroll_top().item_ix;
        let current = match was {
            Some(was) if !moved => hits.iter().position(|hit| (&hit.place, hit.ordinal) == (&was.0, was.1)),
            _ => hits.iter().position(|hit| hit.piece >= top),
        };
        let current = current.unwrap_or(hits.len().saturating_sub(1));
        let Some(find) = &mut self.find else { return };
        (find.hits, find.current) = (hits, current);
        self.watch_hits(cx);
        if moved {
            self.show_hit(cx);
        }
        self.mark_all(cx);
        cx.notify();
    }

    fn next_hit(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        if find.hits.is_empty() {
            return;
        }
        let total = find.hits.len() as isize;
        find.current = (find.current as isize + delta).rem_euclid(total) as usize;
        find.input.update(cx, |input, cx| input.focus(window, cx));
        self.show_hit(cx);
        self.mark_all(cx);
        cx.notify();
    }

    /// Scrolls the log to the piece of the current hit. Its text then shows the line of the hit.
    fn show_hit(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        let Some(piece) = find.hits.get(find.current).map(|hit| hit.piece) else { return };
        find.reveal = true;
        if let Some(Piece::You { turn, .. }) = self.pieces.get(piece)
            && self.opened.insert((*turn, u32::MAX))
        {
            self.list.remeasure_items(piece..piece + 1);
        }
        self.list.pause_following_tail();
        self.list.scroll_to_reveal_item(piece);
        cx.notify();
    }

    /// The messages and the texts that the log shows, with their words.
    fn texts<'a>(&'a self, cx: &'a App) -> impl Iterator<Item = (usize, Place, &'a str)> {
        self.pieces.iter().enumerate().filter_map(move |(index, piece)| match *piece {
            Piece::You { turn, .. } => {
                let turn = self.turn(turn, cx)?;
                Some((index, Place::You(turn.id.clone()), turn.text.as_str()))
            }
            Piece::Say { turn, step } => match self.step(turn, step, cx)? {
                Step { id, body: StepBody::Say { text, .. }, .. } => {
                    Some((index, Place::Say(id.clone()), text.as_str()))
                }
                _ => None,
            },
            _ => None,
        })
    }

    fn view_of(&self, place: &Place) -> Option<Entity<TextViewState>> {
        match place {
            Place::You(turn) => self.sent.get(turn).cloned(),
            Place::Say(step) => self.prose.get(step).cloned(),
        }
    }

    /// The views that exist for the hits. The log makes the others when it draws them.
    fn watch_hits(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &self.find else { return };
        let places: HashSet<Place> = find.hits.iter().map(|hit| hit.place.clone()).collect();
        for place in places {
            if let Some(view) = self.view_of(&place) {
                self.watch(place, &view, cx);
            }
        }
    }

    /// A text that the log draws, while the bar is open. Its first marks come once the view has read its text.
    pub(super) fn watch_drawn(&mut self, place: Place, view: &Entity<TextViewState>, cx: &mut Context<Self>) {
        let Some(find) = &self.find else { return };
        if !find.marked.contains_key(&view.entity_id()) && find.hits.iter().any(|hit| hit.place == place) {
            self.watch(place, view, cx);
        }
    }

    /// Marks a text each time that it changes.
    fn watch(&mut self, place: Place, view: &Entity<TextViewState>, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        if find.marked.contains_key(&view.entity_id()) {
            return;
        }
        let watch = cx.observe(view, |this, view, cx| this.mark(&view, cx));
        let marked = Marked { view: view.downgrade(), place, shown: None, _watch: watch };
        find.marked.insert(view.entity_id(), marked);
    }

    fn mark_all(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &self.find else { return };
        let views: Vec<_> = find.marked.values().filter_map(|marked| marked.view.upgrade()).collect();
        for view in views {
            self.mark(&view, cx);
        }
    }

    fn mark(&mut self, view: &Entity<TextViewState>, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        let Some(marked) = find.marked.get_mut(&view.entity_id()) else { return };
        let query = find.input.read(cx).value().to_string();
        let text = view.read(cx).rendered_text();
        let current = find.hits.get(find.current).filter(|hit| hit.place == marked.place).map(|hit| hit.ordinal);
        let shown = (text.clone(), query.clone(), current);
        let reveal = find.reveal && current.is_some();
        if marked.shown.as_ref() == Some(&shown) && !reveal {
            return;
        }
        let ranges = occurrences(text.as_str(), &query);
        // The words that the text draws can differ a little from its source, where the hits were counted.
        let current = current.filter(|_| !ranges.is_empty()).map(|ordinal| ordinal.min(ranges.len() - 1));
        let c = *cx.colors();
        let tone = |index| if Some(index) == current { c.found_here() } else { c.found() };
        let marks: Vec<_> =
            ranges.iter().enumerate().map(|(index, range)| RangeHighlight::new(range.clone(), tone(index))).collect();
        let reveal = current.filter(|_| reveal).and_then(|index| ranges.get(index).cloned());
        find.reveal &= reveal.is_none();
        marked.shown = Some(shown);
        view.update(cx, |view, cx| {
            let _ = view.set_range_highlights(marks, cx);
            if let Some(range) = reveal {
                let _ = view.reveal_range(range, cx);
            }
        });
    }

    pub(super) fn find_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let find = self.find.as_ref()?;
        let c = *cx.colors();
        let count = match find.hits.len() {
            _ if find.input.read(cx).value().is_empty() => String::new(),
            0 => "Aucun résultat".into(),
            total => format!("{} sur {total}", find.current + 1),
        };
        let moves = !find.hits.is_empty();
        let step = |delta| cx.listener(move |this, _: &ClickEvent, window, cx| this.next_hit(delta, window, cx));
        let (previous, next) = (step(-1), step(1));
        let close = cx.listener(|this, _: &ClickEvent, window, cx| this.end_find(window, cx));
        let bar = div()
            .id("find-bar")
            .test_support()
            .w(px(340.))
            .max_w(relative(1.))
            .h(px(34.))
            .row()
            .gap(px(4.))
            .pl(px(10.))
            .pr(px(4.))
            .rounded(px(8.))
            .bg(c.raised)
            .border_1()
            .border_color(c.link)
            .on_action(cx.listener(Self::close_find))
            .child(div().fill().child(Field::new(&find.input, "Chercher dans le fil").icon(Icon::Search).bare()))
            .child(
                div()
                    .id("find-count")
                    .test_support()
                    .aria_label(count.clone())
                    .type_small()
                    .text_color(c.text_faint)
                    .child(count),
            )
            .child(
                Button::icon("find-previous", Icon::ChevronUp, "Résultat précédent")
                    .disabled(!moves)
                    .on_click(previous),
            )
            .child(Button::icon("find-next", Icon::ChevronDown, "Résultat suivant").disabled(!moves).on_click(next))
            .child(Button::icon("find-close", Icon::Close, "Fermer la recherche").on_click(close));
        // A band above the log, so the bar hides no line and the log can show a hit under it.
        Some(div().row().flex_none().justify_end().px(px(20.)).pt(px(8.)).pb(px(4.)).child(bar).into_any_element())
    }
}

/// Where `needle` is in `text`, without regard to case, as byte ranges of `text`.
fn occurrences(text: &str, needle: &str) -> Vec<Range<usize>> {
    let needle: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    let mut found = Vec::new();
    if needle.is_empty() {
        return found;
    }
    let mut from = 0;
    for (start, _) in text.char_indices() {
        if start < from {
            continue;
        }
        if let Some(end) = match_at(&text[start..], &needle) {
            found.push(start..start + end);
            from = start + end;
        }
    }
    found
}

/// The length of the start of `text` that is `needle` in lower case, if it is.
fn match_at(text: &str, needle: &[char]) -> Option<usize> {
    let mut wanted = needle.iter();
    for (index, sign) in text.char_indices() {
        for lower in sign.to_lowercase() {
            if wanted.next() != Some(&lower) {
                return None;
            }
        }
        if wanted.as_slice().is_empty() {
            return Some(index + sign.len_utf8());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::occurrences;

    #[test]
    fn a_search_ignores_the_case() {
        assert_eq!(occurrences("Copie, copie et COPIE", "copie"), [0..5, 7..12, 16..21]);
    }

    #[test]
    fn a_search_gives_byte_ranges_after_accents() {
        assert_eq!(occurrences("déjà vu, Déjà", "déjà"), [0..6, 11..17]);
    }

    #[test]
    fn hits_do_not_overlap() {
        assert_eq!(occurrences("aaaa", "aa"), [0..2, 2..4]);
    }

    #[test]
    fn an_empty_search_finds_nothing() {
        assert!(occurrences("texte", "").is_empty());
    }

    #[test]
    fn a_needle_longer_than_the_text_is_not_found() {
        assert!(occurrences("co", "copie").is_empty());
    }
}
