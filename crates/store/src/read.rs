use anyhow::{Context as _, Result};
use protocol::*;
use rusqlite::{Connection, OpenFlags, params};
use serde::de::DeserializeOwned;
use std::path::Path;

/// The changes of one transaction and their position in the journal.
pub type Entry = (u64, Vec<Change>);

pub struct Reader {
    conn: Connection,
}

/// A text of a thread that matches a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub thread: ThreadId,
    pub excerpt: String,
}

fn parse<T: DeserializeOwned>(data: &[u8]) -> Result<T> {
    serde_json::from_slice(data).context("an object of the database is not readable")
}

impl Reader {
    pub fn open(path: &Path) -> Result<Self> {
        let conn =
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.execute_batch("PRAGMA busy_timeout = 5000; PRAGMA mmap_size = 268435456;")?;
        Ok(Self { conn })
    }

    /// All that the engine keeps in memory, as changes to apply to an empty state.
    #[tracing::instrument(skip_all)]
    pub fn load(&self) -> Result<Vec<Change>> {
        let mut changes = Vec::new();
        changes.extend(self.all("settings", |settings| Change::Settings(Box::new(settings)))?);
        changes.extend(self.all("workspace", Change::Workspace)?);
        changes.extend(self.all("repo", Change::Repo)?);
        changes.extend(self.all("thread", Change::Thread)?);
        changes.extend(self.rows(
            "SELECT data FROM turn WHERE open OR (thread, idx) IN (SELECT thread, max(idx) FROM turn GROUP BY thread) ORDER BY thread, idx",
            Change::Turn,
        )?);
        changes.extend(self.rows(
            "SELECT data FROM step WHERE turn IN (SELECT id FROM turn WHERE open) ORDER BY turn, idx",
            Change::Step,
        )?);
        changes.extend(self.all("decision", Change::Decision)?);
        changes.extend(self.all("checkpoint", Change::Checkpoint)?);
        changes.extend(self.all("pull", Change::Pull)?);
        changes.extend(self.all("objective", Change::Objective)?);
        changes.extend(self.all("message", Change::Message)?);
        changes.extend(self.all("template", |t: ObjectiveTemplate| Change::Template(t.key.clone(), t))?);
        changes.extend(self.all("delivery", Change::Delivery)?);
        changes.extend(self.all("fault", Change::Fault)?);
        Ok(changes)
    }

    fn rows<T: DeserializeOwned>(&self, sql: &str, wrap: impl Fn(T) -> Change) -> Result<Vec<Change>> {
        let mut statement = self.conn.prepare(sql)?;
        let rows = statement.query_map([], |row| row.get::<_, Vec<u8>>(0))?;
        rows.map(|data| Ok(wrap(parse(&data?)?))).collect()
    }

    fn all<T: DeserializeOwned>(&self, kind: &str, wrap: impl Fn(T) -> Change) -> Result<Vec<Change>> {
        let mut statement = self.conn.prepare_cached("SELECT data FROM object WHERE kind = ?1 ORDER BY id")?;
        let rows = statement.query_map([kind], |row| row.get::<_, Vec<u8>>(0))?;
        rows.map(|data| Ok(wrap(parse(&data?)?))).collect()
    }

    fn children<T: DeserializeOwned>(&self, kind: &str, parent: &str) -> Result<Vec<T>> {
        let mut statement =
            self.conn.prepare_cached("SELECT data FROM object WHERE parent = ?2 AND kind = ?1 ORDER BY id")?;
        let rows = statement.query_map([kind, parent], |row| row.get::<_, Vec<u8>>(0))?;
        rows.map(|data| parse(&data?)).collect()
    }

