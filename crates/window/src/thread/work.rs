use super::{
    ThreadView,
    given::{Given, gave},
    pieces::Tally,
    result::{Failure, ResultView},
};
use crate::{client::Ask as _, go::Target, questions::say, words};
use protocol::*;
use std::{
    ops::Range,
    path::{Path, PathBuf},
};
use ui::prelude::*;

/// More lines than this do not help to read a group. The last ones say the most.
const MAX_LINES: usize = 200;

impl ThreadView {
    /// The steps between two texts: one line, then each step after a click.
    pub(super) fn work(
        &mut self,
        index: usize,
        at: u32,
        range: Range<u32>,
        running: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(turn) = self.turn(at, cx).cloned() else { return gpui_kit::Empty.into_any_element() };
        let c = *cx.colors();
        let steps: Vec<Step> = cx.replica().open[&self.id]
            .steps
            .get(&turn.id)
            .into_iter()
            .flat_map(|steps| steps.range(range.clone()).map(|(_, step)| step.clone()))
            .filter(|step| step.parent().is_none())
            .collect();
        let key = (at, range.start);
        let opened = self.opened.contains(&key)
            || (Self::is_detailed(cx) && !self.opened.contains(&(at, range.start | 1 << 31)));
        let toggle_key = if Self::is_detailed(cx) { (at, range.start | 1 << 31) } else { key };
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(toggle_key, index, cx));

