//! From the types of the language server protocol to the types of the app.

use crate::{
    Root,
    limits::{MAX_COMPLETIONS, MAX_PROBLEMS_PER_FILE},
    position::{Encoding, Lines},
};
use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionTextEdit, Diagnostic, DiagnosticSeverity, DocumentChanges,
    HoverContents, MarkedString, NumberOrString, OneOf, Position, Range, WorkspaceEdit,
};
use protocol::{Completion, HoverCard, Level, Place, Problem, TextEdit};
use std::cmp::Reverse;

pub(super) fn problems(
    root: &Root,
    path: &str,
    text: &str,
    encoding: Encoding,
    diagnostics: &[Diagnostic],
) -> Vec<Problem> {
    let lines = Lines::new(text);
    let mut problems: Vec<_> =
        diagnostics.iter().map(|diagnostic| problem(root, path, &lines, encoding, diagnostic)).collect();
    problems.sort_by_key(|problem| (problem.place.line, problem.place.column, problem.level));
    problems.truncate(MAX_PROBLEMS_PER_FILE);
    problems
}

pub(super) fn problem(
    root: &Root,
    path: &str,
    lines: &Lines<'_>,
    encoding: Encoding,
    diagnostic: &Diagnostic,
) -> Problem {
    let (end_line, end_column) = lines.server_to_window(diagnostic.range.end, encoding);
    let code = diagnostic.code.as_ref().map(|code| match code {
        NumberOrString::Number(code) => code.to_string(),
        NumberOrString::String(code) => code.clone(),
    });
    let source = match (diagnostic.source.clone().unwrap_or_default(), code.filter(|code| !code.is_empty())) {
        (source, Some(code)) if source.is_empty() => code,
        (source, Some(code)) => format!("{source}({code})"),
        (source, None) => source,
    };
    Problem {
        place: place(root, path, lines, encoding, diagnostic.range.start),
        end_line,
        end_column,
        level: level(diagnostic.severity),
        text: diagnostic.message.clone(),
        source,
    }
}

pub(super) fn place(root: &Root, path: &str, lines: &Lines<'_>, encoding: Encoding, at: Position) -> Place {
    let (line, column) = lines.server_to_window(at, encoding);
    let text = lines.line(at.line as usize).to_owned();
    Place { repo: root.repo().clone(), path: path.to_owned(), line, column, text }
}

fn level(severity: Option<DiagnosticSeverity>) -> Level {
    match severity {
        Some(DiagnosticSeverity::WARNING) => Level::Warning,
        Some(DiagnosticSeverity::INFORMATION) => Level::Info,
        Some(DiagnosticSeverity::HINT) => Level::Hint,
        _ => Level::Error,
    }
}

/// The code blocks at the start are the signature. The rest is the text, in Markdown.
pub(super) fn hover(contents: &HoverContents) -> Option<HoverCard> {
    let markdown = match contents {
        HoverContents::Scalar(part) => marked(part),
        HoverContents::Array(parts) => parts.iter().map(marked).collect::<Vec<_>>().join("\n\n"),
        HoverContents::Markup(markup) => markup.value.clone(),
    };
    let mut signature = Vec::new();
    let mut rest = skip_rules(&markdown);
    while let Some((code, after)) = code_block(rest) {
        signature.push(code.trim_matches('\n'));
        rest = skip_rules(after);
    }
    let card = HoverCard { signature: signature.join("\n"), text: rest.trim_end().to_owned() };
    (!card.signature.is_empty() || !card.text.is_empty()).then_some(card)
}

fn marked(part: &MarkedString) -> String {
    match part {
        MarkedString::String(text) => text.clone(),
        MarkedString::LanguageString(code) => format!("```{}\n{}\n```", code.language, code.value),
    }
}

fn skip_rules(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        let Some(rest) = text.strip_prefix("---") else { return text };
        text = rest.trim_start_matches('-');
    }
}

fn code_block(text: &str) -> Option<(&str, &str)> {
    let ticks = text.len() - text.trim_start_matches('`').len();
    if ticks < 3 {
        return None;
    }
    let (_, code) = text.split_once('\n')?;
    let close = format!("\n{}", &text[..ticks]);
    let end = code.find(&close)?;
    Some((&code[..end], &code[end + close.len()..]))
}

