use super::{
    Error, Kind, Servers, convert,
    session::{Caps, Session},
};
use crate::{
    Language, Root, edits,
    limits::{MAX_DOCUMENT_BYTES, MAX_FIXES, MAX_PLACES, MAX_SYMBOLS},
    position::{Encoding, Lines},
};
use anyhow::{Context, anyhow};
use lsp_types::{
    CodeAction, CodeActionOrCommand, CompletionResponse, GotoDefinitionResponse, Hover, Location, OneOf, Range,
    WorkspaceEdit, WorkspaceSymbolResponse,
};
use protocol::{Completion, Fix, HoverCard, Place, Problem, TextEdit};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path, sync::Arc, time::Duration};

/// A symbol of the repository, for the palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    /// For example the module or the class around it.
    pub container: String,
    pub place: Place,
}

/// One question to one server.
struct Question<'a> {
    root: &'a Root,
    kind: Kind,
    path: &'a str,
    /// The text of the window. Without it, the last text of the window or the file on the disk.
    text: Option<&'a str>,
    what: &'static str,
    provider: &'static str,
    method: &'static str,
    limit: Duration,
}

struct Answered {
    session: Arc<Session>,
    encoding: Encoding,
    text: Arc<str>,
    value: Value,
}

impl Answered {
    fn read<T: DeserializeOwned>(&mut self) -> Result<Option<T>, Error> {
        serde_json::from_value(self.value.take()).map_err(|error| Error::Refused {
            server: self.session.kind,
            reason: format!("Its answer has an unknown form: {error}."),
        })
    }
}

/// Each method has a time limit and starts the server if necessary. Drop the future to cancel the question.
impl Servers {
    #[tracing::instrument(skip_all, fields(line = at.line))]
    pub async fn hover(&self, root: &Root, at: &Place, text: Option<&str>) -> Result<Option<HoverCard>, Error> {
        let question = self.question(root, &at.path, text, "a hover", "hoverProvider", "textDocument/hover")?;
        let mut answer = self.ask_at(question, at, |_, _| json!({})).await?;
        Ok(answer.read::<Hover>()?.and_then(|hover| convert::hover(&hover.contents)))
    }

    /// The path of a place outside the repository is absolute. Its document can go back into the other queries.
    #[tracing::instrument(skip_all, fields(line = at.line))]
    pub async fn definition(&self, root: &Root, at: &Place, text: Option<&str>) -> Result<Vec<Place>, Error> {
        let question =
            self.question(root, &at.path, text, "a definition", "definitionProvider", "textDocument/definition")?;
        let mut answer = self.ask_at(question, at, |_, _| json!({})).await?;
        let found = match answer.read::<GotoDefinitionResponse>()? {
            None => Vec::new(),
            Some(GotoDefinitionResponse::Scalar(location)) => vec![location],
            Some(GotoDefinitionResponse::Array(locations)) => locations,
            Some(GotoDefinitionResponse::Link(links)) => links
                .into_iter()
                .map(|link| Location { uri: link.target_uri, range: link.target_selection_range })
                .collect(),
        };
        places(&answer, found).await
    }

    /// Also the declaration. Sorted by file and by line.
    #[tracing::instrument(skip_all, fields(line = at.line))]
    pub async fn references(&self, root: &Root, at: &Place, text: Option<&str>) -> Result<Vec<Place>, Error> {
        let mut question =
            self.question(root, &at.path, text, "references", "referencesProvider", "textDocument/references")?;
        question.limit = self.0.timing.slow;
        let more = |_: &Caps, _: &str| json!({"context": {"includeDeclaration": true}});
        let mut answer = self.ask_at(question, at, more).await?;
        let found = answer.read::<Vec<Location>>()?.unwrap_or_default();
        let mut places = places(&answer, found).await?;
        places.sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
        Ok(places)
    }