        let waits = self.thread(cx).is_some_and(|thread| thread.status == ThreadStatus::Waiting);
        // The message box already says what Claude does now in this part, that it summarizes, or what it waits for.
        let told = self.part.as_ref().is_some_and(|part| part.here) || self.summarizes(cx) == Some(at);
        let told = running && (waits || told);
        let running = running && !waits;
        if told && steps.is_empty() {
            return gpui_kit::Empty.into_any_element();
        }
        let tally = Tally::of(steps.iter());
        let (spent, text) = if told {
            (None, capital(&sentence(&tally, 3)))
        } else if running && steps.is_empty() {
            // These two have no step. The activity of an old step says nothing of now.
            let is_now =
                |activity: &&Activity| matches!(activity, Activity::Hook { .. } | Activity::Editing { files: 0 });
            let now = self.thread(cx).map(|thread| &thread.activity).filter(is_now);
            (None, capital(&words::doing(now.unwrap_or(&Activity::Thinking))))
        } else if running {
            (None, self.thread(cx).map(|thread| capital(&words::doing(&thread.activity))).unwrap_or_default())
        } else {
            // The first group of a finished turn speaks for the whole turn.
            let first = cx
                .replica()
                .open
                .get(&self.id)
                .and_then(|open| open.steps.get(&turn.id))
                .and_then(|steps| steps.values().find(|step| step.parent().is_none()))
                .is_some_and(|step| step.index == range.start);
            let spent = turn.ended_at.unwrap_or_else(|| cx.now()).since(turn.started_at);
            let spent = (first && !Self::is_detailed(cx)).then(|| words::elapsed(spent));
            let kinds = if spent.is_some() { 3 } else { 2 };
            (spent, capital(&sentence(&tally, kinds)))
        };
        let text = if text.is_empty() { "Thought".to_string() } else { text };
        let name = spent.as_ref().map(|spent| format!("Worked for {spent}, {text}"));
        let at = spent.as_ref().map(|_| say::moment(turn.started_at, cx));
        let glyph = match tally {
            Tally { changed: 1.., .. } => Icon::Code,
            Tally { read: 0, searches: 0, commands: 1.., .. } => Icon::Terminal,
            _ => Icon::Search,
        };
        let head = EventLine::new(("work", index), glyph, text).name(name).who(spent).at(at);
        let started = turn.started_at;
        let clock = running.then(|| Clock::new("work-clock", move |cx| words::brief(cx.now().since(started))));
        let head = head
            .folds(opened)
            .running(running)
            .held(self.is_held())
            .clock(clock.map(|clock| clock.held(self.is_held())));
        let head = if steps.is_empty() { head } else { head.on_click(toggle) };
        if !opened || steps.is_empty() {
            return head.into_any_element();
        }
        let hidden = steps.len().saturating_sub(MAX_LINES + self.older.get(&key).copied().unwrap_or_default());
        let lines: Vec<AnyElement> = steps[hidden..].iter().map(|step| self.step_line(index, step, cx)).collect();
        div()
            .col()
            .gap(px(2.))
            .child(head)
            .child(
                div()
                    .id(("steps", index))
                    .col()
                    .gap(px(2.))
                    .ml(px(7.5))
                    .pl(px(18.))
                    .border_l_1()
                    .border_color(c.line)
                    .when(hidden > 0, |el| {
                        let more = cx.listener(move |this, _: &ClickEvent, _, cx| {
                            *this.older.entry(key).or_default() += MAX_LINES;
                            this.resize(index, cx);
                        });
                        let text = words::count(hidden, "earlier step");
                        el.child(div().row().child(Button::new(("older", index), text).small().quiet().on_click(more)))
                    })
                    .children(lines),
            )
            .into_any_element()
    }

    /// A tool on its own line, when the tools do not group.
    pub(super) fn tool(&mut self, index: usize, at: u32, step: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(step) = self.step(at, step, cx).cloned() else { return gpui_kit::Empty.into_any_element() };
        let StepBody::Tool(tool) = &step.body else { return gpui_kit::Empty.into_any_element() };
        self.tool_line(index, &step, tool, cx)
    }

    fn step_line(&mut self, index: usize, step: &Step, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        match &step.body {
            StepBody::Say { text, .. } => {
                let text = markdown(("said", step.index as usize), text.clone(), cx);
                div().py(px(4.)).text_color(c.text_soft).child(text).into_any_element()
            }
            StepBody::Think { text, .. } => div()
                .row()
                .items_start()
                .gap(px(8.))
                .py(px(2.))
                .text_color(c.text_faint)
                .child(icon(Icon::Pulse).size(px(size::ICON_SMALL)).mt(px(3.)))
                .child(div().fill().child(first_line(text)))
                .into_any_element(),
            StepBody::Raw { kind, .. } => super::draw::quiet_line(Icon::Message, kind.clone(), cx).into_any_element(),
            StepBody::Tool(tool) => self.tool_line(index, step, tool, cx),
        }
    }

    fn tool_line(&mut self, index: usize, step: &Step, tool: &ToolStep, cx: &mut Context<Self>) -> AnyElement {
        if tool.verb == ToolVerb::Agent {
            return self.agent_line(step, tool, cx);
        }
        let full = cx.replica().settings.detail == Detail::Full;
        let (is_clicked, opens_alone) = (self.steps.contains(&step.id), super::command::opens_alone(tool));
        let opened = full || is_clicked != opens_alone;
        let place = place_of(&self.id, &tool.target, cx).filter(|_| is_file(tool));
        let has_more = !Given::is_nothing(tool) || tool.output.as_ref().is_some_and(|output| !output.is_empty());
        let toggle = {
            let id = step.id.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.steps.remove(&id) {
                    this.steps.insert(id.clone());
                }
                this.results.remove(&id);
                this.resize(index, cx);
            })
        };
        let row = tool_row(step, tool, place.as_ref(), cx).nested(tool.parent.is_some());
        let row = if has_more { row.folds(opened).on_click(toggle) } else { row };
        let file = place.map(|place| target_of(tool, place));
        let result = (opened && has_more).then(|| {
            let failure = opens_alone.then(|| Failure {
                command: tool.target.clone(),
                composer: self.composer.clone(),
                index: step.index,
            });
            let make = || ResultView::of_tool(step, tool, file).failed(failure);
            let view = self.result(index, &step.id, make, cx);
            // The full detail opens each line by itself, and all the images of a thread are too much for the memory.
            if is_clicked || opens_alone {
                view.update(cx, |view, cx| view.open(cx));
            }
            view
        });
        div().col().child(row).children(result).into_any_element()
    }
}

/// The file of a tool, at the first line that Claude read.
pub(crate) fn target_of(tool: &ToolStep, (repo, path): (RepoId, String)) -> Target {
    let line = tool.input.get("offset").and_then(serde_json::Value::as_u64);
    Target::File { repo, path, line: line.and_then(|line| u32::try_from(line).ok()) }
}

