mod link;
mod tasks;

use crate::{Event, Launch, launch, limits, process, wire};
use anyhow::Context;
use base64::{Engine, prelude::BASE64_STANDARD};
use link::{Link, Waiting};
use protocol::{ContextFill, Limits, Mode, Timestamp, Weight};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path, process::Stdio, sync::Arc, time::Duration};
use tokio::sync::mpsc;

/// How long a stop waits for the program before it sends a signal.
const INTERRUPT_WAIT: Duration = Duration::from_secs(2);
/// How long a process has to end after a signal, before `SIGKILL`.
const SIGNAL_WAIT: Duration = Duration::from_secs(3);
/// How long a process has to end after its input closes.
const CLOSE_WAIT: Duration = Duration::from_secs(5);
const REQUEST_WAIT: Duration = Duration::from_secs(10);
/// The usage needs a call to the service and a reading of the conversations of the week.
const USAGE_WAIT: Duration = Duration::from_secs(30);
/// Remote Control registers the session with the service.
const REMOTE_WAIT: Duration = Duration::from_secs(30);
const EVENTS: usize = 256;

/// Why a request failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Claude Code is not running. Resume the session.")]
    Gone,
    #[error("Claude Code no longer waits for this answer. Send a message to continue.")]
    NotWaiting,
    #[error("Claude Code refused the request: {0}")]
    Refused(String),
    #[error("Claude Code did not answer in {} s. Try again.", .0.as_secs())]
    Silent(Duration),
}

/// What a stop did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stopped {
    /// The process waits for the next message. `cancelled` has the messages that no turn read.
    Kept { cancelled: Vec<String> },
    /// The process did not answer, so it ended. Start a session that resumes this one.
    MustResume,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// `input` replaces the input of the call. `always` is `Permission::rule`, as it is.
    Allow {
        input: Option<Value>,
        always: Option<Value>,
    },
    Deny {
        message: String,
    },
}

impl Answer {
    pub fn allow() -> Self {
        Self::Allow { input: None, always: None }
    }

    pub fn deny(message: impl Into<String>) -> Self {
        Self::Deny { message: message.into() }
    }

    fn body(self) -> Value {
        match self {
            Self::Allow { input, always } => {
                let mut body = json!({"behavior": "allow"});
                if let Some(input) = input {
                    body["updatedInput"] = input;
                }
                if let Some(rule) = always {
                    body["updatedPermissions"] = json!([rule]);
                    body["decisionClassification"] = "user_permanent".into();
                }
                body
            }
            Self::Deny { message } => json!({"behavior": "deny", "message": message}),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    /// `image/png`, `image/jpeg`, `image/gif` or `image/webp`.
    pub media_type: String,
    pub data: Vec<u8>,
}

impl Image {
    pub async fn read(path: &Path) -> anyhow::Result<Self> {
        let data =
            tokio::fs::read(path).await.with_context(|| format!("The image {} is not readable", path.display()))?;
        Self::new(data).with_context(|| format!("{} is not a PNG, JPEG, GIF or WebP image", path.display()))
    }

    /// `None` if Claude cannot read this format.
    pub fn new(data: Vec<u8>) -> Option<Self> {
        let media_type = match data.as_slice() {
            [0x89, b'P', b'N', b'G', ..] => "image/png",
            [0xff, 0xd8, 0xff, ..] => "image/jpeg",
            [b'G', b'I', b'F', b'8', ..] => "image/gif",
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
            _ => return None,
        };
        Some(Self { media_type: media_type.to_owned(), data })
    }
}

/// What fills the context, from the heaviest.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContextUsage {
    pub fill: Option<ContextFill>,
    pub weights: Vec<Weight>,
    /// The loaded tools of each MCP server, from the heaviest.
    pub servers: Vec<Weight>,
}

/// A running `claude`. All its methods take `&self`, so an `Arc` can share it. The drop ends the process and what it
/// started.
pub struct Session {
    link: Arc<Link>,
    id: String,
    pid: u32,
}

impl Session {
    /// Starts the process. It must run in a Tokio runtime. The channel closes after `Event::Exited`.
    #[tracing::instrument(skip_all, fields(resumed = launch.session.is_some(), model = launch.model, mode = ?launch.mode))]
    pub fn start(mut launch: Launch) -> anyhow::Result<(Self, mpsc::Receiver<Event>)> {
        let id = launch.session.clone().unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let mut command = launch.command(&id);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
        let lost = || {
            let (binary, cwd) = (launch.binary.display(), launch.cwd.display());
            format!("{binary} did not start in {cwd}. Check that both exist")
        };
        // The start of a group gives no error for a program that does not exist.
        anyhow::ensure!(launch.group.is_none() || launch.binary.is_file(), lost());
        let mut child = command.spawn().with_context(lost)?;
        let pid = child.id().context("Claude Code ended at once. Start it in a terminal to see why")?;
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(stdin), Some(stdout), Some(stderr)) = pipes else {
            anyhow::bail!("Claude Code has no input or output. Start the session again");
        };
        let start = match &launch.unanswered {
            Some(_) => {
                let hooks = json!({ tasks::BETWEEN_EVENT: [{"hookCallbackIds": [wire::BETWEEN]}] });
                json!({"subtype": "initialize", "hooks": hooks})
            }
            None => json!({"subtype": "initialize"}),
        };
        let (link, events) = Link::new();
        let (sender, receiver) = mpsc::channel(EVENTS);
        tokio::spawn(tasks::write(stdin, link.clone()));
        tokio::spawn(tasks::deliver(events, sender));
        let read = tokio::spawn(tasks::read(stdout, launch.cwd.clone(), link.clone(), launch.unanswered.take()));
        tokio::spawn(tasks::supervise(child, launch.group.take(), read, stderr, link.clone()));
        let session = Self { link, id, pid };
        // A process that ends at once refuses it. `Event::Exited` tells why.
        let _ = session.link.ask(start, Waiting::Start);
        tracing::info!(pid, session = session.id, "Claude Code started");
        Ok((session, receiver))
    }

