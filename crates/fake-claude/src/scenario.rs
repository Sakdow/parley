use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{ffi::OsString, fs, io};

/// What the program does for each message of the user. A message without a turn left is repeated.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scenario {
    pub turns: Vec<Turn>,
    /// `--resume` fails, as for a conversation that Claude Code deleted.
    pub lost_session: bool,
    /// The program ignores the stop, the end of its input, `SIGINT` and `SIGTERM`.
    pub stubborn: bool,
    /// What the user types in the Claude app once Remote Control is on.
    pub phone: Option<String>,
    pub sign_in: SignIn,
}

/// What `claude auth login` does.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignIn {
    #[default]
    Works,
    Fails {
        text: String,
    },
    /// The user does nothing in the browser.
    Waits,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Turn {
    /// The turn answers only a message that contains this text, even between two tools of another turn. Without it, the
    /// turns go in order.
    pub on: Option<String>,
    pub actions: Vec<Action>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Say {
        text: String,
        /// Number of pieces.
        deltas: u32,
        /// Before each piece.
        delay_ms: u64,
    },
    Think {
        text: String,
    },
    /// A call with a fixed result. Nothing runs.
    Tool {
        name: String,
        input: Value,
        output: String,
        fails: bool,
        delay_ms: u64,
    },
    /// Reads an image, with the tool `Read`. `data` is its bytes in base64.
    ReadImage {
        path: String,
        data: String,
    },
    /// Writes the file, with the tool `Write`.
    WriteFile {
        path: String,
        text: String,
    },
    /// Replaces the first `old` in the file, with the tool `Edit`.
    EditFile {
        path: String,
        old: String,
        new: String,
    },
    /// Runs the command, with the tool `Bash`.
    Run {
        command: String,
    },
    /// Calls a server of `--mcp-config`. Asks a permission if `--allowedTools` does not have the tool.
    Mcp {
        server: String,
        tool: String,
        input: Value,
    },
    /// Asks before `tool`, which is one of the five actions above. An allowed tool does not ask.
    Ask {
        tool: Box<Action>,
        allow: Vec<Action>,
        deny: Vec<Action>,
    },
    /// Asks the user to choose, with the tool `AskUserQuestion`.
    Question {
        text: String,
        choices: Vec<String>,
        many: bool,
    },
    /// A subagent. In the background, it works after the end of the turn, then Claude starts a turn with `then`.
    Agent {
        label: String,
        background: bool,
        actions: Vec<Action>,
        then: Vec<Action>,
    },
    /// A command that goes on for `ms` after the end of the turn, then Claude starts a turn with `then`.
    Watch {
        command: String,
        ms: u64,
        then: Vec<Action>,
    },
    /// Runs the hooks of an event with these fields, such as `InstructionsLoaded`.
    Hook {
        event: String,
        fields: Value,
    },
    /// Percents of the two windows of the plan.
    Limits {
        five_hours: f64,
        week: f64,
    },
    /// The credits of the account pay, because the plan has nothing left. The amounts are in cents.
    Credits {
        used: u64,
        max: u64,
    },
    /// Sends a message as it is.
    Raw {
        json: Value,
    },
    Wait {
        ms: u64,
    },
    /// Waits for the stop.
    Hang,
    /// Ends the turn because the login does not work any more.
    SignedOut,
    /// Ends the turn because the plan has nothing left for this time.
    Limited {
        secs: i64,
    },
    /// Ends the turn with an error of the service.
    Fail {
        text: String,
    },
    /// Takes this memory and keeps it.
    Fill {
        megabytes: usize,
    },
    /// Ends the process.
    Crash {
        code: i32,
        stderr: String,
    },
}

pub fn tool(name: &str, input: Value, output: &str) -> Action {
    Action::Tool { name: name.into(), input, output: output.into(), fails: false, delay_ms: 0 }
}

pub fn write_file(path: &str, text: &str) -> Action {
    Action::WriteFile { path: path.into(), text: text.into() }
}

pub fn edit_file(path: &str, old: &str, new: &str) -> Action {
    Action::EditFile { path: path.into(), old: old.into(), new: new.into() }
}

pub fn run(command: &str) -> Action {
    Action::Run { command: command.into() }
}

pub fn mcp(server: &str, tool: &str, input: Value) -> Action {
    Action::Mcp { server: server.into(), tool: tool.into(), input }
}

impl Scenario {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn turn(mut self, turn: Turn) -> Self {
        self.turns.push(turn);
        self
    }

    pub fn lost_session(mut self) -> Self {
        self.lost_session = true;
        self
    }

    pub fn stubborn(mut self) -> Self {
        self.stubborn = true;
        self
    }

    pub fn phone(mut self, text: &str) -> Self {
        self.phone = Some(text.to_owned());
        self
    }

    pub fn sign_in(mut self, sign_in: SignIn) -> Self {
        self.sign_in = sign_in;
        self
    }

    pub fn read(path: OsString) -> io::Result<Self> {
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    }

    /// The actions for a message that starts a turn. Each turn serves once.
    pub(crate) fn pick(&mut self, message: &str) -> Vec<Action> {
        if let Some(actions) = self.pick_named(message) {
            return actions;
        }
        match self.turns.iter().position(|turn| turn.on.is_none()) {
            Some(at) => self.turns.remove(at).actions,
            None => vec![Action::Say { text: message.to_owned(), deltas: 4, delay_ms: 5 }],
        }
    }

    /// The actions for a message that comes during a turn. It never takes a turn that waits for its place.
    pub(crate) fn pick_named(&mut self, message: &str) -> Option<Vec<Action>> {
        let at = self.turns.iter().position(|t| t.on.as_deref().is_some_and(|on| message.contains(on)))?;
        Some(self.turns.remove(at).actions)
    }
}