pub(crate) fn is_file(tool: &ToolStep) -> bool {
    matches!(tool.verb, ToolVerb::Read | ToolVerb::Edit | ToolVerb::Write)
}

/// The file that a step or a link names, in one of the repositories of the thread.
pub(crate) fn place_of(thread: &ThreadId, target: &str, cx: &App) -> Option<(RepoId, String)> {
    let replica = cx.replica();
    let thread = replica.threads.get(thread)?;
    if !target.starts_with('/') {
        return Some((thread.repos().next()?.clone(), target.into()));
    }
    let own = |repo: &RepoId| {
        thread.place_of(replica.repos.get(repo)?).worktree()?;
        let path = Path::new(target).strip_prefix(thread.folder_of(repo)?).ok()?;
        Some((repo.clone(), path.to_string_lossy().into_owned()))
    };
    thread.repos().find_map(own).or_else(|| repo_of(target, cx))
}

/// The folder of a repository on the disk. A worktree has its own.
pub(crate) fn folder_of(repo: &RepoId, cx: &App) -> Option<PathBuf> {
    if let Some(folder) = repo.folder() {
        return Some(folder.into());
    }
    let replica = cx.replica();
    let worktree = repo.worktree().and_then(|thread| replica.threads.get(&thread)?.folder_of(&repo.base()).cloned());
    worktree.or_else(|| replica.repos.get(&repo.base()).map(|repo| repo.path.clone()))
}

/// The repository that has a file of the disk. A submodule is in the folder of another repository, so the nearest wins.
pub(crate) fn repo_of(path: &str, cx: &App) -> Option<(RepoId, String)> {
    let found = cx.replica().repos.values().filter_map(|repo| {
        let inside = Path::new(path).strip_prefix(&repo.path).ok()?;
        Some((repo, inside.to_string_lossy().into_owned()))
    });
    found.min_by_key(|(_, inside)| inside.len()).map(|(repo, inside)| (repo.id.clone(), inside))
}

/// The line of a tool: what Claude did, on what, then how it ended. `place` is the file of a tool on files. What a
/// click does is for the caller.
pub(crate) fn tool_row(step: &Step, tool: &ToolStep, place: Option<&(RepoId, String)>, cx: &App) -> ToolLine {
    let (object, folder) = match place {
        Some((_, path)) => {
            let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
            (name.to_string(), Some(folder.to_string()))
        }
        None if is_file(tool) && tool.target.starts_with('/') => {
            let folder = Path::new(&tool.target).parent().map(words::path);
            (words::file_name(&tool.target).to_string(), folder)
        }
        None => (target(tool), None),
    };
    let state = match tool.state {
        _ if tool.stopped => LineState::Done,
        ToolState::Failed => LineState::Failed,
        ToolState::Refused => LineState::Declined,
        ToolState::Running => LineState::Running,
        ToolState::Done => LineState::Done,
    };
    let mut row = ToolLine::new(("step", step.index as usize), glyph(tool.verb), verb(tool))
        .object(object)
        .place(folder)
        .state(state);
    match (&tool.state, &tool.cause) {
        _ if tool.stopped => row = row.end("stopped"),
        (ToolState::Failed, _) => {
            let code = tool.output.as_ref().and_then(|blob| super::command::exit_code(&blob.head).0);
            row = row.end(code.map_or_else(|| "failed".to_string(), |code| format!("failed, code {code}")));
        }
        (ToolState::Refused, _) => row = row.end("declined"),
        (_, Some(cause)) => row = row.end(format!("via {cause}")),
        _ => {}
    }
    if let Some((added, removed)) = edit_size(tool) {
        row = row.end(line_counts(added, removed, cx));
    }
    if let (ToolVerb::Run, ToolState::Done, Some(ended)) = (tool.verb, tool.state, tool.ended_at) {
        row = row.end(words::elapsed(ended.since(step.at)));
    }
    if let Some(gave) = gave(tool) {
        row = row.gave(gave);
    }
    row
}

