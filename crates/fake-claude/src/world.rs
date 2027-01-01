//! What the threads share: the output, the messages of the user, the answers and the choices of the session.

use crate::{LOG_VAR, VERSION, hooks, mcp::Server, options::Options, scenario::Action};
use rustix::process::{Pid, Signal, kill_process_group};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::File,
    io::{Write, stdout},
    path::PathBuf,
    sync::{
        Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const TOOLS: [&str; 8] = ["Agent", "AskUserQuestion", "Bash", "Edit", "Read", "Skill", "WebFetch", "Write"];

/// The start of 2030.
const FIRST_RESET: i64 = 1_893_474_000;
pub(crate) const WEEK_RESET: i64 = 1_893_974_400;

pub(crate) struct World {
    pub options: Options,
    pub stubborn: bool,
    pub phone: Option<String>,
    pub session: String,
    pub cwd: PathBuf,
    pub servers: Mutex<Vec<Server>>,
    state: Mutex<State>,
    changed: Condvar,
    log: Option<File>,
    last: AtomicU64,
}

#[derive(Default)]
pub(crate) struct State {
    pub messages: VecDeque<Message>,
    /// What Claude does alone after a background task.
    pub wakeups: VecDeque<Vec<Action>>,
    /// The answers to the permissions, by request.
    pub answers: HashMap<String, Value>,
    pub tasks: Vec<Value>,
    /// The tasks that `stop_task` ended. Their agents stop before their next action.
    pub stopped_tasks: HashSet<String>,
    /// The process groups of the commands that run.
    pub commands: HashSet<u32>,
    /// Number of stops. What started before the last one must end.
    pub stops: u64,
    pub closed: bool,
    /// `SIGINT` came.
    pub interrupted: bool,
    pub turns: u64,
    pub mode: String,
    pub model: String,
    pub allowed: Vec<String>,
    /// From the settings. `apply_flag_settings` replaces them.
    pub denied: Vec<String>,
    pub servers_off: HashSet<String>,
    /// The callback of the client between two steps.
    pub between: Option<String>,
    pub limits: [f64; 2],
    /// When the first limit starts again, in seconds.
    pub resets: i64,
    /// What the account paid this month and its maximum, in cents.
    pub credits: Option<[u64; 2]>,
    pub tokens: u64,
}

impl State {
    /// The first limit starts again from zero when its time is over.
    pub fn first_limit(&self) -> (f64, i64) {
        if self.resets > jiff::Timestamp::now().as_second() { (self.limits[0], self.resets) } else { (0., FIRST_RESET) }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Message {
    pub id: Option<String>,
    pub text: String,
}

pub(crate) enum Next {
    Message(Message),
    Wake(Vec<Action>),
}

/// The user stopped the turn, or the input is closed.
#[derive(Debug)]
pub(crate) struct Stopped;

impl World {
    pub fn new(options: Options, stubborn: bool) -> Self {
        let state = State {
            mode: options.mode.clone(),
            model: options.model.clone(),
            allowed: options.allowed.clone(),
            denied: options.denied_by_settings.clone(),
            limits: [12.0, 34.0],
            resets: FIRST_RESET,
            tokens: 20_000,
            ..State::default()
        };
        let log = std::env::var_os(LOG_VAR).and_then(|path| File::options().create(true).append(true).open(path).ok());
        let mut world = Self {
            session: options.session.clone().unwrap_or_default(),
            cwd: std::env::current_dir().unwrap_or_default(),
            servers: Mutex::default(),
            state: Mutex::new(state),
            changed: Condvar::new(),
            last: AtomicU64::new(0),
            options,
            stubborn,
            phone: None,
            log,
        };
        if world.session.is_empty() || world.options.fork {
            world.session = world.uuid();
        }
        world
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let changed = change(&mut self.state());
        self.changed.notify_all();
        changed
    }

    /// Waits until `ready` gives a value. `None` after `limit`.
    pub fn wait<T>(
        &self,
        stops: u64,
        limit: Option<Duration>,
        mut ready: impl FnMut(&mut State) -> Option<T>,
    ) -> Result<Option<T>, Stopped> {
        let start = Instant::now();
        let mut state = self.state();
        loop {
            if state.stops != stops {
                return Err(Stopped);
            }
            if let Some(value) = ready(&mut state) {
                return Ok(Some(value));
            }
            let left = match limit {
                Some(limit) => match limit.checked_sub(start.elapsed()).filter(|left| !left.is_zero()) {
                    Some(left) => left,
                    None => return Ok(None),
                },
                None if state.closed => return Err(Stopped),
                None => Duration::from_secs(60),
            };
            state = self.changed.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    pub fn sleep(&self, stops: u64, ms: u64) -> Result<(), Stopped> {
        self.wait(stops, Some(Duration::from_millis(ms)), |_| None::<()>).map(drop)
    }

    /// What starts the next turn, with the number of stops before it. `None` at the end of the input.
    pub fn next(&self) -> Option<(Next, u64)> {
        let mut state = self.state();
        loop {
            if let Some(message) = state.messages.pop_front() {
                return Some((Next::Message(message), state.stops));
            }
            if state.closed {
                return None;
            }
            if let Some(actions) = state.wakeups.pop_front() {
                return Some((Next::Wake(actions), state.stops));
            }
            state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// The process is in the identifiers, so two sessions never share one.
    pub fn id(&self, kind: &str) -> String {
        format!("{kind}_{}_{:04}", std::process::id(), self.number())
    }

    pub fn uuid(&self) -> String {
        format!("{:08x}-0000-4000-8000-{:012}", std::process::id(), self.number())
    }

    fn number(&self) -> u64 {
        self.last.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Adds the fields that all the messages have.
    pub fn emit(&self, mut message: Value) {
        message["session_id"] = self.session.as_str().into();
        message["uuid"] = self.uuid().into();
        self.send(&message);
    }

    pub fn send(&self, message: &Value) {
        let mut out = stdout().lock();
        if writeln!(out, "{message}").and_then(|()| out.flush()).is_err() {
            std::process::exit(1);
        }
    }

    pub fn lifecycle(&self, message: &Option<String>, state: &str) {
        if let Some(id) = message {
            self.emit(json!({"type": "command_lifecycle", "command_uuid": id, "state": state}));
        }
    }

    pub fn show_tasks(&self) {
        let tasks = self.state().tasks.clone();
        self.emit(json!({"type": "system", "subtype": "background_tasks_changed", "tasks": tasks}));
    }

    /// Tells the two limits of the plan. `info` has the rest of the event.
    pub fn show_limits(&self, mut info: Value) {
        let window = |percent: f64, resets: i64| json!({"utilization": percent / 100., "resetsAt": resets});
        let (first, week) = {
            let state = self.state();
            (window(state.limits[0], state.resets), window(state.limits[1], WEEK_RESET))
        };
        info["rateLimitType"] = "five_hour".into();
        info["unifiedWindows"] = json!({"five_hour": first, "seven_day": week});
        self.emit(json!({"type": "rate_limit_event", "rate_limit_info": info}));
    }

    pub fn log(&self, entry: &Value) {
        if let Some(mut log) = self.log.as_ref() {
            // One write for the line, because two sessions can share the file.
            let _ = log.write_all(format!("{entry}\n").as_bytes());
        }
    }

    /// Runs the hooks of an event and gives their answers. The fields that all the events have are added.
    pub fn hook(&self, event: &str, mut fields: Value) -> Vec<Value> {
        let subject = ["tool_name", "load_reason", "source"].iter().find_map(|key| fields[*key].as_str());
        let subject = subject.unwrap_or_default().to_owned();
        fields["session_id"] = self.session.as_str().into();
        fields["transcript_path"] = self.cwd.join("transcript.jsonl").to_string_lossy().into();
        fields["cwd"] = self.cwd.to_string_lossy().into();
        fields["hook_event_name"] = event.into();
        fields["permission_mode"] = self.state().mode.as_str().into();
        hooks::run(&self.options.hooks, event, &subject, &fields)
    }

    pub fn init(&self, messages: &[String]) {
        let (mode, model, denied, off) = {
            let state = self.state();
            (state.mode.clone(), state.model.clone(), state.denied.clone(), state.servers_off.clone())
        };
        let servers = self.servers.lock().unwrap_or_else(PoisonError::into_inner);
        let on = |server: &&Server| !off.contains(&server.name);
        let tools =
            servers.iter().filter(on).flat_map(|s| s.tools.iter().map(|tool| format!("mcp__{}__{tool}", s.name)));
        let hidden = |tool: &String| !denied.contains(tool) && !self.options.denied.contains(tool);
        let tools: Vec<String> = TOOLS.map(str::to_owned).into_iter().chain(tools).filter(hidden).collect();
        let status = |server: &Server| if on(&server) { server.status() } else { "disabled" };
        let servers: Vec<Value> =
            servers.iter().map(|s| json!({"name": s.name, "status": status(s), "source": "dynamic"})).collect();
        let mut init = json!({
            "type": "system", "subtype": "init", "cwd": self.cwd, "tools": tools, "mcp_servers": servers,
            "model": model, "permissionMode": mode, "slash_commands": ["compact", "clear", "code-review"],
            "skills": ["code-review"], "agents": ["Explore", "general-purpose", "Plan"], "plugins": [],
            "apiKeySource": "none", "claude_code_version": VERSION, "output_style": "default",
            "capabilities": ["interrupt_receipt_v1", "interrupt_cancel_queued_v1", "msg_lifecycle_v1"],
        });
        if !messages.is_empty() {
            init["user_message_uuids"] = messages.into();
        }
        self.emit(init);
    }

    pub fn end_commands(&self) {
        for pid in self.state().commands.drain() {
            end_group(pid);
        }
    }
}

pub(crate) fn end_group(pid: u32) {
    if let Some(pid) = i32::try_from(pid).ok().filter(|pid| *pid > 1).and_then(Pid::from_raw) {
        let _ = kill_process_group(pid, Signal::KILL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn a_stop_ends_what_started_before_it() {
        let world = World::new(Options::default(), false);
        assert!(world.sleep(0, 1).is_ok());
        thread::scope(|scope| {
            let waiting = scope.spawn(|| world.wait(0, None, |state| state.answers.remove("never")));
            world.change(|state| state.stops += 1);
            assert!(waiting.join().unwrap().is_err());
        });
        assert!(world.sleep(0, 1).is_err());
        assert!(world.sleep(1, 1).is_ok());
    }

    #[test]
    fn a_message_passes_before_a_wakeup_and_the_end_comes_last() {
        let world = World::new(Options::default(), false);
        world.change(|state| {
            state.wakeups.push_back(Vec::new());
            state.messages.push_back(Message { id: None, text: "hi".into() });
        });
        assert!(matches!(world.next(), Some((Next::Message(_), 0))));
        assert!(matches!(world.next(), Some((Next::Wake(_), 0))));
        world.change(|state| state.closed = true);
        assert!(world.next().is_none());
    }

    #[test]
    fn an_identifier_is_never_given_twice() {
        let world = World::new(Options::default(), false);
        assert_ne!(world.id("toolu"), world.id("toolu"));
        assert_eq!(world.uuid().len(), 36);
    }
}