    /// The items that match the word before the cursor, the best first. `insert` replaces that word up to the cursor.
    #[tracing::instrument(skip_all, fields(line = at.line))]
    pub async fn complete(&self, root: &Root, at: &Place, text: &str) -> Result<Vec<Completion>, Error> {
        let question =
            self.question(root, &at.path, Some(text), "a completion", "completionProvider", "textDocument/completion")?;
        let more = |caps: &Caps, before: &str| json!({"context": caps.completion_context(before)});
        let mut answer = self.ask_at(question, at, more).await?;
        let items = match answer.read::<CompletionResponse>()? {
            None => Vec::new(),
            Some(CompletionResponse::Array(items)) => items,
            Some(CompletionResponse::List(list)) => list.items,
        };
        let found = convert::completions(&items, &answer.text, (at.line, at.column), answer.encoding);
        let chosen = found.iter().map(|(index, completion)| (completion.clone(), items[*index].clone())).collect();
        *answer.session.completions() = chosen;
        Ok(found.into_iter().map(|(_, completion)| completion).collect())
    }

    /// The other edits of an item of the last [`Servers::complete`], for example its import.
    #[tracing::instrument(skip_all)]
    pub async fn completion_edits(&self, root: &Root, path: &str, chosen: &Completion) -> Result<Vec<TextEdit>, Error> {
        let kind = main_kind(path)?;
        let session = self.0.session(root, &root.folder_of(path), kind)?;
        let item = session.completions().iter().find(|(shown, _)| shown == chosen).map(|(_, item)| item.clone());
        let (Some(mut item), Some(caps), Some(text)) = (item, session.caps(), session.text(path)) else {
            return Ok(Vec::new());
        };
        if item.additional_text_edits.is_none() && caps.resolves("completionProvider") {
            let params = serde_json::to_value(&item).context("The completion item is broken.")?;
            let value = self.wait(&session, "a completion", "completionItem/resolve", params).await?;
            item = serde_json::from_value(value).context("The completion item is broken.")?;
        }
        let lines = Lines::new(&text);
        let edits = item.additional_text_edits.unwrap_or_default();
        Ok(edits
            .iter()
            .map(|edit| convert::text_edit(path, &lines, caps.encoding, edit.range, &edit.new_text))
            .collect())
    }

    /// The fixes of all the servers for one problem that an event brought, the preferred ones first.
    #[tracing::instrument(skip_all, fields(line = problem.place.line))]
    pub async fn fixes(&self, root: &Root, problem: &Problem, text: Option<&str>) -> Result<Vec<Fix>, Error> {
        let path = &problem.place.path;
        let main = main_kind(path)?;
        let mut fixes = Vec::new();
        let mut result = Ok(());
        for kind in main.language().kinds() {
            match self.fixes_of(root, *kind, problem, text).await {
                Ok(found) => fixes.extend(found),
                Err(error) if *kind == main => result = Err(error),
                Err(_) => {}
            }
        }
        if fixes.is_empty() {
            result?;
        }
        fixes.sort_by_key(|(preferred, _)| !preferred);
        Ok(fixes.into_iter().map(|(_, fix)| fix).take(MAX_FIXES).collect())
    }