/// What a group of steps did, for the line that opens it.
pub(crate) fn sum_of<'a>(steps: impl Iterator<Item = &'a Step>) -> String {
    capital(&sentence(&Tally::of(steps), 2))
}

fn first_line(text: &str) -> String {
    text.lines().find(|line| !line.trim().is_empty()).unwrap_or_default().to_string()
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// "read 14 files, ran 5 commands and 3 more": the first `kinds` kinds of steps, then the count of the others.
fn sentence(tally: &Tally, kinds: usize) -> String {
    let parts = [
        (tally.read, "read", "file"),
        (tally.changed, "changed", "file"),
        (tally.commands, "ran", "command"),
        (tally.searches, "made", "search"),
        (tally.skills, "loaded", "skill"),
        (tally.agents, "started", "agent"),
        (tally.others, "used", "tool"),
    ];
    let parts: Vec<_> = parts.into_iter().filter(|(count, ..)| *count > 0).collect();
    let named: Vec<String> =
        parts.iter().take(kinds).map(|(count, verb, what)| format!("{verb} {}", words::count(*count, what))).collect();
    let mut text = named.join(", ");
    let rest: usize = parts.iter().skip(kinds).map(|(count, ..)| count).sum();
    if rest > 0 {
        text.push_str(&format!(" and {rest} more"));
    }
    if tally.failed > 0 {
        text.push_str(&format!(", {} failed", tally.failed));
    }
    text
}

/// The lines that an edit adds and removes, from what Claude sent to the tool.
fn edit_size(tool: &ToolStep) -> Option<(u32, u32)> {
    if !matches!(tool.verb, ToolVerb::Edit | ToolVerb::Write) || tool.state != ToolState::Done {
        return None;
    }
    fn text<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a str> {
        value.get(key).and_then(serde_json::Value::as_str)
    }
    if let Some(content) = text(&tool.input, "content") {
        return Some((content.lines().count() as u32, 0)).filter(|(added, _)| *added > 0);
    }
    let edits = match tool.input.get("edits").and_then(serde_json::Value::as_array) {
        Some(edits) => edits.iter().collect(),
        None => vec![&tool.input],
    };
    let mut size = (0, 0);
    for edit in edits {
        let (added, removed) = changed_lines(text(edit, "old_string")?, text(edit, "new_string")?);
        size = (size.0 + added, size.1 + removed);
    }
    Some(size).filter(|(added, removed)| added + removed > 0)
}

/// The lines between the first and the last that differ.
fn changed_lines(old: &str, new: &str) -> (u32, u32) {
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let tail = old.iter().skip(head).rev().zip(new.iter().skip(head).rev()).take_while(|(a, b)| a == b).count();
    let left = |lines: usize| lines.saturating_sub(head + tail) as u32;
    (left(new.len()), left(old.len()))
}

fn glyph(verb: ToolVerb) -> Icon {
    match verb {
        ToolVerb::Read => Icon::File,
        ToolVerb::Edit | ToolVerb::Write => Icon::Edit,
        ToolVerb::Run => Icon::Terminal,
        ToolVerb::Search => Icon::Search,
        ToolVerb::Fetch => Icon::Cloud,
        ToolVerb::Skill => Icon::Skill,
        ToolVerb::Agent => Icon::Team,
        ToolVerb::Plan => Icon::Goal,
        ToolVerb::Server => Icon::Link,
        ToolVerb::App => Icon::Window,
        ToolVerb::Other => Icon::Pulse,
    }
}

/// What Claude does with the tool while it runs, then what it did.
pub(crate) fn verb(tool: &ToolStep) -> String {
    let (doing, done) = match tool.verb {
        ToolVerb::Read => ("Reading", "Read"),
        ToolVerb::Edit => ("Editing", "Edited"),
        ToolVerb::Write => ("Writing", "Wrote"),
        ToolVerb::Run => ("Running", "Ran"),
        ToolVerb::Search => ("Searching", "Searched"),
        ToolVerb::Fetch => ("Fetching", "Fetched"),
        ToolVerb::Skill => ("Loading skill", "Loaded skill"),
        ToolVerb::Agent if tool.name == TO_AGENT && tool.launches() => ("Asking again", "Asked again"),
        ToolVerb::Agent if tool.name == TO_AGENT => ("Writing to", "Wrote to"),
        ToolVerb::Agent => ("Delegating", "Delegated"),
        ToolVerb::Plan => ("Planning", "Planned"),
        ToolVerb::Server => ("Calling", "Called"),
        ToolVerb::App => own_tool(&tool.name).unwrap_or((tool.name.as_str(), tool.name.as_str())),
        ToolVerb::Other if tool.name == "ToolSearch" => ("Loading a tool", "Loaded a tool"),
        ToolVerb::Other => (tool.name.as_str(), tool.name.as_str()),
    };
    if tool.state == ToolState::Running { doing } else { done }.to_string()
}

fn target(tool: &ToolStep) -> String {
    if let Some(todos) = tool.input.get("todos").and_then(|todos| todos.as_array()).filter(|_| tool.name == "TodoWrite")
    {
        return words::count(todos.len(), "step");
    }
    match tool.verb {
        ToolVerb::App if own_tool(&tool.name).is_some() => String::new(),
        ToolVerb::Run => gist(&first_line(&tool.target)).to_string(),
        _ => first_line(&tool.target),
    }
}

/// What Claude does with a tool of the app, then what it did.
fn own_tool(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name.rsplit("__").next()? {
        "open_in_face" => ("Showing code", "Showed code"),
        "ask_decision" => ("Asking a question", "Asked a question"),
        "finish_step" => ("Writing the result", "Wrote the result"),
        "read_ticket" => ("Reading the ticket", "Read the ticket"),
        "propose_rule" => ("Proposing a rule", "Proposed a rule"),
        "report_turn" => ("Writing the PR notes", "Wrote the PR notes"),
        "name_thread" => ("Naming the thread", "Named the thread"),
        "add_point" => ("Writing a review point", "Wrote a review point"),
        "withdraw_point" => ("Asking to remove a point", "Asked to remove a point"),
        "update_point" => ("Changing a point", "Changed a point"),
        "finish_review" => ("Ending the review", "Ended the review"),
        "read_review" => ("Reading the review", "Read the review"),
        "classify_error" => ("Classifying the error", "Classified the error"),
        "propose_fix" => ("Proposing a fix", "Proposed a fix"),
        "report" => ("Reporting", "Reported"),
        "share" => ("Sharing a fact", "Shared a fact"),
        "ask" => ("Asking a question", "Asked a question"),
        "answer" => ("Answering", "Answered"),
        "hand_off" => ("Handing off a task", "Handed off a task"),
        "read_team" => ("Reading the posts", "Read the posts"),
        "finish" => ("Ending its work", "Ended its work"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tool_of_the_app_has_its_words() {
        let without: Vec<_> = core_logic::tools::descriptions()
            .into_iter()
            .map(|(name, _)| name)
            .filter(|name| own_tool(name).is_none())
            .collect();
        assert_eq!(without, Vec::<String>::new());
        assert_eq!(own_tool("mcp__app__report_turn"), Some(("Writing the PR notes", "Wrote the PR notes")));
    }

    #[test]
    fn a_group_names_its_first_kinds_of_steps_then_counts_the_others() {
        let tally = Tally { read: 6, commands: 2, searches: 2, others: 1, ..Tally::default() };
        assert_eq!(sentence(&tally, 2), "read 6 files, ran 2 commands and 3 more");
        assert_eq!(sentence(&tally, 3), "read 6 files, ran 2 commands, made 2 searches and 1 more");
        let tally = Tally { changed: 1, failed: 1, ..Tally::default() };
        assert_eq!(sentence(&tally, 2), "changed 1 file, 1 failed");
        assert_eq!(sentence(&Tally::default(), 2), "");
    }

    #[test]
    fn an_edit_counts_the_lines_between_the_first_and_the_last_that_differ() {
        assert_eq!(changed_lines("a\nb\nc", "a\nB\nB2\nc"), (2, 1));
        assert_eq!(changed_lines("same", "same"), (0, 0));
        assert_eq!(changed_lines("", "new"), (1, 0));
    }
}
