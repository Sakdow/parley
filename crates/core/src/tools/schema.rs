//! The JSON schema of each tool, as Claude Code reads it.

use serde_json::{Value, json};

pub(super) fn tool(name: &str, description: &str, required: &[&str], properties: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
    })
}

/// The characters of an answer that Claude Code gives to Claude. A longer one becomes the path of a file.
const LONGEST: u32 = 500_000;

/// A tool whose answer has to reach Claude whole.
fn reader(name: &str, description: &str, properties: Value) -> Value {
    let mut tool = tool(name, description, &[], properties);
    tool["_meta"] = json!({ "anthropic/maxResultSizeChars": LONGEST });
    tool
}

pub(super) fn text(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

pub(super) fn number(description: &str) -> Value {
    json!({ "type": "integer", "description": description })
}

pub(super) fn one_of(values: &[&str], description: &str) -> Value {
    json!({ "type": "string", "enum": values, "description": description })
}

pub(super) fn open_in_face() -> Value {
    tool(
        "open_in_face",
        "Shows a file to the user, beside the conversation, at the right line. Call it when you talk about a precise place in the code.",
        &["path"],
        json!({ "path": text("Absolute path of the file."), "line": number("First line to show."), "until": number("Last line to show.") }),
    )
}

pub(super) fn ask_decision() -> Value {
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

pub(super) fn propose_rule() -> Value {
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

pub(super) fn report_turn() -> Value {
    tool(
        "report_turn",
        "Gives the lines of the commit message and of the pull request that the app proposes. The user does not see them in the conversation. Call it one time, at the end of a turn that changes files. Give at most three items.",
        &["items"],
        json!({ "items": { "type": "array", "maxItems": 3, "items": { "type": "object", "required": ["kind", "title"], "properties": {
            "kind": one_of(&["done", "not_done"], "done: a part of the work that is complete. not_done: a part that is still missing, for example tests that you did not run. Give again a missing part of an earlier turn: only the last call counts."),
            "title": text("A short sentence in the language of the user."),
            "detail": text("The reason or the size. One short sentence."),
        } } } }),
    )
}

pub(super) fn name_thread() -> Value {
    tool(
        "name_thread",
        "Gives the conversation a short name for the list of threads. Call it one time, in your first turn, when you understand the request.",
        &["title"],
        json!({ "title": text("Three to six words in the language of the user, without a period at the end. For example « Image viewer »." ) }),
    )
}

pub(super) fn classify_error() -> Value {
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

pub(super) fn propose_fix() -> Value {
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

pub(super) fn add_point() -> Value {
    tool(
        "add_point",
        "Writes one point of the review on a line of the pull request. The user reads it, changes it and sends it. Nothing goes to the forge now.",
        &["path", "line", "line_text", "kind", "title", "text", "proof"],
        json!({
            "path": text("Path of the file, relative to the repository."),
            "line": number("Line number in the version given by `side`."),
            "side": one_of(&["new", "old"], "old only for a line that the pull request removes."),
            "line_text": text("The exact text of this line."),
            "kind": one_of(&["blocking", "issue", "question", "suggestion", "nitpick"], "blocking: the pull request must not merge with it. The app adds the label in front of the text."),
            "title": text("At most 8 words. Only the user sees it."),
            "text": text("The message, without a label. Two to four sentences: the fact, the consequence, the request."),
            "proof": { "type": "object", "required": ["path", "line", "text", "proven"], "description": "What proves the point.", "properties": {
                "repo": text("Name of the repository, if it is another one."),
                "path": text("Path of the file that shows the point."),
                "line": number("Line number."),
                "text": text("The exact text of the line."),
                "proven": one_of(&["reproduced", "checked", "read", "unconfirmed"], "reproduced: you made the failure happen. checked: you ran something that confirms the point. read: you read the code and ran nothing. unconfirmed: you could not confirm it."),
                "ran": text("For reproduced and checked: the command or the test that you ran, and what you saw. One or two lines."),
            } },
        }),
    )
}

pub(super) fn finish_review() -> Value {
    tool(
        "finish_review",
        "Ends the pass: the verdict that you propose and the general comment. Call it one time, after the last point. The user reads all and sends it.",
        &["verdict", "general", "reason"],
        json!({
            "verdict": one_of(&["approve", "request_changes", "comment"], "request_changes if one point is blocking. approve if nothing blocks. comment if you are not sure."),
            "general": text("The general comment of the review, in Markdown. Two to five short sentences: what the pull request does, what holds, what must change."),
            "reason": text("Why this verdict, in at most 8 words, for example « 1 blocking point, reproduced »."),
            "holds": { "type": "array", "items": { "type": "string" }, "description": "What you checked and found right. One short sentence each." },
            "not_run": { "type": "array", "items": { "type": "string" }, "description": "What you did not run, and why. One short sentence each." },
        }),
    )
}

pub(super) fn read_review() -> Value {
    reader(
        "read_review",
        "Reads the pull request of this conversation as it is now: its description, people, checks, commits, files, ticket and comments, then the points of the review with their state. Call it before you answer something about the pull request that can have changed.",
        json!({ "pull": number("Number of the pull request, if there is more than one.") }),
    )
}

pub(super) fn read_ticket() -> Value {
    reader(
        "read_ticket",
        "Reads the ticket of this work as it is now: its description, fields, comments and files, what the user said and answered, and the result of each step. An agent that starts a part of the work calls it first. With `key`, reads another ticket: the parent, a child, a linked ticket or a ticket that a text names, such as the one of a pull request.",
        json!({ "key": text("Key of a ticket, such as `SHOP-12`. Leave it out only in the work on a ticket, for its own ticket.") }),
    )
}

pub(super) fn withdraw_point() -> Value {
    tool(
        "withdraw_point",
        "Asks the user to remove one of your points, and waits for the answer. Call it when a point no longer holds, for example after the user explains the code. The user decides.",
        &["point", "reason"],
        json!({
            "point": text("The `id` of the point, as `read_review` gives it."),
            "reason": text("Why the point no longer holds. One or two sentences, in the language of the user."),
        }),
    )
}

pub(super) fn update_point() -> Value {
    tool(
        "update_point",
        "Puts a new text in one of your points. Call it when a point holds but its text is wrong, for example after the user explains the code. If the user changed the text of the point, the user decides.",
        &["point", "text", "reason"],
        json!({
            "point": text("The `id` of the point, as `add_point` or `read_review` gives it."),
            "text": text("The new message, without a label. Two to four sentences: the fact, the consequence, the request."),
            "kind": one_of(&["blocking", "issue", "question", "suggestion", "nitpick"], "Only if the kind changes."),
            "title": text("Only if the title changes. At most 8 words."),
            "reason": text("Why the point changes. One sentence, in the language of the user."),
        }),
    )
}