    async fn fixes_of(
        &self,
        root: &Root,
        kind: Kind,
        problem: &Problem,
        text: Option<&str>,
    ) -> Result<Vec<(bool, Fix)>, Error> {
        let path = &problem.place.path;
        let mut question = self.question(root, path, text, "fixes", "codeActionProvider", "textDocument/codeAction")?;
        question.kind = kind;
        // gopls has no quick fix for an unused import, only the action that sorts the imports.
        let wanted = match kind {
            Kind::Go if problem.source.contains("UnusedImport") => "source.organizeImports",
            _ => "quickfix",
        };
        let mut answer = self
            .ask(question, |session, caps, lines| {
                let raw = session.raw();
                let mine = raw.get(path).into_iter().flatten().filter(|diagnostic| {
                    let shown = convert::problem(root, path, lines, caps.encoding, diagnostic);
                    (shown.place.line, shown.place.column) == (problem.place.line, problem.place.column)
                        && shown.text == problem.text
                });
                let start = lines.window_to_server((problem.place.line, problem.place.column), caps.encoding);
                let end = lines.window_to_server((problem.end_line, problem.end_column), caps.encoding);
                let context = json!({"diagnostics": mine.collect::<Vec<_>>(), "only": [wanted], "triggerKind": 1});
                json!({"range": {"start": start, "end": end}, "context": context})
            })
            .await?;
        let actions = answer.read::<Vec<CodeActionOrCommand>>()?.unwrap_or_default();
        let actions = actions.into_iter().filter_map(|action| match action {
            CodeActionOrCommand::CodeAction(action) if is_fix(&action, wanted) => Some(action),
            _ => None,
        });
        let mut fixes = Vec::new();
        for action in actions.take(MAX_FIXES) {
            let preferred = action.is_preferred == Some(true);
            if let Some(fix) = self.fix(&answer, action).await {
                fixes.push((preferred, fix));
            }
        }
        Ok(fixes)
    }

    /// `None` if the action has no edit that the app can show, for example a command of the server.
    async fn fix(&self, answer: &Answered, mut action: CodeAction) -> Option<Fix> {
        let session = &answer.session;
        if action.edit.is_none() && action.data.is_some() && session.caps()?.resolves("codeActionProvider") {
            let params = serde_json::to_value(&action).ok()?;
            let resolved = self.wait(session, "fixes", "codeAction/resolve", params).await.ok()?;
            action = serde_json::from_value(resolved).ok()?;
        }
        let edits = workspace_edits(session, answer.encoding, &action.edit?).await.ok()?;
        (!edits.is_empty()).then_some(Fix { title: action.title, edits })
    }

    /// The edits of a rename in the whole repository. Nothing is written.
    #[tracing::instrument(skip_all, fields(line = at.line))]
    pub async fn rename(
        &self,
        root: &Root,
        at: &Place,
        name: &str,
        text: Option<&str>,
    ) -> Result<Vec<TextEdit>, Error> {
        let declared = self.declared(root, at, text).await;
        let (at, text) = declared.as_ref().map_or((at, text), |place| (place, None));
        let mut question = self.question(root, &at.path, text, "a rename", "renameProvider", "textDocument/rename")?;
        question.limit = self.0.timing.slow;
        let mut answer = self.ask_at(question, at, |_, _| json!({"newName": name})).await?;
        let Some(edit) = answer.read::<WorkspaceEdit>()? else { return Ok(Vec::new()) };
        workspace_edits(&answer.session, answer.encoding, &edit).await
    }

    /// TypeScript renames an imported name with an alias, so its rename must start in the file that declares the name.
    async fn declared(&self, root: &Root, at: &Place, text: Option<&str>) -> Option<Place> {
        if main_kind(&at.path).ok()? != Kind::TypeScript {
            return None;
        }
        let mut found = self.definition(root, at, text).await.ok()?;
        let place =
            found.pop().filter(|place| found.is_empty() && place.path != at.path && !place.path.starts_with('/'))?;
        let here = self.text(root, &at.path, text).await.ok()?;
        let there = self.text(root, &place.path, None).await.ok()?;
        let (here, there) =
            (convert::word_at(&here, (at.line, at.column)), convert::word_at(&there, (place.line, place.column)));
        (here == there).then_some(place)
    }

    /// The text after the format of the server, or `None` if no server of the language formats.
    #[tracing::instrument(skip_all)]
    pub async fn format(&self, root: &Root, path: &str, text: &str) -> Result<Option<String>, Error> {
        let (tab, spaces) = indent(text);
        for kind in main_kind(path)?.language().kinds().iter().rev() {
            let mut question = self.question(
                root,
                path,
                Some(text),
                "a format",
                "documentFormattingProvider",
                "textDocument/formatting",
            )?;
            question.kind = *kind;
            let options = json!({"options": {"tabSize": tab, "insertSpaces": spaces, "trimTrailingWhitespace": true}});
            let mut answer = match self.ask(question, |_, _, _| options.clone()).await {
                Ok(answer) => answer,
                Err(Error::Unsupported { .. } | Error::Missing(_)) => continue,
                Err(error) => return Err(error),
            };
            let found = answer.read::<Vec<lsp_types::TextEdit>>()?.unwrap_or_default();
            let lines = Lines::new(text);
            let edits: Vec<_> = found
                .iter()
                .map(|edit| convert::text_edit(path, &lines, answer.encoding, edit.range, &edit.new_text))
                .collect();
            return Ok(Some(edits::apply(text, &edits)?));
        }
        Ok(None)
    }