    /// The identifier of the conversation. It is known before the first message.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn is_running(&self) -> bool {
        !self.link.is_gone()
    }

    /// Queues a message and returns its identifier. It never waits for the process.
    ///
    /// During a turn, Claude reads the message after the current tool. If no tool follows, the message starts the next
    /// turn. `Event::Message` tells which one. `asks`: the user waits for an answer. See `Launch::unanswered`.
    pub fn send(&self, text: &str, images: &[Image], asks: bool) -> Result<String, Error> {
        let content = if images.is_empty() {
            Value::from(text)
        } else {
            let image = |image: &Image| {
                let data = BASE64_STANDARD.encode(&image.data);
                json!({"type": "image", "source": {"type": "base64", "media_type": image.media_type, "data": data}})
            };
            // The API refuses an empty text.
            let text = (!text.trim().is_empty()).then(|| json!({"type": "text", "text": text}));
            text.into_iter().chain(images.iter().map(image)).collect()
        };
        let id = uuid::Uuid::new_v4().to_string();
        let message = json!({"role": "user", "content": content});
        let line = json!({"type": "user", "message": message, "parent_tool_use_id": null, "uuid": id});
        self.link.queue(id.clone(), &line, asks)?;
        Ok(id)
    }

    /// Stops the turn, its background tasks and the messages that wait. It passes before the messages to write.
    #[tracing::instrument(skip_all, fields(pid = self.pid))]
    pub async fn interrupt(&self) -> Result<Stopped, Error> {
        let mut cancelled = self.link.drop_messages();
        let body = json!({"subtype": "interrupt", "cancel_queued": true});
        match self.link.request(body, INTERRUPT_WAIT).await {
            Ok(reply) => {
                let ids = reply["cancelled"].as_array().into_iter().flatten().filter_map(Value::as_str);
                cancelled.extend(ids.map(str::to_owned));
                Ok(Stopped::Kept { cancelled })
            }
            Err(Error::Gone) => Err(Error::Gone),
            Err(error) => {
                tracing::warn!(%error, "the stop needs a signal");
                self.link.stopping();
                process::interrupt(self.pid);
                self.end(SIGNAL_WAIT).await;
                Ok(Stopped::MustResume)
            }
        }
    }

    /// Answers `Event::Permission`. It never waits for the process.
    pub fn answer_permission(&self, id: &str, answer: Answer) -> Result<(), Error> {
        self.link.answer(id, answer.body())
    }

    /// The usage of the plan. The model is not called.
    #[tracing::instrument(skip_all)]
    pub async fn limits(&self) -> Result<Limits, Error> {
        let reply = self.link.request(json!({"subtype": "get_usage"}), USAGE_WAIT).await?;
        Ok(limits::from_usage(&reply, Timestamp::now()))
    }

    #[tracing::instrument(skip_all)]
    pub async fn context(&self) -> Result<ContextUsage, Error> {
        let reply = self.link.request(link::context_request(), REQUEST_WAIT).await?;
        let rows = reply["categories"].as_array().into_iter().flatten().filter(|row| row["kind"] == "used");
        let mut weights: Vec<Weight> = rows
            .filter_map(|row| {
                let label = row["id"].as_str().or_else(|| row["name"].as_str())?.to_owned();
                Some(Weight { label, tokens: row["tokens"].as_u64()?.min(u32::MAX.into()) as u32 })
            })
            .collect();
        let mut servers: BTreeMap<&str, u32> = BTreeMap::new();
        for tool in reply["mcpTools"].as_array().into_iter().flatten().filter(|tool| tool["isLoaded"] == true) {
            if let (Some(server), Some(tokens)) = (tool["serverName"].as_str(), tool["tokens"].as_u64()) {
                let sum = servers.entry(server).or_default();
                *sum = sum.saturating_add(tokens.min(u32::MAX.into()) as u32);
            }
        }
        let mut servers: Vec<Weight> =
            servers.into_iter().map(|(label, tokens)| Weight { label: label.into(), tokens }).collect();
        for list in [&mut weights, &mut servers] {
            list.sort_by_key(|weight| std::cmp::Reverse(weight.tokens));
        }
        Ok(ContextUsage { fill: crate::track::Tracker::default().fill(&reply), weights, servers })
    }

    /// Applies from the next call to the model. `None` goes back to the default model.
    /// Ends a task of the background, such as a subagent. Its end comes as `TaskEnd`.
    pub async fn stop_task(&self, task: &str) -> Result<(), Error> {
        self.link.request(json!({"subtype": "stop_task", "task_id": task}), REQUEST_WAIT).await.map(drop)
    }

    pub async fn set_model(&self, model: Option<&str>) -> Result<(), Error> {
        self.link.request(json!({"subtype": "set_model", "model": model}), REQUEST_WAIT).await.map(drop)
    }

    pub async fn set_mode(&self, mode: Mode) -> Result<(), Error> {
        let wanted = launch::mode_name(mode);
        let change = json!({"subtype": "set_permission_mode", "mode": wanted});
        match self.link.request(change, REQUEST_WAIT).await?["mode"].as_str() {
            Some(actual) if actual != wanted => Err(Error::Refused(format!("the mode is {actual}"))),
            _ => Ok(()),
        }
    }

    /// Remote Control: claude.ai and the Claude app show the session and send messages to it, as the VS Code extension
    /// does. On gives the link of the session. Without a name, the service lists the session under the name of the
    /// machine and random words.
    pub async fn remote_control(&self, on: bool, name: &str) -> Result<Option<String>, Error> {
        let mut body = json!({"subtype": "remote_control", "enabled": on});
        if !name.is_empty() {
            body["name"] = name.into();
        }
        let reply = self.link.request(body, REMOTE_WAIT).await?;
        let url = reply.get("session_url").and_then(Value::as_str);
        Ok(url.filter(|url| !url.is_empty()).map(str::to_owned))
    }

    /// Changes the name of the session, also in claude.ai and in the Claude app if Remote Control is on.
    pub async fn rename(&self, title: &str) -> Result<(), Error> {
        let body = json!({"subtype": "rename_session", "title": title, "source": "host"});
        self.link.request(body, REQUEST_WAIT).await.map(drop)
    }

    /// Connects or cuts an MCP server for this session.
    pub async fn set_server(&self, name: &str, on: bool) -> Result<(), Error> {
        let body = json!({"subtype": "mcp_toggle", "serverName": name, "enabled": on});
        self.link.request(body, REQUEST_WAIT).await.map(drop)
    }

    /// Ends the process. It can finish the running turn for some seconds, so call `interrupt` before to stop it. The exit
    /// code is 1 if the last turn was stopped, so a code after `close` is not a crash.
    #[tracing::instrument(skip_all, fields(pid = self.pid))]
    pub async fn close(&self) {
        self.link.close();
        if !self.link.wait_gone(CLOSE_WAIT).await {
            self.link.stopping();
            process::terminate_group(self.pid);
            self.end(SIGNAL_WAIT).await;
        }
    }

    async fn end(&self, wait: Duration) {
        if !self.link.wait_gone(wait).await {
            let pid = self.pid;
            let _ = tokio::task::spawn_blocking(move || process::kill_tree(pid)).await;
            self.link.wait_gone(SIGNAL_WAIT).await;
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.link.close();
        if self.link.is_gone() {
            return;
        }
        self.link.stopping();
        process::terminate_group(self.pid);
        // The runtime can stop right after, so the end of the process does not depend on a task.
        let (link, pid) = (self.link.clone(), self.pid);
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            while start.elapsed() < SIGNAL_WAIT {
                if link.is_gone() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            process::kill_tree(pid);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_has_the_shape_of_the_program() {
        assert_eq!(Answer::allow().body(), json!({"behavior": "allow"}));
        let rule = json!({"type": "addRules"});
        let always = Answer::Allow { input: Some(json!({"command": "ls"})), always: Some(rule.clone()) }.body();
        assert_eq!(always["updatedInput"]["command"], "ls");
        assert_eq!(always["updatedPermissions"], json!([rule]));
        assert_eq!(Answer::deny("No.").body(), json!({"behavior": "deny", "message": "No."}));
    }

    #[test]
    fn an_image_is_known_by_its_first_bytes() {
        let kind = |data: &[u8]| Image::new(data.to_vec()).map(|image| image.media_type);
        assert_eq!(kind(b"\x89PNG\r\n").as_deref(), Some("image/png"));
        assert_eq!(kind(b"\xff\xd8\xff\xe0").as_deref(), Some("image/jpeg"));
        assert_eq!(kind(b"RIFF\0\0\0\0WEBPVP8").as_deref(), Some("image/webp"));
        assert_eq!(kind(b"GIF89a").as_deref(), Some("image/gif"));
        assert_eq!(kind(b"<svg>"), None);
    }
}
