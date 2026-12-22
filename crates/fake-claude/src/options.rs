use serde_json::{Map, Value};
use std::{collections::HashMap, fs};

/// The flags of `claude` that change what the program does. The others are accepted and ignored.
#[derive(Debug, Default)]
pub(crate) struct Options {
    pub session: Option<String>,
    pub resumed: bool,
    /// The resumed conversation goes on under a new session.
    pub fork: bool,
    pub model: String,
    pub mode: String,
    pub hooks: Map<String, Value>,
    pub denied_by_settings: Vec<String>,
    pub servers: Map<String, Value>,
    pub allowed: Vec<String>,
    pub denied: Vec<String>,
    pub partial: bool,
    /// `--replay-user-messages`: each message of the user comes back on the output.
    pub replay: bool,
    pub args: Vec<String>,
}

impl Options {
    pub fn parse(args: &[String]) -> Self {
        let mut flags: HashMap<&str, Vec<String>> = HashMap::new();
        let mut last = "";
        for arg in args {
            match arg.strip_prefix("--").map(|flag| flag.split_once('=').unwrap_or((flag, ""))) {
                Some((flag, value)) => {
                    last = flag;
                    let values = flags.entry(flag).or_default();
                    if !value.is_empty() {
                        values.push(value.to_owned());
                    }
                }
                None if arg == "-p" => {}
                None if arg == "-r" => last = "resume",
                None => flags.entry(last).or_default().push(arg.clone()),
            }
        }
        let one = |flag: &str| flags.get(flag).and_then(|values| values.first()).cloned();
        let list = |names: [&str; 2]| -> Vec<String> {
            names.iter().filter_map(|name| flags.get(name)).flatten().cloned().collect()
        };
        let settings = one("settings").map(|text| json(&text)).unwrap_or_default();
        let resumed = one("resume");
        Self {
            resumed: resumed.is_some(),
            fork: flags.contains_key("fork-session"),
            session: resumed.or_else(|| one("session-id")),
            model: one("model").unwrap_or_else(|| "claude-fake".into()),
            mode: one("permission-mode").unwrap_or_else(|| "default".into()),
            hooks: settings["hooks"].as_object().cloned().unwrap_or_default(),
            denied_by_settings: rules(&settings["permissions"]["deny"]),
            servers: list(["mcp-config", ""])
                .iter()
                .filter_map(|text| json(text)["mcpServers"].as_object().cloned())
                .flatten()
                .collect(),
            allowed: list(["allowedTools", "allowed-tools"]),
            denied: list(["disallowedTools", "disallowed-tools"]),
            partial: flags.contains_key("include-partial-messages"),
            replay: flags.contains_key("replay-user-messages"),
            args: args.to_vec(),
        }
    }
}

pub(crate) fn rules(list: &Value) -> Vec<String> {
    list.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

/// A flag takes JSON or the path of a JSON file.
fn json(text: &str) -> Value {
    let text =
        if text.trim_start().starts_with('{') { text.to_owned() } else { fs::read_to_string(text).unwrap_or_default() };
    serde_json::from_str(&text).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Options {
        Options::parse(&args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn the_flags_of_a_session() {
        let options = parse(&[
            "-p",
            "--verbose",
            "--include-partial-messages",
            "--permission-mode",
            "auto",
            "--resume",
            "s1",
            "--model=haiku",
            "--settings",
            r#"{"hooks":{"Stop":[]},"permissions":{"deny":["Edit"]}}"#,
            "--mcp-config",
            r#"{"mcpServers":{"app":{"command":"x"}}}"#,
            r#"{"mcpServers":{"b":{}}}"#,
            "--allowedTools",
            "mcp__app",
            "Bash(git *)",
            "--disallowedTools",
            "WebFetch",
        ]);
        assert!(options.resumed && options.partial);
        assert_eq!(
            (options.session.as_deref(), options.mode.as_str(), options.model.as_str()),
            (Some("s1"), "auto", "haiku")
        );
        assert!(options.hooks.contains_key("Stop"));
        assert_eq!(options.denied_by_settings, ["Edit"]);
        assert_eq!(options.servers.len(), 2);
        assert_eq!(options.allowed, ["mcp__app", "Bash(git *)"]);
        assert_eq!(options.denied, ["WebFetch"]);
    }

    #[test]
    fn a_fork_resumes_at_a_message_under_a_new_session() {
        let options = parse(&["-p", "--resume", "s1", "--resume-session-at", "m3", "--fork-session", "--verbose"]);
        assert!(options.resumed && options.fork);
        assert_eq!(options.session.as_deref(), Some("s1"));
    }

    #[test]
    fn no_flag_is_a_new_session() {
        let options = parse(&["-p"]);
        assert!(!options.resumed && !options.partial && options.session.is_none() && options.servers.is_empty());
        assert_eq!(options.mode, "default");
    }
}
