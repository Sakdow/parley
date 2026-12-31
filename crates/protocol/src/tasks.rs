//! The task list of Claude Code. `TodoWrite` gives the whole list of one member, the task tools change it one task
//! at a time. A subagent writes tasks too.

use crate::{Step, StepBody, replica::OpenThread};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanItem {
    pub text: String,
    /// What the member does while the task is in progress, such as `Running the tests`. It can be empty.
    pub active: String,
    pub state: PlanState,
    /// The subagent that wrote the task, by the call that starts it. `None` for the main conversation.
    pub by: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanState {
    Todo,
    Doing,
    Done,
}

impl PlanItem {
    /// The words of a task in progress, else its subject.
    pub fn now(&self) -> &str {
        if self.state == PlanState::Doing && !self.active.is_empty() { &self.active } else { &self.text }
    }
}

impl OpenThread {
    /// The tasks of the main conversation.
    pub fn plan(&self) -> Vec<PlanItem> {
        self.tasks().into_iter().filter(|task| task.by.is_none()).collect()
    }

    /// The tasks of all the members, in the order of their creation.
    pub fn tasks(&self) -> Vec<PlanItem> {
        tasks(self.turns.values().flat_map(|turn| self.steps_of(&turn.id)))
    }
}

/// A task is known by its member and its number. An update finds the task of another member by its number alone
/// when the members share one list.
pub(crate) fn tasks<'a>(steps: impl Iterator<Item = &'a Step>) -> Vec<PlanItem> {
    let mut items: Vec<(String, PlanItem)> = Vec::new();
    for step in steps {
        let StepBody::Tool(tool) = &step.body else { continue };
        let (input, by) = (&tool.input, tool.parent.clone());
        match tool.name.as_str() {
            "TodoWrite" => {
                items.retain(|(_, item)| item.by != by);
                let todos = input["todos"].as_array().into_iter().flatten().enumerate();
                items.extend(todos.map(|(at, todo)| {
                    let (text, active, state) = (text(todo, "content"), text(todo, "activeForm"), state(todo));
                    (format!("list-{at}"), PlanItem { text, active, state, by: by.clone() })
                }));
            }
            "TaskCreate" => {
                let said = tool.output.as_ref().map(|output| output.head.as_str()).unwrap_or_default();
                let count = items.iter().filter(|(_, item)| item.by == by).count();
                let id = created_id(said).unwrap_or_else(|| (count + 1).to_string());
                let (text, active) = (text(input, "subject"), text(input, "activeForm"));
                items.push((id, PlanItem { text, active, state: PlanState::Todo, by }));
            }
            "TaskUpdate" => {
                let Some(id) = task_id(input) else { continue };
                let own = items.iter().position(|(key, item)| *key == id && item.by == by);
                let Some(at) = own.or_else(|| items.iter().position(|(key, _)| *key == id)) else { continue };
                if input["status"].as_str() == Some("deleted") {
                    items.remove(at);
                    continue;
                }
                let Some((_, item)) = items.get_mut(at) else { continue };
                if input["status"].is_string() {
                    item.state = state(input);
                }
                if let Some(subject) = input["subject"].as_str() {
                    item.text = subject.to_owned();
                }
                if let Some(active) = input["activeForm"].as_str() {
                    item.active = active.to_owned();
                }
            }
            _ => {}
        }
    }
    items.into_iter().map(|(_, item)| item).filter(|item| !item.text.is_empty()).collect()
}