    /// The symbols of the repository in one language. TypeScript only knows the projects of the open documents.
    #[tracing::instrument(skip_all)]
    pub async fn symbols(&self, root: &Root, language: Language, query: &str) -> Result<Vec<Symbol>, Error> {
        let kind = language.kinds()[0];
        let session = self.0.session(root, root.path(), kind)?;
        let work = async {
            let caps = session.ready().await?;
            if !caps.supports("workspaceSymbolProvider") {
                return Err(Error::Unsupported { server: kind, what: "symbols" });
            }
            session.touch();
            self.wait(&session, "symbols", "workspace/symbol", json!({"query": query})).await
        };
        let value = self.limited(&session, "symbols", self.0.timing.slow, work).await?;
        let encoding = session.caps().map_or(Encoding::Utf16, |caps| caps.encoding);
        let mut answer = Answered { session, encoding, text: "".into(), value };
        let found: Vec<(String, String, Location)> = match answer.read::<WorkspaceSymbolResponse>()? {
            None => Vec::new(),
            Some(WorkspaceSymbolResponse::Flat(symbols)) => symbols
                .into_iter()
                .map(|symbol| (symbol.name, symbol.container_name.unwrap_or_default(), symbol.location))
                .collect(),
            Some(WorkspaceSymbolResponse::Nested(symbols)) => symbols
                .into_iter()
                .map(|symbol| {
                    let location = match symbol.location {
                        OneOf::Left(location) => location,
                        OneOf::Right(file) => Location { uri: file.uri, range: Range::default() },
                    };
                    (symbol.name, symbol.container_name.unwrap_or_default(), location)
                })
                .collect(),
        };
        let inside =
            |location: &Location| root.name_of_uri(location.uri.as_str()).is_some_and(|path| !path.starts_with('/'));
        let found: Vec<_> = found.into_iter().filter(|(_, _, place)| inside(place)).take(MAX_SYMBOLS).collect();
        let (names, locations): (Vec<_>, Vec<_>) =
            found.into_iter().map(|(name, container, location)| ((name, container), location)).unzip();
        let places = all_places(&answer, locations).await?;
        Ok(names.into_iter().zip(places).map(|((name, container), place)| Symbol { name, container, place }).collect())
    }

