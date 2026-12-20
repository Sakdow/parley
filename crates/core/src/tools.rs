//! The MCP tools that the app gives to Claude. Claude fills the screens with these structured calls,
//! so the engine never guesses something from a text.

use crate::*;
use serde::Deserialize;
use serde_json::{Value, json};

/// The name of the MCP server. Claude Code shows the tools as `mcp__app__<tool>`.
pub const SERVER: &str = "app";

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", tag = "tool", content = "input")]
pub enum AppTool {
    OpenInFace(OpenInFace),
    ProposeRule(ProposeRule),
    AnswerObjective(AnswerObjective),
    AddReviewMessage(AddReviewMessage),
    ReadReview(ReadReview),
    AskDecision(AskDecision),
    ReportTurn(ReportTurn),
    ClassifyError(ClassifyError),
    ProposeFix(ProposeFix),
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct OpenInFace {
    pub path: String,
    #[serde(default)]
    pub line: Option<u32>,
    #[serde(default)]
    pub until: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProposeRule {
    pub folder: String,
    pub name: String,
    pub text: String,
    pub reason: String,
    /// The number of files in the folder. The engine counts them.
    #[serde(skip)]
    pub covers: u32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AnswerObjective {
    pub verdict: Truth,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AddReviewMessage {
    pub path: String,
    pub line: u32,
    /// `old` for a line that the pull request removes.
    #[serde(default = "new_side")]
    pub side: DiffSide,
    pub line_text: String,
    pub kind: MessageKind,
    pub title: String,
    pub text: String,
    pub proof: ProofInput,
    #[serde(default)]
    pub aside: bool,
}

fn new_side() -> DiffSide {
    DiffSide::New
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProofInput {
    #[serde(default)]
    pub repo: Option<String>,
    pub path: String,
    pub line: u32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ReadReview {
    #[serde(default)]
    pub pull: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AskDecision {
    pub question: String,
    #[serde(default)]
    pub choices: Vec<Choice>,
    #[serde(default)]
    pub many: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ReportTurn {
    pub items: Vec<ReportInput>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProposeFix {
    pub cause: String,
    pub change: String,
    pub diff: String,
    #[serde(default)]
    pub test: String,
    pub sure: Sure,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ClassifyError {
    pub app: bool,
    pub label: String,
    pub cause: String,
    #[serde(default)]
    pub advice: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ReportInput {
    pub kind: ReportKind,
    pub title: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub ask: Option<String>,
    #[serde(default)]
    pub files: Vec<String>,
}

impl AppTool {
    pub fn parse(name: &str, input: Value) -> Result<Self, String> {
        serde_json::from_value(json!({ "tool": name, "input": input })).map_err(|e| format!("{name}: {e}"))
    }
}

/// The tools that a thread can call. A tool that does not apply only fills the context.
pub fn list(thread: &Thread) -> Vec<Value> {
    let mut tools = vec![open_in_face(), ask_decision()];
    if thread.is_review() {
        tools.extend([answer_objective(), add_review_message(), read_review()]);
        return tools;
    }
    if thread.kind == ThreadKind::Maintain {
        tools.extend([classify_error(), propose_fix()]);
        return tools;
    }
    tools.extend([propose_rule(), report_turn()]);
    if thread.pulls().next().is_some() {
        tools.push(read_review());
    }
    tools
}

/// The name and the description of all the tools, for the settings.
pub fn descriptions() -> Vec<(String, String)> {
    let all = [
        open_in_face(),
        ask_decision(),
        propose_rule(),
        report_turn(),
        answer_objective(),
        add_review_message(),
        read_review(),
        classify_error(),
        propose_fix(),
    ];
    let field = |tool: &Value, name: &str| tool[name].as_str().unwrap_or_default().to_string();
    all.iter().map(|tool| (field(tool, "name"), field(tool, "description"))).collect()
}

fn tool(name: &str, description: &str, required: &[&str], properties: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
    })
}

fn text(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn number(description: &str) -> Value {
    json!({ "type": "integer", "description": description })
}

fn one_of(values: &[&str], description: &str) -> Value {
    json!({ "type": "string", "enum": values, "description": description })
}

fn open_in_face() -> Value {
    tool(
        "open_in_face",
        "Shows a file to the user, beside the conversation, at the right line. Call it when you talk about a precise place in the code.",
        &["path"],
        json!({ "path": text("Absolute path of the file."), "line": number("First line to show."), "until": number("Last line to show.") }),
    )
}

fn ask_decision() -> Value {
    tool(
        "ask_decision",
        "Asks the user a question that blocks you, and waits for the answer. Use it only if you cannot decide alone.",
        &["question"],
        json!({
            "question": text("One short question."),
            "many": { "type": "boolean", "description": "The user can pick more than one choice." },
            "choices": { "type": "array", "items": { "type": "object", "required": ["label", "detail"], "properties": {
                "label": text("1 to 5 words."), "detail": text("What this choice does. One sentence.") } } },
        }),
    )
}

fn propose_rule() -> Value {
    tool(
        "propose_rule",
        "Proposes a rule that you will read each time you touch a file of a folder. Call it when the user asks you to remember something about a zone of the code. The user reads the rule and saves it.",
        &["folder", "name", "text", "reason"],
        json!({
            "folder": text("Absolute path of the folder that the rule covers."),
            "name": text("Name of the file, in kebab case, without extension."),
            "text": text("The rule, in Markdown, without front matter. Short sentences. One instruction for each line."),
            "reason": text("Why this rule is useful. One sentence."),
        }),
    )
}

fn report_turn() -> Value {
    tool(
        "report_turn",
        "Fills the report that the user reads at the end of a turn. Call it one time, at the end of a turn that changes files. Give at most three items.",
        &["items"],
        json!({ "items": { "type": "array", "maxItems": 3, "items": { "type": "object", "required": ["kind", "title"], "properties": {
            "kind": one_of(&["done", "not_done", "unasked"], "done: the request is complete. not_done: a part is missing, for example tests that you did not run. unasked: you added something that the user did not ask for."),
            "title": text("A short sentence in the language of the user."),
            "detail": text("The reason or the size. One short sentence."),
            "ask": text("For not_done: the message that the user can send to you to do it."),
            "files": { "type": "array", "items": { "type": "string" }, "description": "Paths of the files of this item." },
        } } } }),
    )
}

fn classify_error() -> Value {
    tool(
        "classify_error",
        "Says whether the error that you study comes from the code of the app. Call it one time, before `propose_fix`.",
        &["app", "label", "cause"],
        json!({
            "app": { "type": "boolean", "description": "true: the code of the app is wrong. false: the cause is outside the app, for example a folder that moved, the network, a value that the user wrote or a program that is missing." },
            "label": text("Two or three words that name the cause, in the language of the user, for example « Dossier déplacé » or « Réseau »."),
            "cause": text("What caused the error. At most two sentences, in the language of the user."),
            "advice": text("What the user can do now. One sentence, in the language of the user. Empty if nothing."),
        }),
    )
}

fn propose_fix() -> Value {
    tool(
        "propose_fix",
        "Proposes the correction of the error that you study. The user reads it and accepts it or not. Call it one time, when you read the code that fails. If you find no cause, do not call it.",
        &["cause", "change", "diff", "sure"],
        json!({
            "cause": text("Why the error occurs. At most two sentences, in the language of the user."),
            "change": text("What the correction does. One sentence, in the language of the user."),
            "diff": text("The correction as a unified diff, with paths relative to the source folder."),
            "test": text("The test that fails before the correction. Its name and what it does."),
            "sure": one_of(&["proven", "likely", "guess"], "proven: you read the code that fails and nothing else can cause it. likely: the code agrees with the report. guess: something is missing."),
        }),
    )
}

fn answer_objective() -> Value {
    tool(
        "answer_objective",
        "Gives the answer to the objective of this review. Call it before you write the messages.",
        &["verdict", "text"],
        json!({
            "verdict": one_of(&["yes", "no", "unproven"], "yes: the sentence is true. no: it is false. unproven: you cannot prove it."),
            "text": text("The answer in one or two sentences, in the language of the messages."),
        }),
    )
}

fn add_review_message() -> Value {
    tool(
        "add_review_message",
        "Writes a draft message on a line of the pull request. The user reads it, changes it and sends it. Nothing goes to the forge now.",
        &["path", "line", "line_text", "kind", "title", "text", "proof"],
        json!({
            "path": text("Path of the file, relative to the repository."),
            "line": number("Line number in the version given by `side`."),
            "side": one_of(&["new", "old"], "old only for a line that the pull request removes."),
            "line_text": text("The exact text of this line."),
            "kind": one_of(&["blocking", "issue", "question", "suggestion", "nitpick"], "Type of the message."),
            "title": text("At most 8 words. Only the user sees it."),
            "text": text("The message, without a label. At most three short sentences."),
            "proof": { "type": "object", "required": ["path", "line", "text"], "description": "The line of code that proves the message.", "properties": {
                "repo": text("Name of the repository, if it is another one."), "path": text("Path of the file."), "line": number("Line number."), "text": text("The exact text of the line.") } },
            "aside": { "type": "boolean", "description": "true if the message has no relation with the objective." },
        }),
    )
}

fn read_review() -> Value {
    tool(
        "read_review",
        "Reads the review that is joined to this conversation: the objectives, the answers and the messages with their state.",
        &[],
        json!({ "pull": number("Number of the pull request, if there is more than one.") }),
    )
}

impl Draft<'_> {
    pub(crate) fn tool(&mut self, id: &ThreadId, call: RequestId, tool: AppTool) -> Result<(), Refusal> {
        let thread = self.thread(id)?;
        let reply = match self.use_tool(&thread, &call, tool) {
            Ok(Some(reply)) => reply,
            Ok(None) => return Ok(()),
            Err(refusal) => ToolReply::Error(refusal.detail),
        };
        self.run(Effect::AnswerTool { call, reply });
        Ok(())
    }

    /// `None` if the answer comes later.
    fn use_tool(&mut self, thread: &Thread, call: &RequestId, tool: AppTool) -> Result<Option<ToolReply>, Refusal> {
        let invalid = |detail: &str| Refusal::new(RefusalCode::Invalid, detail);
        let done = |text: &str| Ok(Some(ToolReply::Text(text.into())));
        match tool {
            AppTool::OpenInFace(input) => {
                let (repo, path) = self
                    .locate(&input.path)
                    .ok_or_else(|| invalid("this path is not in a repository of the workspace"))?;
                let target = ShowTarget::File { repo, path, line: input.line.unwrap_or(1), until: input.until };
                self.run(Effect::Show { thread: thread.id.clone(), target });
                done("The file is open.")
            }
            AppTool::ProposeRule(input) => {
                let (repo, folder) = self
                    .locate(&input.folder)
                    .ok_or_else(|| invalid("this folder is not in a repository of the workspace"))?;
                let name: String = input
                    .name
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
                    .collect();
                let name = name.trim_matches('-');
                if name.is_empty() || input.text.trim().is_empty() {
                    return Err(invalid("give a name and a text"));
                }
                let front = if folder.is_empty() {
                    String::new()
                } else {
                    format!("---\npaths:\n  - \"{folder}/**\"\n---\n\n")
                };
                let rule = ProposedRule {
                    repo,
                    folder,
                    path: format!(".claude/rules/{name}.md"),
                    text: format!("{front}{}\n", input.text.trim()),
                    reason: input.reason,
                    covers: input.covers,
                };
                let turn = self.running_turn(&thread.id).map(|t| t.id);
                self.ask(thread.workspace.clone(), Some(thread.id.clone()), turn, DecisionKind::Rule(rule));
                done("The user reads the rule. Continue. Do not write the file yourself.")
            }
            AppTool::AnswerObjective(input) => {
                let mut objective = self.running_objective(thread)?;
                objective.answer = Some(ObjectiveAnswer { verdict: input.verdict, text: input.text });
                self.put(Change::Objective(objective));
                done("Saved. Now write the messages, if there are any.")
            }
            AppTool::AddReviewMessage(input) => {
                if input.proof.text.trim().is_empty() || input.proof.path.trim().is_empty() {
                    return Err(invalid("a message needs a proof: the line of code that shows it"));
                }
                let ThreadKind::Review { pull } = &thread.kind else {
                    return Err(invalid("this conversation is not a review"));
                };
                let anchor = Anchor { path: input.path, side: input.side, line: input.line, text: input.line_text };
                let same = self.all_messages(pull).into_iter().any(|m| m.anchor == anchor && m.text == input.text);
                if same {
                    return done("This message exists already.");
                }
                let proof = input.proof;
                self.put(Change::Message(ReviewMessage {
                    id: self.id(),
                    pull: pull.clone(),
                    objective: self.running_objective(thread).ok().map(|o| o.id),
                    anchor,
                    kind: input.kind,
                    title: input.title,
                    original: Some(input.text.clone()),
                    text: input.text,
                    proof: Some(Proof { repo: proof.repo, path: proof.path, line: proof.line, text: proof.text }),
                    aside: input.aside,
                    state: MessageState::Draft,
                    at: self.now,
                }));
                done("Draft saved.")
            }
            AppTool::ReadReview(input) => {
                let pull = match &thread.kind {
                    ThreadKind::Review { pull } => Some(pull.clone()),
                    ThreadKind::Work | ThreadKind::Maintain => thread
                        .pulls()
                        .find(|id| input.pull.is_none_or(|n| self.state.pulls.get(*id).is_some_and(|p| p.number == n)))
                        .cloned(),
                };
                pull.map(|p| Some(ToolReply::Review(p)))
                    .ok_or_else(|| invalid("no review is joined to this conversation"))
            }
            AppTool::AskDecision(input) => {
                let turn = self.running_turn(&thread.id).map(|t| t.id);
                self.put(Change::Decision(Decision {
                    id: call.as_str().into(),
                    workspace: thread.workspace.clone(),
                    thread: Some(thread.id.clone()),
                    turn,
                    kind: DecisionKind::Question { text: input.question, choices: input.choices, many: input.many },
                    created_at: self.now,
                    answer: None,
                    answered_at: None,
                    expired: false,
                }));
                self.run(Effect::Notify { decision: call.as_str().into() });
                self.settle_status(&thread.id)?;
                Ok(None)
            }
            AppTool::ClassifyError(input) => {
                let Some(Origin::Fault { fault }) = self.running_turn(&thread.id).map(|t| t.origin) else {
                    return Err(invalid("no error is under study"));
                };
                if input.label.trim().is_empty() || input.cause.trim().is_empty() {
                    return Err(invalid("give a label and a cause"));
                }
                let fault = self.fault(&fault)?;
                if fault.verdict.as_ref().is_some_and(|verdict| verdict.by_user) {
                    return done("The user already said it. Keep the verdict of the user.");
                }
                let app = input.app;
                let verdict = FaultVerdict {
                    app,
                    label: input.label,
                    cause: input.cause,
                    advice: input.advice,
                    by_user: false,
                    at: self.now,
                };
                self.put(Change::Fault(Fault { verdict: Some(verdict), ..fault }));
                if app { done("Saved. Now find the correction.") } else { done("Saved. Do not call `propose_fix`.") }
            }
            AppTool::ProposeFix(input) => {
                let Some(Origin::Fault { fault }) = self.running_turn(&thread.id).map(|t| t.origin) else {
                    return Err(invalid("no error is under study"));
                };
                if input.cause.trim().is_empty() || input.diff.trim().is_empty() {
                    return Err(invalid("give a cause and a diff"));
                }
                let cure = Cure {
                    cause: input.cause,
                    change: input.change,
                    diff: input.diff,
                    test: input.test,
                    sure: input.sure,
                };
                let fault = self.fault(&fault)?;
                let verdict = fault.verdict.clone().or_else(|| {
                    let cause = cure.cause.clone();
                    Some(FaultVerdict {
                        app: true,
                        label: String::new(),
                        cause,
                        advice: String::new(),
                        by_user: false,
                        at: self.now,
                    })
                });
                self.put(Change::Fault(Fault { cure: Some(cure), verdict, ..fault }));
                done("Saved. The user decides. Do not change the files.")
            }
            AppTool::ReportTurn(input) => {
                let turn = self.running_turn(&thread.id).ok_or_else(|| invalid("no turn runs"))?;
                let report = input
                    .items
                    .into_iter()
                    .take(3)
                    .map(|item| ReportItem {
                        kind: item.kind,
                        title: item.title,
                        detail: item.detail,
                        ask: item.ask,
                        files: item.files,
                        found: false,
                        settled: false,
                    })
                    .collect();
                self.put(Change::Turn(Turn { report, ..turn }));
                done("The user sees the report.")
            }
        }
    }

    fn running_objective(&self, thread: &Thread) -> Result<Objective, Refusal> {
        match self.running_turn(&thread.id).map(|t| t.origin) {
            Some(Origin::Objective { objective }) => self.objective(&objective),
            _ => Err(Refusal::new(RefusalCode::Invalid, "no objective runs")),
        }
    }

    /// The repository that holds an absolute path, and the path in it.
    fn locate(&self, path: &str) -> Option<(RepoId, String)> {
        let path = std::path::Path::new(path);
        let in_worktree = self.state.threads.values().filter_map(|t| {
            let cwd = t.cwd.as_ref()?;
            let rest = path.strip_prefix(cwd).ok()?;
            let place = t.place_of(self.state.repos.get(t.repos().next()?)?);
            place.worktree()?;
            Some((cwd.as_os_str().len(), place, rest))
        });
        let in_repo = self.state.repos.values().filter_map(|r| {
            let rest = path.strip_prefix(&r.path).ok()?;
            Some((r.path.as_os_str().len(), r.id.clone(), rest))
        });
        in_repo
            .chain(in_worktree)
            .max_by_key(|(length, ..)| *length)
            .map(|(_, repo, rest)| (repo, rest.to_string_lossy().trim_end_matches('/').to_string()))
    }
}