/// The edits of a workspace edit, by file and from the top. An edit that makes, moves or deletes a file is refused.
pub(super) fn edits<'a>(
    root: &Root,
    encoding: Encoding,
    edit: &WorkspaceEdit,
    text_of: impl Fn(&str) -> Option<&'a str>,
) -> Result<Vec<TextEdit>, String> {
    let mut files: Vec<(&str, Vec<&lsp_types::TextEdit>)> = Vec::new();
    match (&edit.document_changes, &edit.changes) {
        (Some(DocumentChanges::Edits(documents)), _) => {
            files
                .extend(documents.iter().map(|document| (document.text_document.uri.as_str(), plain(&document.edits))));
        }
        (Some(DocumentChanges::Operations(operations)), _) => {
            for operation in operations {
                match operation {
                    lsp_types::DocumentChangeOperation::Edit(document) => {
                        files.push((document.text_document.uri.as_str(), plain(&document.edits)));
                    }
                    lsp_types::DocumentChangeOperation::Op(_) => {
                        return Err("The change also creates, moves or deletes a file. Do it by hand.".into());
                    }
                }
            }
        }
        (None, Some(changes)) => {
            files.extend(changes.iter().map(|(uri, edits)| (uri.as_str(), edits.iter().collect())));
        }
        (None, None) => {}
    }
    let mut result = Vec::new();
    for (uri, edits) in files {
        let path = root.name_of_uri(uri).filter(|path| !path.starts_with('/'));
        let Some(path) = path else {
            return Err("The change touches a file outside the repository. Do it by hand.".into());
        };
        let lines = Lines::new(text_of(&path).unwrap_or_default());
        result.extend(edits.into_iter().map(|edit| text_edit(&path, &lines, encoding, edit.range, &edit.new_text)));
    }
    result.sort_by(|a, b| (&a.path, a.from, a.to).cmp(&(&b.path, b.from, b.to)));
    Ok(result)
}

fn plain(edits: &[OneOf<lsp_types::TextEdit, lsp_types::AnnotatedTextEdit>]) -> Vec<&lsp_types::TextEdit> {
    edits
        .iter()
        .map(|edit| match edit {
            OneOf::Left(edit) => edit,
            OneOf::Right(annotated) => &annotated.text_edit,
        })
        .collect()
}

pub(super) fn text_edit(path: &str, lines: &Lines<'_>, encoding: Encoding, range: Range, text: &str) -> TextEdit {
    TextEdit {
        path: path.to_owned(),
        from: lines.server_to_window(range.start, encoding),
        to: lines.server_to_window(range.end, encoding),
        text: text.to_owned(),
    }
}

/// The files that a workspace edit changes.
pub(super) fn edited_files(root: &Root, edit: &WorkspaceEdit) -> Vec<String> {
    let uris: Vec<&str> = match (&edit.document_changes, &edit.changes) {
        (Some(DocumentChanges::Edits(documents)), _) => {
            documents.iter().map(|document| document.text_document.uri.as_str()).collect()
        }
        (Some(DocumentChanges::Operations(operations)), _) => operations
            .iter()
            .filter_map(|operation| match operation {
                lsp_types::DocumentChangeOperation::Edit(document) => Some(document.text_document.uri.as_str()),
                lsp_types::DocumentChangeOperation::Op(_) => None,
            })
            .collect(),
        (None, Some(changes)) => changes.keys().map(|uri| uri.as_str()).collect(),
        (None, None) => Vec::new(),
    };
    uris.into_iter().filter_map(|uri| root.name_of_uri(uri)).collect()
}

/// The word that the user types. The window replaces it with `Completion::insert`.
pub(super) fn word_before(line: &str) -> &str {
    let start = line.char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map_or(line.len(), |(at, _)| at);
    &line[start..]
}

/// The whole word at a position, empty between two signs.
pub(super) fn word_at(text: &str, at: (u32, u32)) -> &str {
    let offset = Lines::new(text).offset(at);
    let start = offset - word_before(&text[..offset]).len();
    let end = text[offset..].find(|c| !is_word(c)).map_or(text.len(), |length| offset + length);
    &text[start..end]
}