fn text(input: &Value, key: &str) -> String {
    input.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn state(input: &Value) -> PlanState {
    match input["status"].as_str() {
        Some("in_progress") => PlanState::Doing,
        Some("completed") => PlanState::Done,
        _ => PlanState::Todo,
    }
}

fn task_id(input: &Value) -> Option<String> {
    let id = &input["taskId"];
    id.as_str().map(str::to_owned).or_else(|| id.as_u64().map(|n| n.to_string()))
}

/// `7` in `Task #7 created successfully`, or in `{"task": {"id": "7"}}`.
fn created_id(said: &str) -> Option<String> {
    if let Ok(reply) = serde_json::from_str::<Value>(said) {
        let id = reply.pointer("/task/id")?;
        return id.as_str().map(str::to_owned).or_else(|| id.as_u64().map(|n| n.to_string()));
    }
    let rest = said.get(said.find('#')? + 1..)?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    (!digits.is_empty()).then_some(digits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Blob, Timestamp, ToolState, ToolStep, ToolVerb, fixtures};
    use serde_json::json;

    fn thread_with(tools: Vec<ToolStep>) -> OpenThread {
        let thread = fixtures::thread("a");
        let turn = fixtures::turn("t0", &thread, 0);
        let mut open = OpenThread::default();
        let steps = tools.into_iter().enumerate().map(|(index, tool)| {
            let index = index as u32;
            let at = Timestamp::default();
            let id = format!("s{index}").as_str().into();
            (index, Step { id, thread: "a".into(), turn: turn.id.clone(), index, at, body: StepBody::Tool(tool) })
        });
        open.steps.insert(turn.id.clone(), steps.collect());
        open.turns.insert(0, turn);
        open
    }

    fn tool(name: &str, input: Value, said: &str, by: Option<&str>) -> ToolStep {
        ToolStep {
            call: format!("c-{name}"),
            name: name.into(),
            verb: ToolVerb::Run,
            target: String::new(),
            input,
            output: (!said.is_empty()).then(|| Blob::inline(said)),
            state: ToolState::Done,
            ended_at: None,
            parent: by.map(Into::into),
            cause: None,
            background: false,
            stopped: false,
            resumes: None,
        }
    }

    fn states(tasks: Vec<PlanItem>) -> Vec<(String, PlanState)> {
        tasks.into_iter().map(|task| (task.now().to_string(), task.state)).collect()
    }

    #[test]
    fn the_plan_is_the_last_list_or_the_tasks_one_by_one() {
        let todo = |todos: Value| tool("TodoWrite", json!({ "todos": todos }), "", None);
        let open = thread_with(vec![
            todo(json!([{"content": "Old", "status": "pending"}])),
            todo(json!([{"content": "Read", "status": "completed"}, {"content": "Fix", "status": "in_progress"}])),
        ]);
        assert_eq!(states(open.plan()), [("Read".into(), PlanState::Done), ("Fix".into(), PlanState::Doing)]);

        let create = |subject: &str, said: &str| tool("TaskCreate", json!({ "subject": subject }), said, None);
        let update = |input: Value| tool("TaskUpdate", input, "", None);
        let open = thread_with(vec![
            create("Read", "Task #1 created successfully: Read"),
            create("Fix", r#"{"task": {"id": "2", "subject": "Fix"}}"#),
            create("Drop", "Task #3 created successfully: Drop"),
            update(json!({"taskId": "1", "status": "completed"})),
            update(json!({"taskId": 2, "status": "in_progress", "subject": "Fix the page", "activeForm": "Fixing"})),
            update(json!({"taskId": "3", "status": "deleted"})),
        ]);
        assert_eq!(states(open.plan()), [("Read".into(), PlanState::Done), ("Fixing".into(), PlanState::Doing)]);
    }

    #[test]
    fn a_subagent_keeps_its_own_tasks_beside_the_plan() {
        let create = |subject: &str, said: &str, by| tool("TaskCreate", json!({ "subject": subject }), said, by);
        let update = |id: &str, by| tool("TaskUpdate", json!({"taskId": id, "status": "completed"}), "", by);
        let open = thread_with(vec![
            create("Plan", "Task #1 created successfully", None),
            create("Measure", "Task #1 created successfully", Some("bench")),
            create("Report", "Task #2 created successfully", Some("bench")),
            update("1", Some("bench")),
        ]);
        assert_eq!(states(open.plan()), [("Plan".into(), PlanState::Todo)]);
        let bench: Vec<PlanItem> =
            open.tasks().into_iter().filter(|task| task.by.as_deref() == Some("bench")).collect();
        assert_eq!(states(bench), [("Measure".into(), PlanState::Done), ("Report".into(), PlanState::Todo)]);
    }

    #[test]
    fn an_update_finds_the_task_of_another_member_in_a_shared_list() {
        let open = thread_with(vec![
            tool("TaskCreate", json!({ "subject": "Measure" }), "Task #4 created successfully", None),
            tool("TaskUpdate", json!({"taskId": "4", "status": "in_progress"}), "", Some("bench")),
        ]);
        assert_eq!(states(open.tasks()), [("Measure".into(), PlanState::Doing)]);
    }
}
