use protocol::ToolVerb;
use serde_json::Value;
use std::path::Path;

/// The name of the MCP server of the app in `Launch::mcp_config`. Its calls have the verb `App`.
pub const APP_SERVER: &str = "app";

const TARGET_CHARS: usize = 200;

/// What a call does and on what, in one line. A path is relative to `cwd` if it is inside.
pub fn describe_tool(name: &str, input: &Value, cwd: &Path) -> (ToolVerb, String) {
    let text = |key: &str| input.get(key).and_then(Value::as_str).unwrap_or_default();
    let first = |keys: &[&str]| keys.iter().map(|k| text(k)).find(|t| !t.is_empty()).unwrap_or_default().to_owned();
    let path = |key: &str| relative(text(key), cwd);

    if let Some((server, tool)) = name.strip_prefix("mcp__").and_then(|rest| rest.split_once("__")) {
        let verb = if server == APP_SERVER { ToolVerb::App } else { ToolVerb::Server };
        return (verb, one_line(&format!("{server}.{tool}")));
    }
    let (verb, target) = match name {
        "Read" | "NotebookRead" => (ToolVerb::Read, first(&["file_path", "notebook_path"])),
        "Edit" | "MultiEdit" | "NotebookEdit" => (ToolVerb::Edit, first(&["file_path", "notebook_path"])),
        "Write" => (ToolVerb::Write, first(&["file_path"])),
        "Bash" | "PowerShell" | "Monitor" => return (ToolVerb::Run, one_line(&first(&["command", "description"]))),
        "BashOutput" | "KillShell" | "TaskStop" | "TaskOutput" => {
            return (ToolVerb::Run, one_line(&first(&["bash_id", "shell_id", "task_id"])));
        }
        "Grep" | "Glob" => {
            let (pattern, inside) = (text("pattern"), path("path"));
            let target =
                if inside.is_empty() || inside == "." { pattern.into() } else { format!("{pattern} in {inside}") };
            return (ToolVerb::Search, one_line(&target));
        }
        "LS" => (ToolVerb::Search, first(&["path"])),
        "ToolSearch" => return (ToolVerb::Other, one_line(text("query").trim_start_matches("select:"))),
        "WebFetch" | "WebSearch" => return (ToolVerb::Fetch, one_line(&first(&["url", "query"]))),
        "Skill" => return (ToolVerb::Skill, one_line(&first(&["skill", "command", "name"]))),
        "Agent" | "Task" | "SendMessage" => {
            return (ToolVerb::Agent, one_line(&first(&["description", "summary", "prompt", "to"])));
        }
        "TodoWrite" | "EnterPlanMode" | "ExitPlanMode" | "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet" => {
            return (ToolVerb::Plan, one_line(&first(&["subject", "plan", "taskId"])));
        }
        crate::ASK_TOOL => {
            let question = input.pointer("/questions/0/question").and_then(Value::as_str).unwrap_or_default();
            return (ToolVerb::Other, one_line(question));
        }
        _ => {
            let keys = ["file_path", "path", "command", "pattern", "query", "url", "description", "name"];
            return (ToolVerb::Other, one_line(&relative(&first(&keys), cwd)));
        }
    };
    (verb, one_line(&relative(&target, cwd)))
}

fn relative(path: &str, cwd: &Path) -> String {
    match Path::new(path).strip_prefix(cwd) {
        Ok(rest) if rest.as_os_str().is_empty() => ".".into(),
        Ok(rest) => rest.to_string_lossy().into_owned(),
        Err(_) => path.to_owned(),
    }
}

fn one_line(text: &str) -> String {
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
        if line.len() > TARGET_CHARS * 4 {
            break;
        }
    }
    match line.char_indices().nth(TARGET_CHARS) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn describe(name: &str, input: Value) -> (ToolVerb, String) {
        describe_tool(name, &input, Path::new("/work/demo"))
    }

    #[test]
    fn a_path_is_relative_to_the_folder_of_the_session() {
        assert_eq!(describe("Read", json!({"file_path": "/work/demo/src/a.rs"})), (ToolVerb::Read, "src/a.rs".into()));
        assert_eq!(describe("Edit", json!({"file_path": "/etc/hosts"})), (ToolVerb::Edit, "/etc/hosts".into()));
        assert_eq!(describe("Write", json!({"file_path": "/work/demo2/a"})), (ToolVerb::Write, "/work/demo2/a".into()));
        assert_eq!(
            describe("NotebookEdit", json!({"notebook_path": "/work/demo/n.ipynb"})),
            (ToolVerb::Edit, "n.ipynb".into())
        );
    }

    #[test]
    fn a_command_is_one_short_line() {
        assert_eq!(
            describe("Bash", json!({"command": "cargo test \\\n  -p claude\n", "description": "Run"})),
            (ToolVerb::Run, "cargo test \\ -p claude".into())
        );
        let (_, long) = describe("Bash", json!({"command": "é".repeat(1000)}));
        assert_eq!(long.chars().count(), TARGET_CHARS + 1);
    }

    #[test]
    fn a_search_names_the_pattern_and_the_folder() {
        let in_folder = json!({"pattern": "fn main", "path": "/work/demo/src"});
        assert_eq!(describe("Grep", in_folder), (ToolVerb::Search, "fn main in src".into()));
        assert_eq!(
            describe("Glob", json!({"pattern": "*.rs", "path": "/work/demo"})),
            (ToolVerb::Search, "*.rs".into())
        );
    }

    #[test]
    fn a_tool_of_a_server_is_named_after_the_server() {
        assert_eq!(describe("mcp__forge__pull_read", json!({})), (ToolVerb::Server, "forge.pull_read".into()));
        assert_eq!(describe("mcp__app__open_in_face", json!({})), (ToolVerb::App, "app.open_in_face".into()));
        assert_eq!(describe("mcp__a_b__c__d", json!({})), (ToolVerb::Server, "a_b.c__d".into()));
    }

    #[test]
    fn an_unknown_tool_or_a_bad_input_gives_an_answer() {
        assert_eq!(describe("Brew", json!({"url": "x://y"})), (ToolVerb::Other, "x://y".into()));
        assert_eq!(describe("ToolSearch", json!({"query": "select:Cron"})), (ToolVerb::Other, "Cron".into()));
        assert_eq!(describe("Read", json!({"file_path": 3})), (ToolVerb::Read, String::new()));
        assert_eq!(describe("Bash", Value::Null), (ToolVerb::Run, String::new()));
        assert_eq!(describe("Skill", json!({"skill": "ui"})), (ToolVerb::Skill, "ui".into()));
        assert_eq!(describe("Agent", json!({"description": "Look"})), (ToolVerb::Agent, "Look".into()));
    }
}