pub(super) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// The items that match the typed word, the best first, each with its index in `items`.
pub(super) fn completions(
    items: &[CompletionItem],
    text: &str,
    at: (u32, u32),
    encoding: Encoding,
) -> Vec<(usize, Completion)> {
    let lines = Lines::new(text);
    let offset = lines.offset(at);
    let start = lines.offset((at.0, 1));
    let word = word_before(&text[start..offset]);
    let mut ranked: Vec<_> = items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let filter = item.filter_text.as_deref().unwrap_or(&item.label);
            let rank = rank(filter, word).or_else(|| rank(&item.label, word))?;
            let order = item.sort_text.as_deref().unwrap_or(&item.label);
            Some((rank, Reverse(item.preselect == Some(true)), order, index))
        })
        .collect();
    ranked.sort();
    ranked
        .into_iter()
        .filter_map(|(_, _, _, index)| {
            let insert = inserted(&items[index], &lines, text, offset - word.len(), encoding)?;
            Some((index, completion(&items[index], insert)))
        })
        .take(MAX_COMPLETIONS)
        .collect()
}

/// 0 for the same start, 1 for the same start in another case, 2 for the same letters in the same order.
fn rank(candidate: &str, word: &str) -> Option<u8> {
    let candidate = candidate.trim_start_matches(['.', '@', '#']);
    if candidate.starts_with(word) {
        return Some(0);
    }
    let mut letters = candidate.chars().flat_map(char::to_lowercase);
    let mut exact = true;
    for (index, wanted) in word.chars().flat_map(char::to_lowercase).enumerate() {
        let skipped = letters.by_ref().position(|letter| letter == wanted)?;
        if skipped > 0 {
            // A match that starts in the middle of a word is noise.
            if index == 0 && !starts_part(candidate, wanted) {
                return None;
            }
            exact = false;
        }
    }
    Some(if exact { 1 } else { 2 })
}

fn starts_part(candidate: &str, letter: char) -> bool {
    let mut last = '_';
    candidate.chars().any(|c| {
        let start = (!last.is_alphanumeric() && c.is_alphanumeric()) || (last.is_lowercase() && c.is_uppercase());
        last = c;
        start && c.to_lowercase().eq([letter])
    })
}

/// The text that replaces the typed word. `None` if the server changes text before the word, for example `.` to `?.`.
fn inserted(item: &CompletionItem, lines: &Lines<'_>, text: &str, word: usize, encoding: Encoding) -> Option<String> {
    let edit = match &item.text_edit {
        Some(CompletionTextEdit::Edit(edit)) => Some((edit.range, &edit.new_text)),
        Some(CompletionTextEdit::InsertAndReplace(edit)) => Some((edit.insert, &edit.new_text)),
        None => None,
    };
    let Some((range, new)) = edit else {
        return Some(item.insert_text.clone().unwrap_or_else(|| item.label.clone()));
    };
    let from = lines.offset(lines.server_to_window(range.start, encoding));
    if from <= word {
        new.strip_prefix(&text[from..word]).map(str::to_owned)
    } else {
        Some(format!("{}{new}", text.get(word..from)?))
    }
}

fn completion(item: &CompletionItem, insert: String) -> Completion {
    let label = item.label.trim_start_matches(['•', ' ']).to_owned();
    let mut details: Vec<&str> = Vec::new();
    if let Some(more) = &item.label_details {
        details.extend(more.detail.as_deref().into_iter().chain(more.description.as_deref()).map(str::trim));
    }
    if let Some(detail) = item.detail.as_deref()
        && !details.contains(&detail)
    {
        details.push(detail);
    }
    details.retain(|detail| !detail.is_empty());
    Completion { label, detail: details.join(" "), insert, kind: kind(item.kind).to_owned() }
}

