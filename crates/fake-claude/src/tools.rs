//! What a call is and what it does.

use crate::{
    scenario::Action,
    world::{Stopped, World, end_group},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Seek},
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    sync::PoisonError,
};

const POLL_MS: u64 = 4;

pub(crate) struct Call {
    /// The id of its `tool_use`, once the call starts.
    pub id: String,
    pub name: String,
    /// A hook or an answer can change it before the call runs.
    pub input: Value,
    pub effect: Effect,
}

pub(crate) enum Effect {
    Fixed { content: Value, fails: bool, delay_ms: u64 },
    Write,
    Edit,
    Bash,
    Mcp { server: String, tool: String },
    Question,
    Agent { label: String, background: bool, actions: Vec<Action>, then: Vec<Action> },
}

pub(crate) struct Output {
    pub content: Value,
    pub fails: bool,
}

impl Output {
    pub fn text(text: impl Into<String>) -> Self {
        Self { content: Value::String(text.into()), fails: false }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self { content: Value::String(text.into()), fails: true }
    }
}

impl Call {
    /// `None` if the action is not a call.
    pub fn new(action: Action, cwd: &Path) -> Option<Self> {
        let full = |path: &str| cwd.join(path).to_string_lossy().into_owned();
        let call = |name: &str, input: Value, effect: Effect| {
            Some(Self { id: String::new(), name: name.to_owned(), input, effect })
        };
        match action {
            Action::Tool { name, input, output, fails, delay_ms } => {
                call(&name, input, Effect::Fixed { content: output.into(), fails, delay_ms })
            }
            Action::ReadImage { path, data } => {
                let source = json!({"type": "base64", "media_type": "image/png", "data": data});
                let content = json!([{"type": "image", "source": source}]);
                call("Read", json!({"file_path": full(&path)}), Effect::Fixed { content, fails: false, delay_ms: 0 })
            }
            Action::WriteFile { path, text } => {
                call("Write", json!({"file_path": full(&path), "content": text}), Effect::Write)
            }
            Action::EditFile { path, old, new } => {
                let input = json!({"file_path": full(&path), "old_string": old, "new_string": new});
                call("Edit", input, Effect::Edit)
            }
            Action::Run { command } => {
                let description = format!("Run {command}");
                call("Bash", json!({"command": command, "description": description}), Effect::Bash)
            }
            Action::Mcp { server, tool, input } => {
                call(&format!("mcp__{server}__{tool}"), input, Effect::Mcp { server, tool })
            }
            Action::Question { text, choices, many } => {
                let options: Vec<_> = choices.iter().map(|c| json!({"label": c, "description": ""})).collect();
                let question = json!({"question": text, "header": "Choice", "options": options, "multiSelect": many});
                call("AskUserQuestion", json!({"questions": [question]}), Effect::Question)
            }
            Action::Agent { label, background, actions, then } => {
                let input = json!({"description": label, "prompt": label, "subagent_type": "general-purpose",
                                   "run_in_background": background});
                call("Agent", input, Effect::Agent { label, background, actions, then })
            }
            Action::Watch { command, ms, then } => {
                let label = format!("Run {command}");
                let input = json!({"command": command, "description": label, "run_in_background": true});
                let actions = vec![Action::Wait { ms }];
                call("Bash", input, Effect::Agent { label, background: true, actions, then })
            }
            _ => None,
        }
    }

    fn field(&self, name: &str) -> &str {
        self.input[name].as_str().unwrap_or_default()
    }

    /// What a rule such as `Bash(git *)` compares.
    fn subject(&self) -> &str {
        if self.name == "Bash" { self.field("command") } else { self.field("file_path") }
    }

    pub fn matches(&self, rules: &[String]) -> bool {
        rules.iter().any(|rule| match rule.strip_suffix(')').and_then(|rule| rule.split_once('(')) {
            Some((name, content)) => {
                let start = content.strip_suffix(":*").or_else(|| content.strip_suffix('*'));
                let fits = start.map_or(content == self.subject(), |start| self.subject().starts_with(start));
                name == self.name && fits
            }
            None => {
                *rule == self.name || self.name.strip_prefix(rule.as_str()).is_some_and(|end| end.starts_with("__"))
            }
        })
    }

    pub fn writes(&self) -> bool {
        matches!(self.effect, Effect::Write | Effect::Edit)
    }

    pub fn rule(&self) -> Value {
        let mut rule = json!({"toolName": self.name});
        if self.name == "Bash" {
            rule["ruleContent"] = self.field("command").into();
        }
        json!([{"type": "addRules", "rules": [rule], "behavior": "allow", "destination": "localSettings"}])
    }

    pub fn run(&self, world: &World, stops: u64) -> Result<Output, Stopped> {
        Ok(match &self.effect {
            Effect::Fixed { content, fails, delay_ms } => {
                world.sleep(stops, *delay_ms)?;
                Output { content: content.clone(), fails: *fails }
            }
            Effect::Write => self.write(),
            Effect::Edit => self.edit(),
            Effect::Bash => return self.bash(world, stops),
            Effect::Mcp { server, tool } => {
                if world.state().servers_off.contains(server) {
                    return Ok(Output::error(format!("The server {server} is disabled")));
                }
                let mut servers = world.servers.lock().unwrap_or_else(PoisonError::into_inner);
                match servers
                    .iter_mut()
                    .find(|one| one.name == *server)
                    .map(|one| one.call(tool, &self.input, &self.id))
                {
                    Some(Ok(content)) => {
                        world.log(&json!({ "tool": tool, "answer": content }));
                        Output { content, fails: false }
                    }
                    Some(Err(error)) => Output::error(error),
                    None => Output::error(format!("No such tool available: {}", self.name)),
                }
            }
            Effect::Question => {
                let answers = self.input["answers"].as_object().into_iter().flatten();
                let pairs: Vec<_> =
                    answers.map(|(q, a)| format!("\"{q}\"=\"{}\"", a.as_str().unwrap_or_default())).collect();
                Output::text(format!(
                    "Your questions have been answered: {}. You can now continue with these answers in mind.",
                    pairs.join(", ")
                ))
            }
            Effect::Agent { .. } => Output::error("The subagent did not run"),
        })
    }

