use crate::*;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, BufRead, Write};

/// The engine refuses a window that speaks another version.
pub const VERSION: u32 = 1;

/// One JSON object for each line, from a window or from the bridge to the engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToEngine {
    Hello {
        version: u32,
        client: ClientKind,
    },
    /// The changes after `seq`, then all the new ones.
    Follow {
        seq: u64,
    },
    Command {
        id: CommandId,
        command: Command,
    },
    Query {
        id: RequestId,
        query: Query,
    },
    /// A hook or a tool call of Claude Code, sent by the bridge.
    Bridge {
        id: RequestId,
        thread: ThreadId,
        call: BridgeCall,
    },
    /// A window of this client is in front of the user, or no window is. The engine sends no desktop notification to a
    /// user who looks at the app.
    Focus {
        active: bool,
    },
    /// The number of windows that this client has open. A client counts as one window until it says.
    Windows {
        count: u32,
    },
    /// The memory of the window process, each minute.
    Memory {
        memory: ProcessMemory,
    },
    /// The engine also accepts it from a client of another version.
    Shutdown {
        /// Waits for the end of the turns that run.
        when_idle: bool,
        /// The build of the window that takes the data after this engine. The windows of the engine say it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    Window,
    Bridge,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BridgeCall {
    Hook {
        event: String,
        payload: serde_json::Value,
    },
    Tool {
        name: String,
        input: serde_json::Value,
    },
    /// The tools that the thread can call now.
    Tools,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromEngine {
    Welcome {
        version: u32,
        engine: String,
        pid: u32,
    },
    Ack {
        id: CommandId,
        result: Result<(), Refusal>,
    },
    Reply {
        id: RequestId,
        result: Result<Reply, Refusal>,
    },
    BridgeReply {
        id: RequestId,
        result: Result<serde_json::Value, Refusal>,
    },
    /// Changes of one transaction. They apply together.
    Changes {
        seq: u64,
        changes: Vec<Change>,
    },
    Live(Live),
    /// The journal does not go back to the requested position. Ask for a snapshot.
    Behind,
}

pub fn encode<T: Serialize>(frame: &T) -> Vec<u8> {
    let mut line = serde_json::to_vec(frame).expect("a frame always serializes");
    line.push(b'\n');
    line
}

pub fn decode<T: DeserializeOwned>(line: &[u8]) -> serde_json::Result<T> {
    serde_json::from_slice(line)
}

pub fn write<T: Serialize>(out: &mut impl Write, frame: &T) -> io::Result<()> {
    out.write_all(&encode(frame))?;
    out.flush()
}

/// `None` at the end of the stream.
pub fn read<T: DeserializeOwned>(input: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<Option<T>> {
    line.clear();
    if input.read_until(b'\n', line)? == 0 {
        return Ok(None);
    }
    let frame = decode(line).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e));
    if line.capacity() > KEPT_BUFFER {
        *line = Vec::new();
    }
    frame
}

/// The buffer that `read` keeps between two frames. One long frame, such as the diff of a whole repository, gives
/// its memory back.
const KEPT_BUFFER: usize = 1 << 20;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    fn round_trip<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(frame: T) {
        let line = encode(&frame);
        assert_eq!(line.iter().filter(|b| **b == b'\n').count(), 1, "a frame is one line");
        assert_eq!(decode::<T>(&line).unwrap(), frame);
    }

    #[test]
    fn frames_survive_the_wire() {
        let thread = fixtures::thread("a");
        round_trip(ToEngine::Hello { version: VERSION, client: ClientKind::Window });
        round_trip(ToEngine::Command {
            id: "c".into(),
            command: Command::Send(Outgoing {
                thread: thread.id.clone(),
                turn: "t".into(),
                text: "two\nlines".into(),
                attachments: vec![Attachment::Skill { name: "run".into() }],
                when: SendWhen::Now,
            }),
        });
        round_trip(FromEngine::Ack {
            id: "c".into(),
            result: Err(Refusal::new(RefusalCode::Expired, "the turn ended")),
        });
        round_trip(FromEngine::Changes {
            seq: 4,
            changes: vec![
                Change::Thread(thread.clone()),
                Change::Decision(fixtures::decision("d", &thread)),
                Change::Pull(Box::new(fixtures::pull("p"))),
                Change::ThreadGone("z".into()),
                Change::TurnGone("z".into(), "t".into()),
                Change::Template(
                    "k".into(),
                    ObjectiveTemplate {
                        key: "k".into(),
                        title: "T".into(),
                        detail: String::new(),
                        builtin: false,
                        changed: false,
                        uses: 0,
                    },
                ),
            ],
        });
        round_trip(FromEngine::Reply { id: "r".into(), result: Ok(Reply::Snapshot(Box::default())) });
    }

    #[test]
    fn settings_of_an_older_file_get_the_default_values() {
        let settings: Settings = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert_eq!(settings.theme, ThemeChoice::Light);
        assert_eq!(settings.forge.poll_secs, 60);
    }

    #[test]
    fn read_gives_one_frame_at_a_time() {
        let mut bytes = encode(&ToEngine::Shutdown { when_idle: true, by: None });
        bytes.extend(encode(&ToEngine::Follow { seq: 2 }));
        let mut input = io::Cursor::new(bytes);
        let mut line = Vec::new();
        assert_eq!(read(&mut input, &mut line).unwrap(), Some(ToEngine::Shutdown { when_idle: true, by: None }));
        assert_eq!(read(&mut input, &mut line).unwrap(), Some(ToEngine::Follow { seq: 2 }));
        assert_eq!(read::<ToEngine>(&mut input, &mut line).unwrap(), None);
    }
}
