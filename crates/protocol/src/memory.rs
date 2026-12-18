use crate::{RepoId, TerminalId, ThreadId};
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// The memory that a program can use with all that it starts. In the settings, it is a text: `50%`, `8 GB` or `none`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum MemoryLimit {
    /// A part of the memory of the computer.
    Percent(u32),
    Megabytes(u32),
    None,
}

impl MemoryLimit {
    /// A program needs some memory to start, so a smaller limit goes to the smallest one that works.
    #[must_use]
    pub fn bounded(self) -> Self {
        match self {
            Self::Percent(percent) => Self::Percent(percent.clamp(5, 100)),
            Self::Megabytes(megabytes) => Self::Megabytes(megabytes.max(256)),
            Self::None => Self::None,
        }
    }
}

impl MemoryLimit {
    /// The limit for a computer with `total` bytes. `None` without a limit.
    pub fn bytes(self, total: u64) -> Option<u64> {
        match self {
            Self::Percent(percent) => Some(total.saturating_mul(u64::from(percent)) / 100),
            Self::Megabytes(megabytes) => Some(u64::from(megabytes) << 20),
            Self::None => None,
        }
    }
}

impl fmt::Display for MemoryLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Percent(percent) => write!(f, "{percent}%"),
            Self::Megabytes(megabytes) => f.write_str(&size(*megabytes)),
            Self::None => f.write_str("none"),
        }
    }
}

impl From<MemoryLimit> for String {
    fn from(limit: MemoryLimit) -> Self {
        limit.to_string()
    }
}

impl TryFrom<String> for MemoryLimit {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl FromStr for MemoryLimit {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let word = text.trim().to_ascii_lowercase();
        if word == "none" {
            return Ok(Self::None);
        }
        let end = word.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(word.len());
        let (number, unit) = word.split_at(end);
        let number = number.parse::<f64>().ok().filter(|number| *number < f64::from(u32::MAX) / 1024.0);
        match (number, unit.trim()) {
            (Some(number), "%") => Ok(Self::Percent(number.round() as u32)),
            (Some(number), "gb" | "g") => Ok(Self::Megabytes((number * 1024.0).round() as u32)),
            (Some(number), "mb" | "m") => Ok(Self::Megabytes(number.round() as u32)),
            _ => Err(format!("`{text}` is not a size of memory. Write `50%`, `8 GB`, `512 MB` or `none`")),
        }
    }
}

/// `8 GB`, `1.5 GB` or `300 MB`.
pub fn size(megabytes: u32) -> String {
    if megabytes < 1024 {
        return format!("{megabytes} MB");
    }
    let tenths = (u64::from(megabytes) * 10 + 512) / 1024;
    if tenths.is_multiple_of(10) {
        format!("{} GB", tenths / 10)
    } else {
        format!("{}.{} GB", tenths / 10, tenths % 10)
    }
}

/// A program of the user that can fill the memory.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Heavy {
    Thread {
        thread: ThreadId,
    },
    Terminal {
        terminal: TerminalId,
    },
    Language {
        repo: RepoId,
        language: String,
    },
    Test {
        repo: RepoId,
    },
    Debug {
        repo: RepoId,
    },
    /// A question of the app to Claude, outside the threads.
    App,
}

/// The system stopped a program, or a command that it started, because of the memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryStop {
    pub program: Heavy,
    /// The limit that was full. Without it, the memory of the computer was full.
    pub limit_mb: Option<u32>,
    /// The setting that has the limit, such as `claude.memory`.
    pub setting: String,
    /// The program itself stopped. If not, it lost a command and continues.
    pub whole: bool,
}

/// What a part of the memory of a process holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    /// What the program made. It also has what the program freed and the allocator kept.
    Data,
    /// The buffers of the graphics card and of the screen.
    Graphics,
    /// The program and its libraries.
    Code,
    /// The other files in memory.
    Files,
}

impl MemoryKind {
    pub const ALL: [Self; 4] = [Self::Data, Self::Graphics, Self::Code, Self::Files];
}

/// The memory of one process of the app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessMemory {
    pub kinds: Vec<(MemoryKind, u64)>,
    /// The most that the process held since its start.
    pub peak_bytes: u64,
}

impl ProcessMemory {
    pub fn bytes(&self) -> u64 {
        self.kinds.iter().map(|(_, bytes)| bytes).sum()
    }
}