    fn question<'a>(
        &self,
        root: &'a Root,
        path: &'a str,
        text: Option<&'a str>,
        what: &'static str,
        provider: &'static str,
        method: &'static str,
    ) -> Result<Question<'a>, Error> {
        let kind = main_kind(path)?;
        Ok(Question { root, kind, path, text, what, provider, method, limit: self.0.timing.quick })
    }

    /// A question about a position. `more` gets the text of the line before the position.
    async fn ask_at(
        &self,
        question: Question<'_>,
        at: &Place,
        more: impl Fn(&Caps, &str) -> Value,
    ) -> Result<Answered, Error> {
        self.ask(question, |_, caps, lines| {
            let place = (at.line, at.column);
            let line = lines.line(at.line.saturating_sub(1) as usize);
            let before = line.get(..lines.offset(place) - lines.offset((at.line, 1))).unwrap_or(line);
            let mut params = more(caps, before);
            params["position"] = json!(lines.window_to_server(place, caps.encoding));
            params
        })
        .await
    }

    async fn ask(
        &self,
        question: Question<'_>,
        params: impl FnOnce(&Session, &Caps, &Lines<'_>) -> Value,
    ) -> Result<Answered, Error> {
        let Question { root, kind, path, what, .. } = question;
        let session = self.0.session(root, &root.folder_of(path), kind)?;
        let work = async {
            let caps = session.ready().await?;
            if !caps.supports(question.provider) {
                return Err(Error::Unsupported { server: kind, what });
            }
            let text = self.text(root, path, question.text).await?;
            let mut params = params(&session, caps, &Lines::new(&text));
            params["textDocument"] = json!({"uri": root.uri(path)});
            let value =
                self.retry(&session, || session.ask(path, text.clone(), question.method, params.clone())).await?;
            Ok((caps.encoding, text, value))
        };
        let (encoding, text, value) = self.limited(&session, what, question.limit, work).await?;
        Ok(Answered { session, encoding, text, value })
    }

    async fn text(&self, root: &Root, path: &str, given: Option<&str>) -> Result<Arc<str>, Error> {
        let known = self.0.document(root, path);
        match (given, known) {
            (Some(given), Some(known)) => {
                if *known == *given {
                    return Ok(known);
                }
                let text: Arc<str> = given.into();
                self.0.keep(root, path, text.clone());
                Ok(text)
            }
            (Some(given), None) => Ok(given.into()),
            (None, Some(known)) => Ok(known),
            (None, None) => Ok(read(&root.absolute(path)).await?.into()),
        }
    }

    async fn wait(
        &self,
        session: &Arc<Session>,
        what: &'static str,
        method: &str,
        params: Value,
    ) -> Result<Value, Error> {
        let work = self.retry(session, || session.rpc.request(method, params.clone()));
        self.limited(session, what, self.0.timing.slow, work).await
    }

    async fn limited<T>(
        &self,
        session: &Session,
        what: &'static str,
        limit: Duration,
        work: impl Future<Output = Result<T, Error>>,
    ) -> Result<T, Error> {
        match tokio::time::timeout(limit, work).await {
            Ok(result) => result,
            Err(_) if session.is_ready() => Err(Error::TimedOut { server: session.kind, what }),
            Err(_) => Err(Error::NotReady(session.kind)),
        }
    }

    /// Asks again if the server drops the question because the document changed.
    async fn retry(&self, session: &Session, send: impl Fn() -> super::rpc::Pending) -> Result<Value, Error> {
        let mut pause = Duration::from_millis(20);
        loop {
            match send().wait().await {
                Ok(value) => return Ok(value),
                Err(Some(failure)) if failure.is_temporary() => {}
                Err(Some(failure)) => {
                    return Err(Error::Refused { server: session.kind, reason: failure.message });
                }
                Err(None) => return Err(session.down("It can start again at the next question.")),
            }
            tokio::time::sleep(pause).await;
            pause = (pause * 2).min(Duration::from_secs(1));
        }
    }
}

fn main_kind(path: &str) -> Result<Kind, Error> {
    Language::of(path).map(|language| language.kinds()[0]).ok_or_else(|| Error::NoLanguage(path.to_owned()))
}

fn is_fix(action: &CodeAction, wanted: &str) -> bool {
    let kind = action.kind.as_ref().map_or(wanted, |kind| kind.as_str());
    let inside = kind.strip_prefix(wanted).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
    action.disabled.is_none() && inside
}

async fn read(path: &Path) -> anyhow::Result<String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let meta =
        tokio::fs::metadata(path).await.with_context(|| format!("`{name}` is not on the disk. Save it first."))?;
    if meta.len() > MAX_DOCUMENT_BYTES {
        return Err(anyhow!("`{name}` is too large for a language server ({} MB).", meta.len() / 1024 / 1024));
    }
    tokio::fs::read_to_string(path).await.with_context(|| format!("`{name}` is not a text file."))
}