    fn write(&self) -> Output {
        let path = Path::new(self.field("file_path"));
        let folder = path.parent().map_or(Ok(()), fs::create_dir_all);
        match folder.and_then(|()| fs::write(path, self.field("content"))) {
            Ok(()) => Output::text(format!("File created successfully at: {}", path.display())),
            Err(error) => Output::error(error.to_string()),
        }
    }

    fn edit(&self) -> Output {
        let path = Path::new(self.field("file_path"));
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => return Output::error(error.to_string()),
        };
        let old = self.field("old_string");
        if !text.contains(old) {
            return Output::error(format!("String to replace not found in file.\nString: {old}"));
        }
        match fs::write(path, text.replacen(old, self.field("new_string"), 1)) {
            Ok(()) => Output::text(format!("The file {} has been updated successfully.", path.display())),
            Err(error) => Output::error(error.to_string()),
        }
    }

    /// The command runs in a process group of its own, as in the real program.
    fn bash(&self, world: &World, stops: u64) -> Result<Output, Stopped> {
        let started = tempfile::tempfile().and_then(|file| {
            let mut command = Command::new("sh");
            command.args(["-c", self.field("command")]).current_dir(&world.cwd).process_group(0).stdin(Stdio::null());
            let child = command.stdout(file.try_clone()?).stderr(file.try_clone()?).spawn()?;
            Ok((file, child))
        });
        let (mut file, mut child) = match started {
            Ok(started) => started,
            Err(error) => return Ok(Output::error(error.to_string())),
        };
        let pid = child.id();
        world.change(|state| state.commands.insert(pid));
        let ended = loop {
            match child.try_wait() {
                Ok(None) => {}
                Ok(Some(status)) => break Ok(status.code()),
                Err(_) => break Ok(None),
            }
            if world.sleep(stops, POLL_MS).is_err() {
                end_group(pid);
                let _ = child.wait();
                break Err(Stopped);
            }
        };
        world.change(|state| state.commands.remove(&pid));
        let code = ended?;
        let mut bytes = Vec::new();
        let _ = file.rewind().and_then(|()| file.read_to_end(&mut bytes));
        let text = String::from_utf8_lossy(&bytes).trim_end().to_owned();
        Ok(match code {
            Some(0) if text.is_empty() => Output::text("(Bash completed with no output)"),
            Some(0) => Output::text(text),
            code => Output::error(format!("Exit code {}\n{text}", code.unwrap_or(137))),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{options::Options, scenario};

    fn call(action: Action, cwd: &Path) -> Call {
        Call::new(action, cwd).unwrap()
    }

    fn output(call: &Call) -> (String, bool) {
        let world = World::new(Options::default(), false);
        let output = call.run(&world, 0).unwrap();
        (output.content.as_str().unwrap().to_owned(), output.fails)
    }

    #[test]
    fn a_rule_names_a_tool_a_server_or_a_command() {
        let rules = |list: &[&str]| list.iter().map(|rule| (*rule).to_owned()).collect::<Vec<_>>();
        let git = call(scenario::run("git diff -w"), Path::new("/"));
        for rule in ["Bash", "Bash(git diff -w)", "Bash(git *)", "Bash(git diff:*)"] {
            assert!(git.matches(&rules(&[rule])), "{rule}");
        }
        assert!(!git.matches(&rules(&["Bash(git diff)", "Edit", "Bas"])));
        let show = call(scenario::mcp("app", "show", json!({})), Path::new("/"));
        assert!(show.matches(&rules(&["mcp__app"])) && show.matches(&rules(&["mcp__app__show"])));
        assert!(!show.matches(&rules(&["mcp__ap"])));
    }

    #[test]
    fn the_files_really_change() {
        let dir = tempfile::tempdir().unwrap();
        let written = call(scenario::write_file("src/a.txt", "one two"), dir.path());
        assert!(!output(&written).1);
        assert!(!output(&call(scenario::edit_file("src/a.txt", "two", "three"), dir.path())).1);
        assert_eq!(fs::read_to_string(dir.path().join("src/a.txt")).unwrap(), "one three");
        assert!(output(&call(scenario::edit_file("src/a.txt", "four", ""), dir.path())).1);
        assert!(output(&call(scenario::edit_file("none.txt", "a", "b"), dir.path())).1);
    }

    #[test]
    fn a_command_gives_its_output_and_its_code() {
        let run = |command| output(&call(scenario::run(command), Path::new("/")));
        assert_eq!(run("echo one; echo two >&2"), ("one\ntwo".into(), false));
        assert_eq!(run("true"), ("(Bash completed with no output)".into(), false));
        assert_eq!(run("echo bad; exit 3"), ("Exit code 3\nbad".into(), true));
    }

    #[test]
    fn a_stop_ends_the_command() {
        let world = World::new(Options::default(), false);
        let slow = call(scenario::run("sleep 30"), Path::new("/"));
        std::thread::scope(|scope| {
            let running = scope.spawn(|| slow.run(&world, 0));
            while world.state().commands.is_empty() {
                std::thread::yield_now();
            }
            world.change(|state| state.stops += 1);
            assert!(running.join().unwrap().is_err());
        });
        assert!(world.state().commands.is_empty());
    }
}