    /// `limit` turns before `before`, or the last ones, with all their steps and the objects of the thread.
    #[tracing::instrument(skip_all, fields(limit))]
    pub fn thread_page(&self, thread: Thread, before: Option<u32>, limit: u32) -> Result<ThreadPage> {
        let id = thread.id.as_str().to_string();
        let mut turns: Vec<Turn> = self
            .conn
            .prepare_cached("SELECT data FROM turn WHERE thread = ?1 AND idx < ?2 ORDER BY idx DESC LIMIT ?3")?
            .query_map(params![id, before.unwrap_or(u32::MAX), limit + 1], |row| row.get::<_, Vec<u8>>(0))?
            .map(|data| parse(&data?))
            .collect::<Result<_>>()?;
        let more = turns.len() > limit as usize;
        turns.truncate(limit as usize);
        turns.reverse();
        let mut steps = Vec::new();
        for turn in &turns {
            let mut statement = self.conn.prepare_cached("SELECT data FROM step WHERE turn = ?1 ORDER BY idx")?;
            for data in statement.query_map([turn.id.as_str()], |row| row.get::<_, Vec<u8>>(0))? {
                steps.push(parse(&data?)?);
            }
        }
        let mut pulls: Vec<String> = thread.pulls().map(|p| p.as_str().to_string()).collect();
        if let ThreadKind::Review { pull } = &thread.kind
            && !pulls.iter().any(|p| p == pull.as_str())
        {
            pulls.push(pull.as_str().to_string());
        }
        let mut objectives = Vec::new();
        let mut messages = Vec::new();
        for pull in &pulls {
            objectives.extend(self.children("objective", pull)?);
            messages.extend(self.children("message", pull)?);
        }
        Ok(ThreadPage {
            turns,
            steps,
            decisions: self.children("decision", &id)?,
            checkpoints: self.children("checkpoint", &id)?,
            deliveries: self.children("delivery", &id)?,
            objectives,
            messages,
            live: String::new(),
            more,
            thread,
        })
    }

    pub fn turn(&self, id: &TurnId) -> Result<Option<Turn>> {
        use rusqlite::OptionalExtension as _;
        self.conn
            .query_row("SELECT data FROM turn WHERE id = ?1", [id.as_str()], |row| row.get::<_, Vec<u8>>(0))
            .optional()?
            .map(|data| parse(&data))
            .transpose()
    }

    /// The changes after `seq`. `None` if the journal does not go back to it.
    pub fn since(&self, seq: u64, last: u64) -> Result<Option<Vec<Entry>>> {
        if seq == last {
            return Ok(Some(Vec::new()));
        }
        let first: Option<i64> = self.conn.query_row("SELECT min(seq) FROM journal", [], |row| row.get(0))?;
        if seq > last || first.is_none_or(|first| (first as u64) > seq + 1) {
            return Ok(None);
        }
        let mut statement = self.conn.prepare_cached("SELECT seq, data FROM journal WHERE seq > ?1 ORDER BY seq")?;
        let rows = statement.query_map([seq as i64], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?)))?;
        rows.map(|row| {
            let (seq, data) = row?;
            Ok((seq as u64, parse(&data)?))
        })
        .collect::<Result<_>>()
        .map(Some)
    }

    /// Threads whose title, messages or answers contain all the words. The last word can be incomplete.
    #[tracing::instrument(skip_all, fields(limit))]
    pub fn search(&self, text: &str, limit: u32) -> Result<Vec<Found>> {
        let words: Vec<String> =
            text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| format!("\"{w}\"")).collect();
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let query = format!("{}*", words.join(" AND "));
        let mut statement = self.conn.prepare_cached(
            "SELECT w.thread, w.text FROM words JOIN wording w ON w.rowid = words.rowid
             WHERE words MATCH ?1 ORDER BY rank LIMIT ?2",
        )?;
        let rows = statement
            .query_map(params![query, limit * 8], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        let needle = text.split_whitespace().next().unwrap_or_default().to_lowercase();
        let mut found: Vec<Found> = Vec::new();
        for row in rows {
            let (thread, text) = row?;
            let thread = ThreadId::from(thread);
            if found.iter().all(|f| f.thread != thread) {
                found.push(Found { thread, excerpt: excerpt(&text, &needle) });
            }
            if found.len() == limit as usize {
                break;
            }
        }
        Ok(found)
    }

    pub fn count(&self, table: &str) -> Result<u64> {
        debug_assert!(["journal", "effect", "turn", "step"].contains(&table));
        Ok(self.conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get::<_, i64>(0))? as u64)
    }
}

const EXCERPT_LENGTH: usize = 120;

fn excerpt(text: &str, needle: &str) -> String {
    let line = text
        .lines()
        .find(|line| line.to_lowercase().contains(needle))
        .or_else(|| text.lines().find(|line| !line.trim().is_empty()))
        .unwrap_or_default()
        .trim();
    let at = line.to_lowercase().find(needle).unwrap_or(0).min(line.len());
    let start = line.floor_char_boundary(at.saturating_sub(EXCERPT_LENGTH / 3));
    let end = line.floor_char_boundary((start + EXCERPT_LENGTH).min(line.len()));
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.push_str(&line[start..end]);
    if end < line.len() {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_excerpt_stays_around_the_word() {
        let text = format!("{} needle {}", "é".repeat(200), "b".repeat(200));
        let excerpt = excerpt(&text, "needle");
        assert!(excerpt.contains("needle"));
        assert!(excerpt.starts_with('…') && excerpt.ends_with('…'));
    }
}