async fn places(answer: &Answered, mut locations: Vec<Location>) -> Result<Vec<Place>, Error> {
    let mut seen = std::collections::HashSet::new();
    locations.retain(|place| {
        seen.insert((place.uri.as_str().to_owned(), place.range.start.line, place.range.start.character))
    });
    locations.truncate(MAX_PLACES);
    all_places(answer, locations).await
}

/// One place for each location that is a file, in the same order.
async fn all_places(answer: &Answered, locations: Vec<Location>) -> Result<Vec<Place>, Error> {
    let root = &answer.session.root;
    let named: Vec<_> =
        locations.into_iter().filter_map(|place| Some((root.name_of_uri(place.uri.as_str())?, place.range))).collect();
    let texts = texts(&answer.session, named.iter().map(|(path, _)| path.clone())).await;
    let lines: HashMap<_, _> = texts.iter().map(|(path, text)| (path.as_str(), Lines::new(text))).collect();
    let place = |(path, range): &(String, Range)| {
        let lines = lines.get(path.as_str())?;
        Some(convert::place(root, path, lines, answer.encoding, range.start))
    };
    Ok(named.iter().filter_map(place).collect())
}

/// The text of each file as the server sees it. A file that nobody can read has no text.
async fn texts(session: &Session, paths: impl Iterator<Item = String>) -> HashMap<String, Arc<str>> {
    let mut texts: HashMap<String, Arc<str>> = HashMap::new();
    let mut missing = Vec::new();
    for path in paths {
        if texts.contains_key(&path) {
            continue;
        }
        let text = session.text(&path);
        if text.is_none() {
            missing.push((session.root.absolute(&path), path.clone()));
        }
        texts.insert(path, text.unwrap_or_default());
    }
    let read =
        move || missing.into_iter().map(|(file, path)| (path, std::fs::read_to_string(file).unwrap_or_default()));
    if let Ok(found) = tokio::task::spawn_blocking(move || read().collect::<Vec<_>>()).await {
        texts.extend(found.into_iter().map(|(path, text)| (path, text.into())));
    }
    texts
}

async fn workspace_edits(session: &Session, encoding: Encoding, edit: &WorkspaceEdit) -> Result<Vec<TextEdit>, Error> {
    let files = convert::edited_files(&session.root, edit);
    let texts = texts(session, files.into_iter()).await;
    convert::edits(&session.root, encoding, edit, |path| texts.get(path).map(|text| &**text))
        .map_err(|reason| Error::Refused { server: session.kind, reason })
}

/// The width of a level and whether it uses spaces.
fn indent(text: &str) -> (usize, bool) {
    for line in text.lines() {
        let spaces = line.len() - line.trim_start_matches(' ').len();
        if line.starts_with('\t') {
            return (4, false);
        }
        if spaces >= 2 && !line.trim().is_empty() && !line.trim_start().starts_with('*') {
            return (spaces.min(8), true);
        }
    }
    (4, true)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn finds_the_indent_of_a_text() {
        assert_eq!(indent("a {\n  b\n}"), (2, true));
        assert_eq!(indent("/**\n * doc\n */\nfunc {\n\tb\n}"), (4, false));
        assert_eq!(indent("def a():\n    pass"), (4, true));
        assert_eq!(indent("flat"), (4, true));
    }

    #[test]
    fn a_fix_is_a_quick_fix_that_is_not_disabled() {
        let action = |value: Value| serde_json::from_value::<CodeAction>(value).unwrap();
        assert!(is_fix(&action(json!({"title": "a"})), "quickfix"));
        assert!(is_fix(&action(json!({"title": "a", "kind": "quickfix.ruff"})), "quickfix"));
        assert!(!is_fix(&action(json!({"title": "a", "kind": "refactor.extract"})), "quickfix"));
        assert!(!is_fix(&action(json!({"title": "a", "kind": "quickfix", "disabled": {"reason": "no"}})), "quickfix"));
        assert!(!is_fix(&action(json!({"title": "a", "kind": "quickfixes"})), "quickfix"));
        assert!(is_fix(&action(json!({"title": "a", "kind": "source.organizeImports"})), "source.organizeImports"));
    }
}