impl Turn {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on(text: &str) -> Self {
        Self { on: Some(text.into()), actions: Vec::new() }
    }

    pub fn then(mut self, action: Action) -> Self {
        self.actions.push(action);
        self
    }

    pub fn say(self, text: &str) -> Self {
        self.stream(text, 3, 0)
    }

    pub fn stream(self, text: &str, deltas: u32, delay_ms: u64) -> Self {
        self.then(Action::Say { text: text.into(), deltas, delay_ms })
    }

    pub fn think(self, text: &str) -> Self {
        self.then(Action::Think { text: text.into() })
    }

    pub fn tool(self, name: &str, input: Value, output: &str) -> Self {
        self.then(tool(name, input, output))
    }

    pub fn read_image(self, path: &str, data: &str) -> Self {
        self.then(Action::ReadImage { path: path.into(), data: data.into() })
    }

    pub fn write_file(self, path: &str, text: &str) -> Self {
        self.then(write_file(path, text))
    }

    pub fn edit_file(self, path: &str, old: &str, new: &str) -> Self {
        self.then(edit_file(path, old, new))
    }

    pub fn run(self, command: &str) -> Self {
        self.then(run(command))
    }

    pub fn mcp(self, server: &str, tool: &str, input: Value) -> Self {
        self.then(mcp(server, tool, input))
    }

    /// Asks before `tool`. The two closures give what comes after each answer.
    pub fn ask(self, tool: Action, allow: impl Fn(Turn) -> Turn, deny: impl Fn(Turn) -> Turn) -> Self {
        let [allow, deny] = [allow(Turn::new()).actions, deny(Turn::new()).actions];
        self.then(Action::Ask { tool: Box::new(tool), allow, deny })
    }

    pub fn question(self, text: &str, choices: &[&str]) -> Self {
        let choices = choices.iter().map(|choice| (*choice).to_owned()).collect();
        self.then(Action::Question { text: text.into(), choices, many: false })
    }

    pub fn agent(self, label: &str, work: impl Fn(Turn) -> Turn) -> Self {
        let actions = work(Turn::new()).actions;
        self.then(Action::Agent { label: label.into(), background: false, actions, then: Vec::new() })
    }

    pub fn background(self, label: &str, work: impl Fn(Turn) -> Turn, then: impl Fn(Turn) -> Turn) -> Self {
        let [actions, then] = [work(Turn::new()).actions, then(Turn::new()).actions];
        self.then(Action::Agent { label: label.into(), background: true, actions, then })
    }

    pub fn watch(self, command: &str, ms: u64, then: impl Fn(Turn) -> Turn) -> Self {
        let then = then(Turn::new()).actions;
        self.then(Action::Watch { command: command.into(), ms, then })
    }

    /// `reason` is `session_start` or `nested_traversal`. `trigger` is the file that Claude read.
    pub fn instructions(self, path: &str, reason: &str, trigger: Option<&str>) -> Self {
        let mut fields = json!({"file_path": path, "memory_type": "Project", "load_reason": reason});
        if let Some(trigger) = trigger {
            fields["trigger_file_path"] = trigger.into();
        }
        self.then(Action::Hook { event: "InstructionsLoaded".into(), fields })
    }

    pub fn limits(self, five_hours: f64, week: f64) -> Self {
        self.then(Action::Limits { five_hours, week })
    }

    pub fn credits(self, used: u64, max: u64) -> Self {
        self.then(Action::Credits { used, max })
    }

    pub fn limited(self, secs: i64) -> Self {
        self.then(Action::Limited { secs })
    }

    pub fn fill(self, megabytes: usize) -> Self {
        self.then(Action::Fill { megabytes })
    }

    pub fn raw(self, json: Value) -> Self {
        self.then(Action::Raw { json })
    }

    pub fn wait(self, ms: u64) -> Self {
        self.then(Action::Wait { ms })
    }

    pub fn hang(self) -> Self {
        self.then(Action::Hang)
    }

    pub fn signed_out(self) -> Self {
        self.then(Action::SignedOut)
    }

    pub fn fail(self, text: &str) -> Self {
        self.then(Action::Fail { text: text.into() })
    }

    pub fn crash(self, code: i32, stderr: &str) -> Self {
        self.then(Action::Crash { code, stderr: stderr.into() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(actions: &[Action]) -> &str {
        match actions {
            [Action::Say { text, .. }] => text,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_turns_go_in_order_except_the_named_ones() {
        let mut scenario =
            Scenario::new().turn(Turn::new().say("one")).turn(Turn::on("cat").say("meow")).turn(Turn::new().say("two"));
        assert_eq!(said(&scenario.pick("my cat")), "meow");
        assert_eq!(said(&scenario.pick("a")), "one");
        assert_eq!(said(&scenario.pick("another cat")), "two");
        assert_eq!(said(&scenario.pick("echo")), "echo");
    }

    #[test]
    fn a_scenario_goes_through_json() {
        let scenario = Scenario::new().stubborn().turn(
            Turn::new()
                .think("hm")
                .ask(run("ls"), |t| t.say("yes"), |t| t.say("no"))
                .background("look", |t| t.tool("Read", json!({}), ""), |t| t.say("done"))
                .instructions("/a/CLAUDE.md", "nested_traversal", Some("/a/b.rs"))
                .hang(),
        );
        let text = serde_json::to_string(&scenario).unwrap();
        assert_eq!(serde_json::from_str::<Scenario>(&text).unwrap(), scenario);
        let short: Scenario = serde_json::from_str(r#"{"turns":[{"actions":["hang"]}]}"#).unwrap();
        assert_eq!(short.turns[0].actions, [Action::Hang]);
    }
}
