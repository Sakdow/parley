use crate::ASK_TOOL;
use group::Group;
use protocol::Mode;
use serde_json::{Map, Value};
use std::{ffi::OsStr, path::PathBuf};

/// The tools that write a file.
pub const WRITERS: [&str; 3] = ["Edit", "Write", "NotebookEdit"];

/// The tools that read the computer or the network, run a program or ask the user.
const ACTORS: [&str; 8] = ["Bash", "Read", "Grep", "Glob", "WebFetch", "WebSearch", "Agent", ASK_TOOL];

/// Claude Code finds the connectors of claude.ai outside the MCP configuration, so `--strict-mcp-config` keeps them.
const ISOLATED_ENV: [(&str, &str); 1] = [("ENABLE_CLAUDEAI_MCP_SERVERS", "false")];

/// Variables of a parent Claude Code. They bind the new process to the session of the parent.
const INHERITED: [&str; 9] = [
    "CLAUDECODE",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_SSE_PORT",
    "CLAUDE_EFFORT",
    "CLAUDE_PID",
];

/// How to start the process. `Default` leaves every choice to Claude Code.
#[derive(Default)]
pub struct Launch {
    pub binary: PathBuf,
    /// Where Claude works. It must exist.
    pub cwd: PathBuf,
    /// The conversation to continue. `None` starts a new one.
    pub session: Option<String>,
    /// The last message of the conversation that the process keeps. The later ones go.
    pub resume_at: Option<String>,
    /// The process continues the conversation under a new identifier, and the conversation of `session` stays.
    pub fork: bool,
    pub model: Option<String>,
    /// The value of `--effort`. `None` leaves it to Claude Code.
    pub effort: Option<&'static str>,
    pub mode: Mode,
    /// Nobody watches the session, so Claude Code refuses each tool that would ask the user.
    pub unattended: bool,
    /// A session of the app itself. Claude Code runs no hook and no MCP server of the user, and keeps nothing on the
    /// disk.
    pub isolated: bool,
    /// Settings for this process only, as in `settings.json`. `Null` adds none.
    pub settings: Value,
    /// MCP servers for this process only, as `{"mcpServers": {..}}`. `Null` adds none.
    pub mcp_config: Value,
    /// The agents that Claude can start, for this process only, as `{"name": {"description": .., "prompt": ..}}`. `Null`
    /// adds none.
    pub agents: Value,
    /// Text after the system prompt. Claude Code keeps the text of the first request, so a resumed session ignores it.
    pub system_append: Option<String>,
    /// What Claude reads between two steps, as long as a message that the user sent during the turn has no answer.
    pub unanswered: Option<String>,
    pub add_dirs: Vec<PathBuf>,
    pub denied_tools: Vec<String>,
    pub allowed_tools: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Arguments of the user. They come last, so they win.
    pub more_args: Vec<String>,
    /// The limit of memory of the process and of its commands.
    pub group: Option<Group>,
}

impl Launch {
    /// A session that only writes a text for the app: no tool, nobody to ask, and nothing of the user.
    pub fn text_only(binary: PathBuf, cwd: PathBuf) -> Self {
        let denied_tools = ACTORS.into_iter().chain(WRITERS).map(String::from).collect();
        Self { binary, cwd, unattended: true, isolated: true, denied_tools, ..Self::default() }
    }

    fn all_settings(&self) -> Value {
        if !self.isolated {
            return self.settings.clone();
        }
        let mut settings = match &self.settings {
            Value::Object(settings) => settings.clone(),
            _ => Map::new(),
        };
        settings.insert("disableAllHooks".to_owned(), true.into());
        Value::Object(settings)
    }

    /// `id` is the identifier of the conversation, new or not.
    pub(crate) fn args(&self, id: &str) -> Vec<String> {
        let mut args: Vec<String> = [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--forward-subagent-text",
            "--replay-user-messages",
            "--include-hook-events",
            "--permission-prompt-tool",
            "stdio",
            "--thinking-display",
            "summarized",
            "--permission-mode",
            if self.unattended { "dontAsk" } else { mode_name(self.mode) },
        ]
        .map(str::to_owned)
        .into();
        let mut add = |flag: &str, values: &mut dyn Iterator<Item = String>| {
            let mut values = values.peekable();
            if values.peek().is_some() {
                args.push(flag.to_owned());
                args.extend(values);
            }
        };
        let json = |value: &Value| (!value.is_null()).then(|| value.to_string());
        let settings = self.all_settings();
        let id_flag = if self.session.is_some() { "--resume" } else { "--session-id" };
        add(id_flag, &mut std::iter::once(id.to_owned()));
        add("--resume-session-at", &mut self.resume_at.iter().filter(|_| self.session.is_some()).cloned());
        add("--model", &mut self.model.iter().cloned());
        add("--effort", &mut self.effort.iter().map(|effort| effort.to_string()));
        add("--settings", &mut json(&settings).into_iter());
        add("--mcp-config", &mut json(&self.mcp_config).into_iter());
        add("--agents", &mut json(&self.agents).into_iter());
        add("--append-system-prompt", &mut self.system_append.iter().cloned());
        add("--add-dir", &mut self.add_dirs.iter().map(|dir| dir.to_string_lossy().into_owned()));
        add("--allowedTools", &mut self.allowed_tools.iter().cloned());
        add("--disallowedTools", &mut self.denied_tools.iter().cloned());
        if self.fork && self.session.is_some() {
            args.push("--fork-session".to_owned());
        }
        if self.isolated {
            args.extend(["--strict-mcp-config", "--no-session-persistence"].map(str::to_owned));
        }
        args.extend(self.more_args.iter().cloned());
        args
    }

