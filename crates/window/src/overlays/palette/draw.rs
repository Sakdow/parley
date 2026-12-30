use super::{
    LETTERS, Palette,
    find::{Entry, Row as Found, Start},
    grep,
};
use crate::{go::PaletteMode, words};
use protocol::PullState;
use std::ops::Range;
use ui::prelude::*;

const WIDTH: f32 = 620.;
const HEAD: f32 = 50.;
/// The most that the palette takes of the window.
const SHARE: f32 = 0.74;
const TITLE: f32 = 32.;
const ROW: f32 = 34.;
const LINE: f32 = 24.;
/// The width of what stands at the end of a row.
const NOTE: f32 = 220.;
/// The space around the rows.
const PAD: f32 = 6.;

pub fn placeholder(mode: PaletteMode) -> &'static str {
    match mode {
        PaletteMode::All => "Search, or go to a page",
        PaletteMode::Files => "Go to file",
        PaletteMode::Text => "Search in files",
    }
}

fn height(entry: &Entry, first: bool) -> f32 {
    match entry {
        // The first title is close to the line above it.
        Entry::Title(_) if first => TITLE - 4.,
        Entry::Title(_) => TITLE,
        Entry::Row(_) => ROW,
        Entry::File { .. } => {
            if first {
                ROW
            } else {
                ROW + 4.
            }
        }
        Entry::Line { .. } => LINE,
    }
}

fn marked(text: &SharedString, marks: &[Range<usize>], cx: &App) -> StyledText {
    let style = HighlightStyle { background_color: Some(cx.colors().selection), ..Default::default() };
    StyledText::new(text.clone()).with_highlights(marks.iter().cloned().map(|range| (range, style)))
}

fn pull_color(state: PullState, cx: &App) -> Hsla {
    let c = cx.colors();
    match state {
        PullState::Open => c.added,
        PullState::Merged => c.hues.violet,
        PullState::Closed => c.removed,
    }
}

impl Palette {
    fn entry(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let Some(entry) = self.entries.get(at) else { return div().into_any_element() };
        let on = self.selected == Some(at);
        let high = px(height(entry, at == 0));
        let open = cx.listener(move |this, _: &ClickEvent, window, cx| this.open(at, window, cx));
        match entry {
            Entry::Title(title) => div()
                .flex()
                .items_end()
                .h(high)
                .px(px(9.))
                .pb(px(5.))
                .type_small()
                .text_color(c.text_faint)
                .child(title.clone())
                .into_any_element(),
            Entry::Row(row) => self.row(at, row, on, cx).on_click(open).into_any_element(),
            Entry::File { icon, name, folder, count } => div()
                .flex()
                .items_end()
                .h(high)
                .pb(px(5.))
                .gap(px(8.))
                .px(px(9.))
                .child(file_icon(*icon, false).mb(px(2.)))
                .child(div().flex_none().child(name.clone()))
                .child(div().fill().truncate().text_color(c.text_faint).child(folder.clone()))
                .child(div().text_color(c.text_faint).child(count.to_string()))
                .into_any_element(),
            Entry::Line { number, text, marks, .. } => Row::new(("result", at))
                .name(format!("Line {number}, {text}"))
                .selected(on)
                .min_h(high)
                .h(high)
                .start(
                    div()
                        .type_code()
                        .w(px(34.))
                        .flex_none()
                        .text_right()
                        .text_color(c.text_faint)
                        .child(number.to_string()),
                )
                .child(div().type_code().whitespace_nowrap().overflow_hidden().child(marked(text, marks, cx)))
                .on_click(open)
                .into_any_element(),
        }
    }

    fn row(&self, at: usize, row: &Found, on: bool, cx: &App) -> Row {
        let c = *cx.colors();
        let end = match &row.keys {
            Some(keys) => key_hint(keys.clone(), cx),
            None => div().max_w(px(NOTE)).truncate().text_color(c.text_faint).child(row.note.clone()),
        };
        let label = div().max_w_full().flex_shrink_1().truncate().child(marked(&row.label, &row.marks, cx));
        Row::new(("result", at))
            .name(words::join([row.label.to_string(), row.detail.to_string(), row.note.to_string()]))
            .selected(on)
            .h(px(ROW))
            .gap(px(12.))
            .type_row()
            .start(match &row.start {
                Start::Icon(glyph) => icon(*glyph).text_color(if on { c.text } else { c.text_soft }).into_any_element(),
                Start::Pull(state) => icon(Icon::Pull).text_color(pull_color(*state, cx)).into_any_element(),
                Start::Ticket(glyph, project) => icon(*glyph).text_color(c.hues.of(project)).into_any_element(),
                Start::File(glyph) => file_icon(*glyph, false).into_any_element(),
                Start::Sign(sign) => Emblem::new(sign).size(size::ICON).into_any_element(),
            })
            .child(label)
            .when(row.waits, |el| el.child(Dot::new(Tone::Signal)))
            .when(!row.detail.is_empty(), |el| {
                el.child(div().fill().truncate().text_color(c.text_faint).child(row.detail.clone()))
            })
            .end(end)
    }