/// The memory of a program that the engine started, with all the commands that it started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramMemory {
    pub program: Heavy,
    pub bytes: u64,
    pub peak_bytes: u64,
    pub limit_bytes: Option<u64>,
}

/// The memory of the app during one minute.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryPoint {
    /// Minutes since 1970.
    pub minute: i64,
    pub window: u64,
    pub engine: u64,
    /// All the programs that the engine started.
    pub programs: u64,
}

/// What takes the memory of the app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryReport {
    pub computer_bytes: u64,
    /// `None` before the first measure of the window process.
    pub window: Option<ProcessMemory>,
    pub engine: ProcessMemory,
    pub programs: Vec<ProgramMemory>,
    /// From the oldest.
    pub history: Vec<MemoryPoint>,
}

/// The cause, then what to do. It is for the logs and for Claude. The window writes its own words.
impl fmt::Display for MemoryStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let program = match &self.program {
            Heavy::Thread { .. } | Heavy::App => "Claude Code",
            Heavy::Terminal { .. } => "the terminal",
            Heavy::Language { .. } => "the language server",
            Heavy::Test { .. } => "the test",
            Heavy::Debug { .. } => "the debugger",
        };
        let (what, next) = match (self.whole, &self.program) {
            (false, _) => (format!("a command of {program}"), ""),
            (true, Heavy::Thread { .. }) => (program.to_owned(), "Send a message to continue. "),
            (true, _) => (program.to_owned(), ""),
        };
        match self.limit_mb {
            Some(limit) => write!(
                f,
                "The system stopped {what}, because {program} and its commands used more than {}. {next}To give more \
                 memory, change the setting `{}`.",
                size(limit),
                self.setting
            ),
            None => write!(
                f,
                "The system stopped {what}. It does this when the memory of the computer is full. Close the programs \
                 that you do not need. {next}"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_gives_its_bytes_for_this_computer() {
        let computer = 32 << 30;
        assert_eq!(MemoryLimit::Percent(25).bytes(computer), Some(8 << 30));
        assert_eq!(MemoryLimit::Megabytes(512).bytes(computer), Some(512 << 20));
        assert_eq!(MemoryLimit::None.bytes(computer), None);
    }

    #[test]
    fn a_limit_is_a_text_that_a_person_writes() {
        for (text, limit, again) in [
            ("50%", MemoryLimit::Percent(50), "50%"),
            (" 8gb ", MemoryLimit::Megabytes(8192), "8 GB"),
            ("1.5 GB", MemoryLimit::Megabytes(1536), "1.5 GB"),
            ("300 MB", MemoryLimit::Megabytes(300), "300 MB"),
            ("None", MemoryLimit::None, "none"),
        ] {
            assert_eq!(text.parse(), Ok(limit), "{text}");
            assert_eq!(limit.to_string(), again);
        }
        for text in ["", "8", "lots", "-3 GB", "99999999999 GB", "8 kB", "1.2.3 GB"] {
            assert!(text.parse::<MemoryLimit>().is_err(), "{text}");
        }
        assert_eq!(serde_json::to_string(&MemoryLimit::Percent(40)).unwrap(), r#""40%""#);
        assert!(serde_json::from_str::<MemoryLimit>(r#""x""#).is_err());
    }

    #[test]
    fn a_limit_lets_the_program_start() {
        assert_eq!(MemoryLimit::Percent(0).bounded(), MemoryLimit::Percent(5));
        assert_eq!(MemoryLimit::Megabytes(1).bounded(), MemoryLimit::Megabytes(256));
        assert_eq!(MemoryLimit::None.bounded(), MemoryLimit::None);
    }

    #[test]
    fn a_stop_gives_its_cause_then_what_to_do() {
        let program = Heavy::Thread { thread: "th".into() };
        let stop = MemoryStop { program, limit_mb: Some(8192), setting: "claude.memory".into(), whole: true };
        assert_eq!(
            stop.to_string(),
            "The system stopped Claude Code, because Claude Code and its commands used more than 8 GB. Send a message \
             to continue. To give more memory, change the setting `claude.memory`."
        );
        let command = MemoryStop { whole: false, ..stop.clone() };
        assert!(command.to_string().starts_with("The system stopped a command of Claude Code, because"));
        let system = MemoryStop { limit_mb: None, ..stop };
        assert!(system.to_string().contains("the memory of the computer is full"));
    }
}