    pub(crate) fn command(&self, id: &str) -> tokio::process::Command {
        let mut words: Vec<&OsStr> = self.group.iter().flat_map(Group::prefix).map(OsStr::new).collect();
        words.push(self.binary.as_os_str());
        let mut command = tokio::process::Command::new(words[0]);
        command.args(&words[1..]).args(self.args(id)).current_dir(&self.cwd);
        for name in INHERITED {
            command.env_remove(name);
        }
        command.envs(self.env.iter().map(|(name, value)| (name, value)));
        if self.isolated {
            command.envs(ISOLATED_ENV);
        }
        command
    }
}

pub(crate) fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Auto => "auto",
        Mode::Plan => "plan",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        args.iter().position(|a| a == flag).and_then(|at| args.get(at + 1)).map(String::as_str)
    }

    #[test]
    fn a_new_session_gets_its_identifier_and_nothing_else() {
        let args = Launch::default().args("id-1");
        assert_eq!(after(&args, "--session-id"), Some("id-1"));
        assert_eq!(after(&args, "--permission-mode"), Some("auto"));
        assert_eq!(after(&args, "--permission-prompt-tool"), Some("stdio"));
        for flag in
            ["--resume", "--model", "--effort", "--settings", "--mcp-config", "--append-system-prompt", "--add-dir"]
        {
            assert_eq!(after(&args, flag), None, "{flag}");
        }
    }

    #[test]
    fn each_choice_becomes_a_flag() {
        let launch = Launch {
            session: Some("old".into()),
            model: Some("haiku".into()),
            effort: Some("high"),
            unattended: true,
            settings: json!({"hooks": {}}),
            mcp_config: json!({"mcpServers": {}}),
            agents: json!({"reader": {"description": "Reads"}}),
            system_append: Some("Be brief.".into()),
            add_dirs: vec!["/a".into(), "/b c".into()],
            allowed_tools: vec!["mcp__app".into(), "Bash(git diff *)".into()],
            denied_tools: vec!["WebFetch".into()],
            ..Launch::default()
        };
        let args = launch.args("old");
        assert_eq!(after(&args, "--resume"), Some("old"));
        assert_eq!(after(&args, "--session-id"), None);
        assert_eq!(after(&args, "--permission-mode"), Some("dontAsk"));
        assert_eq!(after(&args, "--effort"), Some("high"));
        assert_eq!(after(&args, "--settings"), Some(r#"{"hooks":{}}"#));
        assert_eq!(after(&args, "--agents"), Some(r#"{"reader":{"description":"Reads"}}"#));
        assert!(args.iter().any(|arg| arg == "--include-hook-events"), "the thread shows the hook that it waits for");
        let text = args.join("|");
        assert!(text.contains("--add-dir|/a|/b c|--allowedTools|mcp__app|Bash(git diff *)|--disallowedTools|WebFetch"));
    }

    #[test]
    fn a_session_of_the_app_takes_no_hook_and_no_server_of_the_user() {
        let launch = Launch { settings: json!({"permissions": {}}), ..Launch::text_only("claude".into(), "/".into()) };
        let args = launch.args("id");
        let settings: Value = serde_json::from_str(after(&args, "--settings").unwrap()).unwrap();
        assert_eq!(settings, json!({"disableAllHooks": true, "permissions": {}}));
        assert!(args.contains(&"--strict-mcp-config".to_string()) && args.contains(&"--no-session-persistence".into()));
        assert_eq!(after(&args, "--permission-mode"), Some("dontAsk"));
        assert!(text_of(&args, "--disallowedTools").contains("Bash|Read") && args.contains(&"Edit".to_string()));
        let command = launch.command("id");
        let env: Vec<_> = command.as_std().get_envs().collect();
        assert!(env.contains(&(OsStr::new("ENABLE_CLAUDEAI_MCP_SERVERS"), Some(OsStr::new("false")))));

        let thread = Launch::default().args("id");
        assert!(!thread.iter().any(|arg| arg == "--strict-mcp-config" || arg == "--no-session-persistence"));
        assert_eq!(after(&thread, "--settings"), None, "a thread keeps the hooks of the user");
    }

    fn text_of(args: &[String], flag: &str) -> String {
        args.iter().skip_while(|arg| *arg != flag).skip(1).cloned().collect::<Vec<_>>().join("|")
    }

    #[test]
    fn a_conversation_resumes_at_a_message_and_can_part() {
        let launch =
            Launch { session: Some("old".into()), resume_at: Some("m2".into()), fork: true, ..Launch::default() };
        let args = launch.args("old");
        assert_eq!(after(&args, "--resume-session-at"), Some("m2"));
        assert!(args.contains(&"--fork-session".to_string()));
        let new = Launch { resume_at: Some("m2".into()), fork: true, ..Launch::default() }.args("id");
        assert!(!new.iter().any(|arg| arg == "--resume-session-at" || arg == "--fork-session"), "only a resume");
    }
}
