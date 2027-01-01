//! What stays of the messages that Claude summarized.

use crate::{Layout as _, Tokens as _, Type as _, pixel::spot, size};
use gpui_kit::{AnyElement, App, ElementId, SharedString, TestSupportExt as _, Window, div, prelude::*, px};

/// The lines that one text takes at most.
const LINES: usize = 3;

/// The card in place of the older messages: how many they are, what they said, and the button that shows them.
#[derive(IntoElement)]
pub struct SummaryCard {
    id: ElementId,
    title: SharedString,
    said: Vec<(SharedString, SharedString)>,
    place: SharedString,
    action: Option<AnyElement>,
}

impl SummaryCard {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self { id: id.into(), title: title.into(), said: Vec::new(), place: SharedString::default(), action: None }
    }

    /// Its texts tell where they are, under the names that [`SummaryCard::spots`] gives.
    pub fn place(mut self, name: impl Into<SharedString>) -> Self {
        self.place = name.into();
        self
    }

    /// The names of the texts of a card: its title, then what two people said.
    pub fn spots(name: &str) -> Vec<SharedString> {
        (0..3).map(|at| format!("{name}-{at}").into()).collect()
    }

    /// Who said it, then the words.
    pub fn said(mut self, who: impl Into<SharedString>, words: impl Into<SharedString>) -> Self {
        let words = words.into();
        if !words.is_empty() {
            self.said.push((who.into(), words));
        }
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }
}

impl RenderOnce for SummaryCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let mut places = Self::spots(&self.place).into_iter().map(spot);
        let title = div().relative().children(places.next()).child(self.title.clone());
        let said = self.said.into_iter().zip(places.map(Some).chain(std::iter::repeat_with(|| None)));
        let said = said.map(|((who, words), place)| {
            let who = div().type_small().text_color(c.text_faint).child(who);
            let words = div().type_row().text_color(c.text).line_clamp(LINES).child(words);
            // The place is as wide as the words, so the points stop at their end.
            div().col().child(who).child(div().flex().child(div().relative().min_w_0().children(place).child(words)))
        });
        div()
            .id(self.id)
            .test_support()
            .aria_label(self.title)
            .col()
            .gap(px(10.))
            .pt(px(14.))
            .px(px(16.))
            .pb(px(10.))
            .border_1()
            .border_color(c.line)
            .rounded(px(size::RADIUS_CARD))
            .child(div().type_row().strong().text_color(c.text_strong).child(div().flex().child(title)))
            .children(said)
            .children(self.action.map(|action| div().flex().ml(px(-9.)).child(action)))
    }
}