fn kind(kind: Option<CompletionItemKind>) -> &'static str {
    match kind {
        Some(CompletionItemKind::METHOD) => "method",
        Some(CompletionItemKind::FUNCTION) => "function",
        Some(CompletionItemKind::CONSTRUCTOR) => "constructor",
        Some(CompletionItemKind::FIELD) => "field",
        Some(CompletionItemKind::VARIABLE) => "variable",
        Some(CompletionItemKind::CLASS) => "class",
        Some(CompletionItemKind::INTERFACE) => "interface",
        Some(CompletionItemKind::MODULE) => "module",
        Some(CompletionItemKind::PROPERTY) => "property",
        Some(CompletionItemKind::UNIT | CompletionItemKind::VALUE) => "value",
        Some(CompletionItemKind::ENUM) => "enum",
        Some(CompletionItemKind::KEYWORD) => "keyword",
        Some(CompletionItemKind::SNIPPET) => "snippet",
        Some(CompletionItemKind::FILE | CompletionItemKind::FOLDER) => "file",
        Some(CompletionItemKind::ENUM_MEMBER) => "enum_member",
        Some(CompletionItemKind::CONSTANT) => "constant",
        Some(CompletionItemKind::STRUCT) => "struct",
        Some(CompletionItemKind::OPERATOR) => "operator",
        Some(CompletionItemKind::TYPE_PARAMETER) => "type_parameter",
        _ => "text",
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use protocol::RepoId;
    use serde_json::{Value, json};

    fn root() -> Root {
        Root::new(RepoId::from("repo_1"), "/work/app")
    }

    fn item(value: Value) -> CompletionItem {
        serde_json::from_value(value).unwrap()
    }

    fn card(markdown: &str) -> HoverCard {
        hover(&HoverContents::Markup(lsp_types::MarkupContent {
            kind: lsp_types::MarkupKind::Markdown,
            value: markdown.into(),
        }))
        .unwrap()
    }

    #[test]
    fn the_signature_is_apart_from_the_text() {
        let go = card("```go\nfunc Add(a int, b int) int\n```\n\n---\n\nAdd adds.\n\n```go\nAdd(1, 2)\n```\n");
        assert_eq!(go.signature, "func Add(a int, b int) int");
        assert_eq!(go.text, "Add adds.\n\n```go\nAdd(1, 2)\n```");
        let rust = card("\n```rust\ndemo::math\n```\n\n```rust\npub fn add(a: i32) -> i32\n```\n\n---\n\nAdds.");
        assert_eq!((rust.signature.as_str(), rust.text.as_str()), ("demo::math\npub fn add(a: i32) -> i32", "Adds."));
        assert_eq!(card("Only text").signature, "");
    }

    #[test]
    fn an_empty_hover_gives_no_card() {
        assert_eq!(hover(&HoverContents::Array(vec![])), None);
        let old = HoverContents::Array(vec![
            MarkedString::LanguageString(lsp_types::LanguageString { language: "ts".into(), value: "let a: 1".into() }),
            MarkedString::String("Doc".into()),
        ]);
        assert_eq!(hover(&old), Some(HoverCard { signature: "let a: 1".into(), text: "Doc".into() }));
    }

    #[test]
    fn a_problem_keeps_its_source_and_its_line() {
        let diagnostic: Diagnostic = serde_json::from_value(json!({
            "range": {"start": {"line": 1, "character": 5}, "end": {"line": 1, "character": 6}},
            "severity": 2, "code": 2322, "source": "ts", "message": "wrong",
        }))
        .unwrap();
        let problems = problems(&root(), "a.ts", "x\né🦀b\n", Encoding::Utf8, &[diagnostic]);
        let problem = &problems[0];
        assert_eq!((problem.place.line, problem.place.column), (2, 2));
        assert_eq!(
            (problem.level, problem.source.as_str(), problem.place.text.as_str()),
            (Level::Warning, "ts(2322)", "é🦀b")
        );
    }

    #[test]
    fn reads_both_forms_of_a_workspace_edit() {
        let change = json!({"range": {"start": {"line": 0, "character": 4}, "end": {"line": 0, "character": 6}}, "newText": "n"});
        let forms = [
            json!({"changes": {"file:///work/app/a.rs": [change]}}),
            json!({"documentChanges": [{"textDocument": {"uri": "file:///work/app/a.rs", "version": 1}, "edits": [change]}]}),
        ];
        for form in forms {
            let edit: WorkspaceEdit = serde_json::from_value(form).unwrap();
            assert_eq!(edited_files(&root(), &edit), ["a.rs"]);
            let edits = edits(&root(), Encoding::Utf8, &edit, |_| Some("é= ab")).unwrap();
            assert_eq!(edits, [TextEdit { path: "a.rs".into(), from: (1, 4), to: (1, 6), text: "n".into() }]);
        }
    }

    #[test]
    fn refuses_an_edit_that_the_app_cannot_do() {
        let outside: WorkspaceEdit = serde_json::from_value(json!({"changes": {"file:///usr/a.rs": []}})).unwrap();
        assert!(edits(&root(), Encoding::Utf16, &outside, |_| None).unwrap_err().contains("outside"));
        let moved: WorkspaceEdit = serde_json::from_value(json!({"documentChanges": [
            {"kind": "rename", "oldUri": "file:///work/app/a.rs", "newUri": "file:///work/app/b.rs"},
        ]}))
        .unwrap();
        assert!(edits(&root(), Encoding::Utf16, &moved, |_| None).unwrap_err().contains("moves"));
    }

    #[test]
    fn completions_follow_the_typed_word() {
        let items = [
            item(json!({"label": "unrelated"})),
            item(json!({"label": "PushAll", "sortText": "0"})),
            item(json!({"label": "pushFront", "sortText": "2", "kind": 2})),
            item(json!({"label": "push", "sortText": "1", "detail": "(item)", "labelDetails": {"description": "std"}})),
            item(json!({"label": "toPush", "sortText": "0"})),
            item(json!({"label": "output_shared"})),
        ];
        let found: Vec<_> = completions(&items, "a.pu", (1, 5), Encoding::Utf16);
        let labels: Vec<_> = found.iter().map(|(_, completion)| completion.label.as_str()).collect();
        assert_eq!(labels, ["push", "pushFront", "PushAll", "toPush"]);
        assert_eq!(found[0].1.detail, "std (item)");
        assert_eq!((found[0].0, found[1].1.kind.as_str()), (3, "method"));
    }

    #[test]
    fn the_inserted_text_replaces_only_the_word() {
        let edit = |from: u32, to: u32, text: &str| {
            let range = json!({"start": {"line": 0, "character": from}, "end": {"line": 0, "character": to}});
            [item(json!({"label": "name", "textEdit": {"range": range, "newText": text}}))]
        };
        let insert = |items: &[CompletionItem]| {
            completions(items, "user.na", (1, 8), Encoding::Utf16).pop().map(|(_, completion)| completion.insert)
        };
        assert_eq!(insert(&edit(5, 7, "name")).as_deref(), Some("name"));
        assert_eq!(insert(&edit(4, 7, ".name")).as_deref(), Some("name"));
        assert_eq!(insert(&edit(4, 7, "?.name")), None);
        assert_eq!(insert(&edit(6, 7, "ame()")).as_deref(), Some("name()"));
    }

    #[test]
    fn completions_have_a_maximum() {
        let items: Vec<_> = (0..500).map(|n| item(json!({"label": format!("item{n:03}")}))).collect();
        let found = completions(&items, "", (1, 1), Encoding::Utf16);
        assert_eq!(found.len(), MAX_COMPLETIONS);
        assert_eq!(found[199].1.label, "item199");
    }

    #[test]
    fn the_word_stops_at_a_sign() {
        assert_eq!(word_before("a.b$c_é"), "b$c_é");
        assert_eq!(word_before("a."), "");
        assert_eq!(word_before(""), "");
    }

    #[test]
    fn finds_the_word_around_a_position() {
        let text = "a 🦀total(x)\n$end";
        assert_eq!([(1, 5), (1, 7), (1, 10)].map(|at| word_at(text, at)), ["total"; 3]);
        assert_eq!((word_at(text, (2, 3)), word_at(text, (1, 12)), word_at("", (1, 1))), ("$end", "x", ""));
        assert_eq!(word_at("a  b", (1, 3)), "");
    }
}