    fn options(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let options = self.options;
        let toggle = |id: &'static str, label: &'static str, name: &'static str, on: bool| {
            Button::new(id, label).small().quiet().selected(on).tip(name)
        };
        let case = cx.listener(|this, _: &ClickEvent, window, cx| this.set_options(|o| o.case = !o.case, window, cx));
        let word = cx.listener(|this, _: &ClickEvent, window, cx| this.set_options(|o| o.word = !o.word, window, cx));
        let regex =
            cx.listener(|this, _: &ClickEvent, window, cx| this.set_options(|o| o.regex = !o.regex, window, cx));
        div()
            .row()
            .gap(px(2.))
            .h(px(38.))
            .pl(px(8.))
            .pr(px(15.))
            .border_b_1()
            .border_color(c.line)
            .child(toggle("case", "Aa", "Match case", options.case).on_click(case))
            .child(toggle("word", "Word", "Match whole word", options.word).on_click(word))
            .child(toggle("regex", ".*", "Use regular expression", options.regex).on_click(regex))
            .child(div().w(px(1.)).h(px(16.)).mx(px(8.)).bg(c.line_strong))
            .child(div().fill().child(Field::new(&self.globs, "Files to search").bare()))
            .child(div().type_small().text_color(c.text_faint).whitespace_nowrap().child(self.count()))
    }

    fn count(&self) -> String {
        let lines = self.places.len();
        if lines == 0 {
            return String::new();
        }
        if lines >= grep::LIMIT as usize {
            return format!("First {} lines", words::thousands(lines as u64));
        }
        let files = self.entries.iter().filter(|entry| matches!(entry, Entry::File { .. })).count();
        format!("{} in {}", words::count(lines, "line"), words::count(files, "file"))
    }

    /// Why the list is empty, or that the engine still searches.
    fn quiet(&self, cx: &App) -> Option<String> {
        let text = self.text(cx);
        if let Some(refused) = &self.refused {
            return Some(refused.clone());
        }
        if self.slow {
            return Some("Searching…".into());
        }
        let done = self.answered.as_ref() == Some(&text);
        if !self.entries.is_empty() || !done || self.found_nothing(cx) {
            return None;
        }
        Some(match self.mode {
            PaletteMode::Text if self.repos(cx).is_empty() => "No repo in this workspace.".into(),
            PaletteMode::Text if text.chars().count() < LETTERS => format!("Type at least {LETTERS} letters."),
            _ if self.scope.workspace.is_none() => "Open a workspace to search.".into(),
            _ => format!("No results for “{text}”"),
        })
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.palette").entered();
        let c = *cx.colors();
        let total: f32 = self.entries.iter().enumerate().map(|(at, entry)| height(entry, at == 0)).sum();
        let this = cx.entity();
        let rows = list(self.list.clone(), move |at, _, cx| this.update(cx, |this, cx| this.entry(at, cx)));
        let quiet = self.quiet(cx);
        let most = f32::from(window.viewport_size().height) * SHARE - HEAD - PAD * 2.;
        let ask = cx.listener(|this, _: &ClickEvent, window, cx| this.ask_claude(window, cx));
        let none = self.found_nothing(cx).then(|| {
            let text = match self.mode {
                PaletteMode::All => "Nothing has this name.",
                PaletteMode::Files => "No file has this name.",
                PaletteMode::Text => "No file has this text.",
            };
            let ask = Button::new("ask-claude", "Ask Claude").key("Enter").on_click(ask);
            let grep = cx.listener(|this, _: &ClickEvent, window, cx| this.switch(PaletteMode::Text, window, cx));
            let grep = Button::new("search-files", "Search in files").quiet().on_click(grep);
            let grep = (self.mode == PaletteMode::All).then_some(grep);
            nothing_here(text, [ask].into_iter().chain(grep), cx)
        });
        div()
            .id("palette")
            .test_support()
            .role(accesskit::Role::Dialog)
            .aria_label(placeholder(self.mode))
            .floating(cx)
            .type_body()
            .text_color(c.text)
            .col()
            .w(px(WIDTH))
            .overflow_hidden()
            .capture_key_down(cx.listener(Self::pressed))
            .child(
                div().row().h(px(HEAD)).px(px(16.)).border_b_1().border_color(c.line).child(
                    div().fill().child(Field::new(&self.input, placeholder(self.mode)).icon(Icon::Search).bare()),
                ),
            )
            .when(self.mode == PaletteMode::Text, |el| el.child(self.options(cx)))
            .when(!self.entries.is_empty(), |el| {
                el.child(div().px(px(PAD)).py(px(PAD)).child(rows.w_full().h(px(total.min(most)))))
            })
            .children(none)
            .children(quiet.map(|text| div().px(px(15.)).py(px(12.)).text_color(c.text_faint).child(text)))
    }
}
