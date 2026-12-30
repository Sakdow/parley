//! The MCP tools that the app gives to Claude. Claude fills the screens with these structured calls,
//! so the engine never guesses something from a text.

mod schema;
mod steps;
mod team;

use crate::*;
use schema::*;
use serde::Deserialize;
use serde_json::{Value, json};
pub use steps::{FinishStep, RunGiven, StepChoice};
pub use team::{AnswerInput, ReadTeam, Say};

/// The name of the MCP server. Claude Code shows the tools as `mcp__app__<tool>`.
pub const SERVER: &str = "app";

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", tag = "tool", content = "input")]
pub enum AppTool {
    OpenInFace(OpenInFace),
    ProposeRule(ProposeRule),
    AddPoint(AddPoint),
    FinishReview(FinishReview),
    ReadReview(ReadReview),
    ReadTicket(ReadTicket),
    WithdrawPoint(WithdrawPoint),
    UpdatePoint(UpdatePoint),
    AskDecision(AskDecision),
    ReportTurn(ReportTurn),
    FinishStep(FinishStep),
    NameThread(NameThread),
    ClassifyError(ClassifyError),
    ProposeFix(ProposeFix),
    Report(Say),
    Share(Say),
    Ask(Say),
    Answer(AnswerInput),
    HandOff(Say),
    ReadTeam(ReadTeam),
    Finish(Say),
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct NameThread {
    pub title: String,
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
pub struct AddPoint {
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
    pub proven: Proven,
    #[serde(default)]
    pub ran: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FinishReview {
    pub verdict: Verdict,
    pub general: String,
    pub reason: String,
    #[serde(default)]
    pub holds: Vec<String>,
    #[serde(default)]
    pub not_run: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ReadReview {
    #[serde(default)]
    pub pull: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ReadTicket {
    /// Another ticket than the one of the work.
    #[serde(default)]
    pub key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct WithdrawPoint {
    pub point: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct UpdatePoint {
    pub point: String,
    pub text: String,
    #[serde(default)]
    pub kind: Option<MessageKind>,
    #[serde(default)]
    pub title: Option<String>,
    pub reason: String,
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
}

impl AppTool {
    pub fn parse(name: &str, input: Value) -> Result<Self, String> {
        serde_json::from_value(json!({ "tool": name, "input": input })).map_err(|e| format!("{name}: {e}"))
    }
}

/// The tools that a thread can call. A tool that does not apply only fills the context. A copy of a review or of a work
/// only reads its subject.
pub fn list(thread: &Thread) -> Vec<Value> {
    let mut tools = vec![open_in_face(), ask_decision()];
    if thread.is_review() {
        tools.extend([add_point(), finish_review(), read_review(), read_ticket(), withdraw_point(), update_point()]);
        return tools;
    }
    if thread.kind == ThreadKind::Maintain {
        tools.extend([classify_error(), propose_fix()]);
        return tools;
    }
    // The result of a step says what the pull request needs, so a work gives no other report.
    tools.push(propose_rule());
    match thread.work {
        Some(_) => tools.extend([read_ticket(), steps::finish_step()]),
        None => tools.push(report_turn()),
    }
    if thread.work.is_none() && (thread.worked().is_some() || thread.pulls().next().is_some()) {
        tools.push(read_ticket());
    }
    if !thread.named {
        tools.push(name_thread());
    }
    if thread.pulls().next().is_some() {
        tools.push(read_review());
    }
    tools.extend(team::list());
    tools
}

/// The name and the description of all the tools, for the settings.
pub fn descriptions() -> Vec<(String, String)> {
    let all = [
        open_in_face(),
        ask_decision(),
        propose_rule(),
        report_turn(),
        read_ticket(),
        steps::finish_step(),
        name_thread(),
        add_point(),
        finish_review(),
        read_review(),
        withdraw_point(),
        update_point(),
        classify_error(),
        propose_fix(),
    ];
    let all = all.into_iter().chain(team::list());
    let field = |tool: &Value, name: &str| tool[name].as_str().unwrap_or_default().to_string();
    all.map(|tool| (field(&tool, "name"), field(&tool, "description"))).collect()
}

fn review_of(thread: &Thread) -> Result<&PullId, Refusal> {
    match &thread.kind {
        ThreadKind::Review { pull } => Ok(pull),
        _ => Err(Refusal::new(RefusalCode::Invalid, "this conversation is not a review")),
    }
}

impl Draft<'_> {
    pub(crate) fn tool(
        &mut self,
        id: &ThreadId,
        call: RequestId,
        caller: Option<&str>,
        tool: AppTool,
    ) -> Result<(), Refusal> {
        let thread = self.thread(id)?;
        let reply = match self.use_tool(&thread, (&call, caller), tool) {
            Ok(Some(reply)) => reply,
            Ok(None) => return Ok(()),
            Err(refusal) => ToolReply::Error(refusal.detail),
        };
        self.run(Effect::AnswerTool { call, reply });
        Ok(())
    }

    /// `None` if the answer comes later.
    fn use_tool(
        &mut self,
        thread: &Thread,
        (call, caller): (&RequestId, Option<&str>),
        tool: AppTool,
    ) -> Result<Option<ToolReply>, Refusal> {
        let invalid = |detail: &str| Refusal::new(RefusalCode::Invalid, detail);
        let done = |text: &str| Ok(Some(ToolReply::Text(text.into())));
        match tool {
            team @ (AppTool::Report(_)
            | AppTool::Share(_)
            | AppTool::Ask(_)
            | AppTool::Answer(_)
            | AppTool::HandOff(_)
            | AppTool::ReadTeam(_)
            | AppTool::Finish(_)) => self.team_tool(thread, caller, team).map(|text| Some(ToolReply::Text(text))),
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
            AppTool::AddPoint(input) => {
                let proof = input.proof;
                if proof.text.trim().is_empty() || proof.path.trim().is_empty() {
                    return Err(invalid("a point needs a proof: the line of code that shows it"));
                }
                if input.kind == MessageKind::Blocking && proof.proven == Proven::Unconfirmed {
                    return Err(invalid("an unconfirmed point does not block: make it an issue or a question"));
                }
                let ran = matches!(proof.proven, Proven::Reproduced | Proven::Checked);
                if ran && proof.ran.trim().is_empty() {
                    return Err(invalid("say what you ran and what you saw, in `ran`"));
                }
                let pull = review_of(thread)?;
                let on = Some(crate::review::commits(&self.pull(pull)?));
                let anchor = Anchor { path: input.path, side: input.side, line: input.line, text: input.line_text };
                let same = self.all_messages(pull).into_iter().any(|m| m.anchor == anchor && m.text == input.text);
                if same {
                    return done("This point exists already.");
                }
                let ran = if ran { proof.ran.trim().into() } else { String::new() };
                let id: MessageId = self.id();
                let (line, wrote) = (anchor.line, Some(Wrote { kind: input.kind, anchor: anchor.clone() }));
                self.put(Change::Message(ReviewMessage {
                    kept: false,
                    id: id.clone(),
                    pull: pull.clone(),
                    anchor,
                    kind: input.kind,
                    title: input.title,
                    wrote,
                    on,
                    original: Some(input.text.clone()),
                    text: input.text,
                    proof: Some(Proof {
                        repo: proof.repo,
                        path: proof.path,
                        line: proof.line,
                        text: proof.text,
                        proven: proof.proven,
                        ran,
                    }),
                    state: MessageState::Draft,
                    at: self.now,
                }));
                done(&format!("Draft saved on line {line}. Its id is `{}`.", id.as_str()))
            }
            AppTool::FinishReview(input) => {
                let mut pull = self.pull(review_of(thread)?)?;
                if input.general.trim().is_empty() || input.reason.trim().is_empty() {
                    return Err(invalid("give the general comment and the reason"));
                }
                let blocks = self
                    .all_messages(&pull.id)
                    .iter()
                    .any(|m| m.kind == MessageKind::Blocking && m.state.is_editable() && m.state != MessageState::Lost);
                if blocks && input.verdict == Verdict::Approve {
                    return Err(invalid("a point blocks: propose request_changes, or change the kind of the point"));
                }
                let lines = |all: Vec<String>| -> Vec<String> {
                    all.into_iter().map(|line| line.trim().to_string()).filter(|line| !line.is_empty()).collect()
                };
                pull.review.general = input.general.trim().into();
                pull.review.verdict = if pull.mine { Verdict::Comment } else { input.verdict };
                pull.review.conclusion = Some(Conclusion {
                    verdict: input.verdict,
                    reason: input.reason.trim().into(),
                    holds: lines(input.holds),
                    not_run: lines(input.not_run),
                    at: self.now,
                });
                self.put(Change::Pull(Box::new(pull)));
                done("Saved. The user reads the review and sends it. Stop here.")
            }
            AppTool::ReadReview(input) => {
                let pull = match &thread.kind {
                    ThreadKind::Review { pull } => Some(pull.clone()),
                    // The subjects of a copy have the pull request of its review.
                    ThreadKind::Work | ThreadKind::Maintain => thread
                        .pulls()
                        .find(|id| input.pull.is_none_or(|n| self.state.pulls.get(*id).is_some_and(|p| p.number == n)))
                        .cloned(),
                };
                pull.map(|pull| Some(ToolReply::Review { thread: thread.id.clone(), pull }))
                    .ok_or_else(|| invalid("no review is joined to this conversation"))
            }
            AppTool::ReadTicket(input) => Ok(Some(ToolReply::Ticket { thread: thread.id.clone(), key: input.key })),
            AppTool::WithdrawPoint(input) => {
                let pull = review_of(thread)?;
                let reason = input.reason.trim();
                if reason.is_empty() {
                    return Err(invalid("say why the point no longer holds, in `reason`"));
                }
                let point = self.point_of_claude(pull, &input.point, "removes")?;
                let kind = DecisionKind::Withdraw {
                    pull: pull.clone(),
                    point: point.id,
                    title: point.title,
                    reason: reason.into(),
                };
                self.wait_for(thread, call, kind)?;
                Ok(None)
            }
            AppTool::UpdatePoint(input) => {
                let pull = review_of(thread)?;
                let (text, reason) = (input.text.trim(), input.reason.trim());
                if text.is_empty() || reason.is_empty() {
                    return Err(invalid("give the new text in `text`, and why it changes in `reason`"));
                }
                let point = self.point_of_claude(pull, &input.point, "changes")?;
                let kind = input.kind.unwrap_or(point.kind);
                let unconfirmed = point.proof.as_ref().is_some_and(|proof| proof.proven == Proven::Unconfirmed);
                if kind == MessageKind::Blocking && unconfirmed {
                    return Err(invalid("an unconfirmed point does not block: make it an issue or a question"));
                }
                let title = input.title.as_deref().map(str::trim).filter(|title| !title.is_empty());
                let title = title.map_or_else(|| point.title.clone(), String::from);
                if point.original.as_deref() == Some(point.text.as_str()) {
                    self.rewrite(ReviewMessage { kept: false, ..point }, kind, title, text.into());
                    return done("Point changed.");
                }
                let (point, text, reason) = (point.id, text.into(), reason.into());
                self.wait_for(
                    thread,
                    call,
                    DecisionKind::Rewrite { pull: pull.clone(), point, kind, title, text, reason },
                )?;
                Ok(None)
            }
            AppTool::AskDecision(input) => {
                let kind = DecisionKind::Question { text: input.question, choices: input.choices, many: input.many };
                self.wait_for(thread, call, kind)?;
                Ok(None)
            }
            AppTool::FinishStep(_) if matches!(self.member_of(caller), Member::Agent(_)) => Err(invalid(
                "you are an agent, and the one who started you ends the step. Give your result in your last message",
            )),
            AppTool::FinishStep(input) => self.finish_step(&thread.id, input).map(|text| Some(ToolReply::Text(text))),
            AppTool::ClassifyError(input) => {
                let Some(fault) = self.studied_in(&thread.id) else {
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
                let Some(fault) = self.studied_in(&thread.id) else {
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
            AppTool::NameThread(input) => {
                let thread = self.thread(&thread.id)?;
                if thread.named {
                    return Err(invalid("the user named this thread: keep its name"));
                }
                let title = crate::thread::title_from(&input.title);
                if title.is_empty() {
                    return Err(invalid("the name is empty"));
                }
                self.put(Change::Thread(Thread { title, ..thread }));
                done("Named.")
            }
            AppTool::ReportTurn(input) => {
                let turn = self.running_turn(&thread.id).ok_or_else(|| invalid("no turn runs"))?;
                let report = input
                    .items
                    .into_iter()
                    .take(3)
                    .map(|item| ReportItem::new(item.kind, item.title, item.detail))
                    .collect();
                self.put(Change::Turn(Turn { report, ..turn }));
                done("Saved for Ship. The user does not see it here: your answer says what is not done.")
            }
        }
    }

    /// A draft point that Claude wrote. Only the user `verb` a point of the user.
    fn point_of_claude(&self, pull: &PullId, id: &str, verb: &str) -> Result<ReviewMessage, Refusal> {
        let invalid = |detail: String| Refusal::new(RefusalCode::Invalid, detail);
        let point = self
            .all_messages(pull)
            .into_iter()
            .find(|message| message.id.as_str() == id.trim())
            .ok_or_else(|| invalid("no point has this id: call `read_review`".into()))?;
        if point.original.is_none() {
            return Err(invalid(format!("the user wrote this point: only the user {verb} it")));
        }
        if !point.state.is_editable() {
            return Err(invalid("this point is no longer a draft: it stays".into()));
        }
        Ok(point)
    }

    /// A decision that answers the tool call `call`. Claude waits for it.
    fn wait_for(&mut self, thread: &Thread, call: &RequestId, kind: DecisionKind) -> Result<(), Refusal> {
        let turn = self.running_turn(&thread.id).map(|t| t.id);
        self.put(Change::Decision(Decision {
            id: call.as_str().into(),
            workspace: thread.workspace.clone(),
            thread: Some(thread.id.clone()),
            turn,
            kind,
            created_at: self.now,
            answer: None,
            answered_at: None,
            expired: false,
            before: Vec::new(),
            next: None,
        }));
        self.run(Effect::Notify { decision: call.as_str().into() });
        self.settle_status(&thread.id)
    }

    /// The repository that holds an absolute path, and the path in it.
    fn locate(&self, path: &str) -> Option<(RepoId, String)> {
        let path = std::path::Path::new(path);
        let folders = self.state.threads.values().flat_map(|t| t.repos().map(move |repo| (t, repo)));
        let in_worktree = folders.filter_map(|(t, repo)| {
            let folder = t.folder_of(repo)?;
            let rest = path.strip_prefix(folder).ok()?;
            let place = t.place_of(self.state.repos.get(repo)?);
            place.worktree()?;
            Some((folder.as_os_str().len(), place, rest))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_that_read_a_subject_give_all_of_it() {
        let whole = |tool: &Value| tool["_meta"]["anthropic/maxResultSizeChars"].as_u64().unwrap_or(0) >= 500_000;
        let work = Thread { work: Some("work".into()), ..protocol::fixtures::thread("a") };
        let review = Thread { kind: ThreadKind::Review { pull: "p".into() }, ..protocol::fixtures::thread("b") };
        for (thread, name) in [(work, "read_ticket"), (review, "read_review")] {
            let tools = list(&thread);
            assert!(tools.iter().any(|tool| tool["name"] == name && whole(tool)), "{name}: {tools:?}");
        }
    }
}
