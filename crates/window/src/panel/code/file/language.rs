//! What the language server knows: the card of a name, its definition, its uses, the completion and the fixes.

use super::{FileView, Fixes, State, text};
use crate::{client::Ask as _, panel::code::Wish};
use gpui_kit::component::highlighter::{Diagnostic, DiagnosticSeverity};
use gpui_kit::component::input::{
    CompletionProvider, DefinitionProvider, EditorState, HoverProvider, Rope, RopeExt as _,
};
use lsp_types::{CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit};
use protocol::{Completion, HoverCard, Level, Place as CodePlace, Problem, Query, Refusal, Reply, RepoId};
use std::{cell::RefCell, ops::Range, rc::Rc, str::FromStr as _, time::Duration};
use ui::prelude::*;

/// The pointer can cross a small gap between the word and its card.
const GRACE: Duration = Duration::from_millis(220);
/// The scroll to a problem happens in the next frame, and the rows have their place only after it.
const SETTLE: Duration = Duration::from_millis(24);

/// What floats beside a word.
pub struct Card {
    /// The word, in the window.
    pub at: Bounds<Pixels>,
    pub range: Range<usize>,
    pub hover: Option<HoverCard>,
    pub problem: Option<Problem>,
    pub note: Option<SharedString>,
}

/// What each service needs, without a read of the editor, which is busy when it asks.
struct Language {
    view: WeakEntity<FileView>,
    repo: RepoId,
    path: String,
    /// The last definitions. The toolkit gives back only an address, which holds the position in this list.
    places: Rc<RefCell<Vec<CodePlace>>>,
}

pub fn install(editor: &mut EditorState, view: WeakEntity<FileView>, repo: RepoId, path: String) {
    let places = Rc::default();
    let language = Rc::new(Language { view: view.clone(), repo, path, places: Rc::clone(&places) });
    let lsp = editor.lsp_mut();
    lsp.hover_provider = Some(language.clone());
    lsp.completion_provider = Some(language.clone());
    lsp.definition_provider = Some(language);
    lsp.completion_menu.max_width = px(440.);
    lsp.show_document = Some(Rc::new(move |params, window, cx| {
        let index: usize = params.uri.path().as_str().parse().unwrap_or(0);
        let Some(place) = places.borrow().get(index).cloned() else { return true };
        let view = view.clone();
        window.defer(cx, move |_, cx| {
            let _ = view.update(cx, |_, cx| cx.emit(Wish::at(place)));
        });
        true
    }));
}

impl Language {
    fn at(&self, text: &Rope, offset: usize) -> CodePlace {
        place_of(&self.repo, &self.path, text, offset)
    }
}

fn place_of(repo: &RepoId, path: &str, text: &Rope, offset: usize) -> CodePlace {
    let (line, column) = text::place(text, offset);
    CodePlace { repo: repo.clone(), path: path.into(), line, column, text: text::line(text, line as usize - 1) }
}

fn is_name(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_' || letter == '$'
}

/// The name that ends at a byte, to replace it with the completion.
fn name_before(text: &Rope, offset: usize) -> Range<usize> {
    let row = text.offset_to_point(offset).row;
    let before = text.slice(text.line_start_offset(row)..offset).to_string();
    let start = before.trim_end_matches(is_name).len();
    offset - (before.len() - start)..offset
}

impl HoverProvider for Language {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<Option<lsp_types::Hover>>> {
        let _ = self.view.update(cx, |view, cx| view.hover(text, offset, cx));
        Task::ready(Ok(None))
    }
}

impl DefinitionProvider for Language {
    fn definitions(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<Vec<lsp_types::LocationLink>>> {
        let answer = cx.ask(Query::Definition { at: self.at(text, offset), text: None });
        let known = self.places.clone();
        cx.spawn(async move |_| {
            let Ok(Reply::Places(places)) = answer.await else { return Ok(Vec::new()) };
            let link = |index: usize| {
                Some(lsp_types::LocationLink {
                    origin_selection_range: None,
                    target_uri: lsp_types::Uri::from_str(&format!("place:{index}")).ok()?,
                    target_range: Default::default(),
                    target_selection_range: Default::default(),
                })
            };
            let links = (0..places.len()).filter_map(link).collect();
            known.replace(places);
            Ok(links)
        })
    }
}

impl CompletionProvider for Language {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<CompletionResponse>> {
        let at = self.at(text, offset);
        let name = name_before(text, offset);
        let range =
            lsp_types::Range { start: text.offset_to_position(name.start), end: text.offset_to_position(name.end) };
        let text = text.clone();
        cx.spawn(async move |cx| {
            let text = cx.background_spawn(async move { text.to_string() }).await;
            let answer = cx.update(|cx| cx.ask(Query::Complete { at, text })).await;
            let Ok(Reply::Completions(known)) = answer else { return Ok(CompletionResponse::Array(Vec::new())) };
            Ok(CompletionResponse::Array(known.into_iter().map(|known| item(known, range)).collect()))
        })
    }

