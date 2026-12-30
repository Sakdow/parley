//! The tool that ends a step of a work.

use super::schema::*;
use protocol::{PullText, StepProblem, StepTest};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FinishStep {
    pub step: String,
    pub summary: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub problems: Vec<StepProblem>,
    #[serde(default)]
    pub tests: Vec<StepTest>,
    #[serde(default)]
    pub runs: Vec<RunGiven>,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub criteria: Vec<String>,
    #[serde(default)]
    pub pulls: Vec<PullText>,
    #[serde(default)]
    pub steps: Vec<StepChoice>,
}

/// A run of the tests before the last one.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RunGiven {
    pub name: String,
    #[serde(default)]
    pub passed: u32,
    #[serde(default)]
    pub failed: u32,
}

/// A step that Claude puts after this one.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct StepChoice {
    pub step: String,
    #[serde(default)]
    pub stop: bool,
}

pub(super) fn finish_step() -> Value {
    let list = |required: &[&str], description: &str, properties: Value| {
        json!({ "type": "array", "description": description,
            "items": { "type": "object", "required": required, "properties": properties } })
    };
    let yes = |description: &str| json!({ "type": "boolean", "description": description });
    let number = |description: &str| json!({ "type": "integer", "minimum": 0, "description": description });
    tool(
        "finish_step",
        "Gives the result of a step of the work on a ticket. The user reads it on the page of the step. Call it one time, when the step is over, then stop. Call it again if the user asks you to change the result.",
        &["step", "summary"],
        json!({
            "step": text("The name of the step, as its message gives it."),
            "summary": text("What the step gives, in one line of at most 12 words, in the language of the ticket."),
            "text": text("The page of the step, in Markdown, in the language of the ticket. For a plan: what changes and why, then the steps with their files. For code: what changed and what the user must know. Do not repeat the lists below."),
            "problems": list(&["title", "text"], "For a step that looks for problems: each one that you found.", json!({
                "title": text("At most 10 words."),
                "text": text("What is wrong and what it breaks. At most three sentences."),
                "place": text("`path:line`, if the problem is in a file."),
                "blocks": yes("The change must not leave with it."),
                "fixed": yes("It is corrected now."),
            })),
            "tests": list(&["name", "passes"], "For a step that tests: one for each point of the ticket, with its last result.", json!({
                "name": text("What it checks, in the words of the ticket."),
                "passes": yes("Its last run passed."),
                "proves": text("The point of the ticket that it proves."),
                "detail": text("The command, or why it fails."),
            })),
            "runs": list(&["name", "passed", "failed"], "For a step that tests: the runs of these tests before the last one, from the first, such as the run on the code before the change. Leave out the last one.", json!({
                "name": text("Which code it ran on, in two to four words, in the language of the ticket."),
                "passed": number("The tests that passed."),
                "failed": number("The tests that failed."),
            })),
            "command": text("For a step that tests: the command that runs these tests."),
            "criteria": json!({ "type": "array", "items": { "type": "string" },
                "description": "Only for a plan, and only if the ticket does not say when it is done: what must be true at the end. One line for each point, in the language of the ticket." }),
            "pulls": list(&["title", "body"], "Only for the step that opens the pull requests: the words of each one. The app commits, sends and opens them.", json!({
                "repo": text("The name of the repository, if there is more than one."),
                "title": text("The title."),
                "body": text("The description, in Markdown."),
                "commit": text("The message of the commit."),
            })),
            "steps": list(&["step"], "Only for the step that chooses: the next steps, in their order.", json!({
                "step": text("The id of a step of the list."),
                "stop": yes("The user reads its result before the next step."),
            })),
        }),
    )
}
