//! The end of a log, for a user whose program does not start.

use protocol::{Process, Timestamp};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read as _, Seek as _, SeekFrom},
    path::Path,
};

/// The bytes at the end of the file that are read. A log can have megabytes.
const BYTES: u64 = 64 * 1024;

/// A line of a log, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub at: Timestamp,
    pub level: String,
    pub text: String,
}

#[derive(Deserialize)]
struct Line {
    at: i64,
    level: String,
    #[serde(default)]
    fields: BTreeMap<String, String>,
}

/// The last `count` lines of the log of a process. Without a log, there is none.
pub fn tail(folder: &Path, process: Process, count: usize) -> Vec<Said> {
    let read = || -> io::Result<Vec<u8>> {
        let mut file = File::open(folder.join(format!("{}.jsonl", crate::log::file_name(process))))?;
        let size = file.metadata()?.len();
        file.seek(SeekFrom::Start(size.saturating_sub(BYTES)))?;
        let mut bytes = Vec::new();
        file.take(BYTES).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let bytes = read().unwrap_or_default();
    // The first line can be cut, and then it is not a line of the log.
    let lines = bytes.split(|byte| *byte == b'\n').filter_map(|line| serde_json::from_slice::<Line>(line).ok());
    let mut lines: Vec<Said> = lines.map(said).collect();
    lines.split_off(lines.len().saturating_sub(count))
}

fn said(line: Line) -> Said {
    let mut fields = line.fields;
    let message = fields.remove("message").unwrap_or_default();
    let rest = fields.into_iter().map(|(name, value)| format!("{name}={value}"));
    let text = std::iter::once(message).chain(rest).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
    Said { at: Timestamp(line.at), level: line.level, text }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_last_lines_of_a_log_come_in_words() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(tail(folder.path(), Process::Engine, 3), []);
        let line = |at: usize| {
            format!(
                r#"{{"at":{at},"level":"ERROR","target":"engine","fields":{{"message":"stop","error":"no {at}"}}}}"#
            )
        };
        let lines: Vec<String> = (0..2_000).map(line).collect();
        fs::write(folder.path().join("engine.jsonl"), lines.join("\n") + "\nnot a line\n").unwrap();
        let last = tail(folder.path(), Process::Engine, 3);
        assert_eq!(last.len(), 3);
        let wanted = Said { at: Timestamp(1_999), level: "ERROR".into(), text: "stop error=no 1999".into() };
        assert_eq!(last[2], wanted);
    }
}