    fn is_completion_trigger(&self, _: usize, text: &str, _: &mut App) -> bool {
        let mut letters = text.chars();
        matches!((letters.next(), letters.next()), (Some(letter), None) if is_name(letter) || letter == '.')
    }
}

fn item(known: Completion, range: lsp_types::Range) -> CompletionItem {
    let kind = match known.kind.as_str() {
        "function" => CompletionItemKind::FUNCTION,
        "method" => CompletionItemKind::METHOD,
        "class" => CompletionItemKind::CLASS,
        "interface" => CompletionItemKind::INTERFACE,
        "module" => CompletionItemKind::MODULE,
        "property" | "field" => CompletionItemKind::PROPERTY,
        "keyword" => CompletionItemKind::KEYWORD,
        "constant" => CompletionItemKind::CONSTANT,
        _ => CompletionItemKind::VARIABLE,
    };
    CompletionItem {
        label: known.label,
        detail: Some(known.detail).filter(|detail| !detail.is_empty()),
        kind: Some(kind),
        text_edit: Some(CompletionTextEdit::Edit(lsp_types::TextEdit { range, new_text: known.insert })),
        ..CompletionItem::default()
    }
}

impl FileView {
    pub(super) fn problems<'a>(&self, cx: &'a App) -> &'a [Problem] {
        cx.live().problems.get(&(self.repo.clone(), self.path.clone())).map_or(&[], Vec::as_slice)
    }

    fn problem_at(&self, text: &Rope, offset: usize, cx: &App) -> Option<Problem> {
        let problems = self.problems(cx).iter().filter(|problem| {
            let from = text::offset(text, (problem.place.line, problem.place.column));
            (from..=text::offset(text, (problem.end_line, problem.end_column))).contains(&offset)
        });
        problems.min_by_key(|problem| problem.level).cloned()
    }

    /// The editor is busy here, so this reads only the text that it gives.
    fn hover(&mut self, text: &Rope, offset: usize, cx: &mut Context<Self>) {
        let inside = self.card.as_ref().is_some_and(|card| card.range.contains(&offset));
        if inside || self.rename.is_some() || self.fixes.is_some() || self.menu.is_some() {
            return;
        }
        let problem = self.problem_at(text, offset, cx);
        let word = text.word_range(offset).filter(|range| text.slice(range.clone()).chars().any(is_name));
        let Some(range) = word.or_else(|| problem.as_ref().map(|_| offset..offset + 1)) else { return };
        let at = place_of(&self.repo, &self.path, text, range.start);
        let unsaved = self.dirty.then(|| text.clone());
        self.thinking = cx.spawn(async move |this, cx| {
            let text = match unsaved {
                Some(text) => Some(cx.background_spawn(async move { text.to_string() }).await),
                None => None,
            };
            let Ok(answer) = this.update(cx, |_, cx| cx.ask(Query::Hover { at, text })) else { return };
            let hover = match answer.await {
                Ok(Reply::Hover(hover)) => hover,
                _ => None,
            };
            if hover.is_some() || problem.is_some() {
                let _ = this.update(cx, |this, cx| this.show_card(range, hover, problem, None, cx));
            }
        });
    }

    /// The card of the name under the cursor, for the keyboard.
    pub fn about(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        let (text, cursor) = (editor.text().clone(), editor.cursor());
        self.forget(cx);
        self.hover(&text, cursor, cx);
    }

    fn show_card(
        &mut self,
        range: Range<usize>,
        hover: Option<HoverCard>,
        problem: Option<Problem>,
        note: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let at = self.editor.read(cx).range_to_bounds(&range);
        self.hiding = Task::ready(());
        self.card = at.map(|at| Card { at, range, hover, problem, note });
        cx.notify();
    }

    /// The card stays while the pointer is on the word or on the card.
    pub(super) fn point(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.clear_diagnostic_popover(cx));
        let Some(card) = &self.card else { return };
        if card.at.dilate(px(4.)).contains(&at) {
            self.hiding = Task::ready(());
        } else if self.hiding.is_ready() {
            self.hide_card(cx);
        }
    }

    pub(super) fn hide_card(&mut self, cx: &mut Context<Self>) {
        self.hiding = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(GRACE).await;
            let _ = this.update(cx, |this, cx| {
                this.card = None;
                cx.notify();
            });
        });
    }

    pub(super) fn keep_card(&mut self) {
        self.hiding = Task::ready(());
    }

    /// The name under the cursor, or just before it.
    pub(super) fn name(&self, cx: &App) -> Option<(Range<usize>, String)> {
        let editor = self.editor.read(cx);
        let (text, cursor) = (editor.text(), editor.cursor());
        let is_word = |range: &Range<usize>| text.slice(range.clone()).chars().all(is_name) && !range.is_empty();
        let here = text.word_range(cursor).filter(is_word);
        let before = || text.word_range(cursor.checked_sub(1)?).filter(is_word);
        let range = here.or_else(before)?;
        let word = text.slice(range.clone()).to_string();
        Some((range, word))
    }

    fn name_place(&self, start: usize, cx: &App) -> CodePlace {
        place_of(&self.repo, &self.path, self.editor.read(cx).text(), start)
    }

    /// Asks for the places of the name under the cursor, then gives them to `then`.
    fn places_of(
        &mut self,
        query: fn(CodePlace) -> Query,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Range<usize>, String, Vec<CodePlace>, &mut Context<Self>) + 'static,
    ) {
        let Some((range, word)) = self.name(cx) else { return };
        self.forget(cx);
        let at = self.name_place(range.start, cx);
        let answer = cx.ask(query(at));
        self.thinking = cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| match answer {
                Ok(Reply::Places(places)) => then(this, range, word, places, cx),
                Ok(_) => {}
                Err(refusal) => this.say(range, refused(&refusal), cx),
            });
        });
    }

    fn say(&mut self, range: Range<usize>, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.show_card(range, None, None, Some(text.into()), cx);
    }

    pub fn definition(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.places_of(
            |at| Query::Definition { at, text: None },
            cx,
            |this, range, word, mut places, cx| match places.len() {
                0 => this.say(range, format!("Aucune définition pour « {word} »"), cx),
                1 => cx.emit(Wish::at(places.remove(0))),
                _ => cx.emit(Wish::Found { word, places }),
            },
        );
    }

    pub fn references(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.places_of(
            |at| Query::References { at, text: None },
            cx,
            |_, _, word, places, cx| {
                cx.emit(Wish::Found { word, places });
            },
        );
    }

    /// Offers the fixes of the problem under the cursor, or of the first one of the line.
    pub fn fixes(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        let (text, cursor) = (editor.text().clone(), editor.cursor());
        let line = text::place(&text, cursor).0;
        let problem = self
            .problem_at(&text, cursor, cx)
            .or_else(|| self.problems(cx).iter().find(|problem| problem.place.line == line).cloned());
        self.forget(cx);
        match problem {
            Some(problem) => self.fix(problem, cx),
            None => self.say(cursor..cursor, "Aucun problème à corriger sur cette ligne", cx),
        }
    }

    pub(super) fn fix(&mut self, problem: Problem, cx: &mut Context<Self>) {
        self.card = None;
        let text = self.editor.read(cx).text();
        let from = text::offset(text, (problem.place.line, problem.place.column));
        let answer = cx.ask(Query::Fixes { problem: problem.clone(), text: None });
        self.thinking = cx.spawn(async move |this, cx| {
            let fixes = match answer.await {
                Ok(Reply::Fixes(fixes)) => fixes,
                _ => Vec::new(),
            };
            let _ = this.update(cx, |this, cx| {
                let Some(at) = this.editor.read(cx).range_to_bounds(&(from..from)) else { return };
                let at = at.bottom_left() + point(px(0.), px(4.));
                this.fixes = Some(Fixes { at, problem, fixes, chosen: 0 });
                cx.notify();
            });
        });
    }

    pub fn next_problem(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step_problem(true, window, cx);
    }

    pub fn previous_problem(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step_problem(false, window, cx);
    }

    /// After the last problem comes the first one.
    fn step_problem(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.place(cx);
        let mut problems = self.problems(cx).to_vec();
        problems.sort_by_key(|problem| (problem.place.line, problem.place.column));
        let at = |problem: &&Problem| (problem.place.line, problem.place.column);
        let next = if forward {
            problems.iter().find(|problem| at(problem) > here).or(problems.first())
        } else {
            problems.iter().rev().find(|problem| at(problem) < here).or(problems.last())
        };
        let Some(problem) = next.cloned() else { return };
        self.reach(at(&&problem), window, cx);
        self.thinking = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |this, cx| {
                let text = this.editor.read(cx).text();
                let from = text::offset(text, (problem.place.line, problem.place.column));
                let range = from..text::offset(text, (problem.end_line, problem.end_column));
                this.show_card(range, None, Some(problem), None, cx);
            });
        });
    }

    pub(super) fn underline(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.state, State::Ready) {
            return;
        }
        let problems = self.problems(cx).to_vec();
        self.editor.update(cx, |editor, cx| {
            let text = editor.text().clone();
            let Some(shown) = editor.diagnostics_mut() else { return };
            shown.reset(&text);
            shown.extend(problems.iter().map(|problem| {
                let from = text::position(&text, (problem.place.line, problem.place.column));
                let to = text::position(&text, (problem.end_line, problem.end_column));
                let level = match problem.level {
                    Level::Error => DiagnosticSeverity::Error,
                    Level::Warning => DiagnosticSeverity::Warning,
                    Level::Info => DiagnosticSeverity::Info,
                    Level::Hint => DiagnosticSeverity::Hint,
                };
                Diagnostic::new(from..to, problem.text.clone()).with_severity(level)
            }));
            cx.notify();
        });
        cx.notify();
    }
}

fn refused(refusal: &Refusal) -> String {
    crate::words::refusal(refusal).0.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_completion_replaces_the_name_before_the_cursor() {
        let text = Rope::from("const a = page.rebu;\nété");
        assert_eq!(name_before(&text, 19), 15..19);
        assert_eq!(name_before(&text, 15), 15..15);
        assert_eq!(name_before(&text, text.len()), 21..text.len());
    }
}
