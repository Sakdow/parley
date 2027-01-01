use anyhow::Result;
use protocol::*;
use rusqlite::{Connection, OpenFlags, Params, params};
use serde::de::DeserializeOwned;
use std::{collections::HashSet, path::Path};

/// The changes of one transaction and their position in the journal.
pub type Entry = (u64, Vec<Change>);

/// The most messages that a stopped thread sends again.
const HELD: u32 = 200;

pub struct Reader {
    conn: Connection,
}

/// A text of a thread that matches a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub thread: ThreadId,
    pub excerpt: String,
}

/// `None` for a row that another program wrote in a form that this one does not know. The row stays for that program.
fn readable<T: DeserializeOwned>(data: &[u8]) -> Option<T> {
    serde_json::from_slice(data)
        .inspect_err(|error| tracing::warn!(%error, "a row of another program is set aside"))
        .ok()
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
        let turns: Vec<Turn> = self.read(
            "SELECT data FROM turn WHERE open OR (thread, idx) IN (SELECT thread, max(idx) FROM turn GROUP BY thread) ORDER BY thread, idx",
            [],
            |turn| turn,
        )?;
        for last in turns {
            if last.is_held() {
                let before = self.turns_before(&last.thread, last.index, HELD)?;
                changes.extend(before.into_iter().take_while(Turn::is_held).map(Change::Turn));
            }
            changes.push(Change::Turn(last));
        }
        changes.extend(self.rows(
            "SELECT data FROM step WHERE turn IN (SELECT id FROM turn WHERE open) ORDER BY turn, idx",
            Change::Step,
        )?);
        // What a turn that is over left in the background.
        changes.extend(
            self.rows(
                "SELECT data FROM step WHERE open AND turn NOT IN (SELECT id FROM turn WHERE open)",
                Change::Step,
            )?,
        );
        changes.extend(self.all("decision", Change::Decision)?);
        changes.extend(self.all("checkpoint", Change::Checkpoint)?);
        changes.extend(self.all("pull", Change::Pull)?);
        changes.extend(self.all("ticket", Change::Ticket)?);
        changes.extend(self.all("work", Change::Work)?);
        changes.extend(self.all("todo", Change::Todo)?);
        changes.extend(self.all("message", Change::Message)?);
        changes.extend(self.all("delivery", Change::Delivery)?);
        changes.extend(self.all("post", Change::Post)?);
        changes.extend(self.all("fault", Change::Fault)?);
        Ok(changes)
    }

    fn rows<T: DeserializeOwned>(&self, sql: &str, wrap: impl Fn(T) -> Change) -> Result<Vec<Change>> {
        self.read(sql, [], wrap)
    }

    fn all<T: DeserializeOwned>(&self, kind: &str, wrap: impl Fn(T) -> Change) -> Result<Vec<Change>> {
        self.read("SELECT data FROM object WHERE kind = ?1 ORDER BY id", [kind], wrap)
    }

    fn children<T: DeserializeOwned>(&self, kind: &str, parent: &str) -> Result<Vec<T>> {
        self.read("SELECT data FROM object WHERE parent = ?2 AND kind = ?1 ORDER BY id", [kind, parent], |t| t)
    }

    /// The readable rows of a query whose first column is the data.
    fn read<T: DeserializeOwned, U>(&self, sql: &str, params: impl Params, wrap: impl Fn(T) -> U) -> Result<Vec<U>> {
        let mut statement = self.conn.prepare_cached(sql)?;
        let rows = statement.query_map(params, |row| row.get::<_, Vec<u8>>(0))?;
        let mut found = Vec::new();
        for data in rows {
            found.extend(readable(&data?).map(&wrap));
        }
        Ok(found)
    }

    /// `limit` turns before `before`, or the last ones, with all their steps and the objects of the thread.
    #[tracing::instrument(skip_all, fields(limit))]
    pub fn thread_page(&self, thread: Thread, before: Option<u32>, limit: u32) -> Result<ThreadPage> {
        let id = thread.id.as_str().to_string();
        let mut turns: Vec<Turn> = self.read(
            "SELECT data FROM turn WHERE thread = ?1 AND idx < ?2 ORDER BY idx DESC LIMIT ?3",
            params![id, before.unwrap_or(u32::MAX), limit + 1],
            |turn| turn,
        )?;
        let more = turns.len() > limit as usize;
        turns.truncate(limit as usize);
        turns.reverse();
        let mut steps = Vec::new();
        for turn in &turns {
            steps.extend(self.read("SELECT data FROM step WHERE turn = ?1 ORDER BY idx", [turn.id.as_str()], |s| s)?);
        }
        let mut pulls: Vec<String> = thread.pulls().map(|p| p.as_str().to_string()).collect();
        if let ThreadKind::Review { pull } = &thread.kind
            && !pulls.iter().any(|p| p == pull.as_str())
        {
            pulls.push(pull.as_str().to_string());
        }
        let mut messages = Vec::new();
        for pull in &pulls {
            messages.extend(self.children("message", pull)?);
        }
        Ok(ThreadPage {
            turns,
            steps,
            decisions: self.children("decision", &id)?,
            checkpoints: self.children("checkpoint", &id)?,
            deliveries: self.children("delivery", &id)?,
            posts: self.children("post", &id)?,
            messages,
            live: String::new(),
            more,
            thread,
        })
    }

    /// The turns of a thread from the turn `from` on, in their order, without their steps.
    pub fn turns_from(&self, thread: &ThreadId, from: u32) -> Result<Vec<Turn>> {
        let sql = "SELECT data FROM turn WHERE thread = ?1 AND idx >= ?2 ORDER BY idx";
        self.read(sql, params![thread.as_str(), from], |turn| turn)
    }

    /// At most `limit` turns of a thread before the turn `before`, the last one first, without their steps.
    pub fn turns_before(&self, thread: &ThreadId, before: u32, limit: u32) -> Result<Vec<Turn>> {
        let sql = "SELECT data FROM turn WHERE thread = ?1 AND idx < ?2 ORDER BY idx DESC LIMIT ?3";
        self.read(sql, params![thread.as_str(), before, limit], |turn| turn)
    }

    /// The turns of a thread where Claude did something.
    pub fn begun(&self, thread: &ThreadId) -> Result<HashSet<TurnId>> {
        let sql = "SELECT id FROM turn WHERE thread = ?1 AND EXISTS (SELECT 1 FROM step WHERE step.turn = turn.id)";
        let mut statement = self.conn.prepare_cached(sql)?;
        let ids = statement.query_map([thread.as_str()], |row| row.get::<_, String>(0))?;
        ids.map(|id| Ok(TurnId::from(id?.as_str()))).collect()
    }

    pub fn turn(&self, id: &TurnId) -> Result<Option<Turn>> {
        Ok(self.read("SELECT data FROM turn WHERE id = ?1", [id.as_str()], |turn| turn)?.pop())
    }

    /// The changes after `seq`. `None` if the journal does not go back to it, or if it holds changes of another program
    /// that this one cannot read.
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
        let mut entries = Vec::new();
        for row in rows {
            let (seq, data) = row?;
            let Some(changes) = readable(&data) else { return Ok(None) };
            entries.push((seq as u64, changes));
        }
        Ok(Some(entries))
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

    /// The closed questions of a workspace before `before` that `wanted` keeps, the last answer first.
    #[tracing::instrument(skip_all, fields(limit))]
    pub fn questions(
        &self,
        workspace: &WorkspaceId,
        before: Option<Timestamp>,
        limit: u32,
        wanted: impl Fn(&Decision) -> bool,
    ) -> Result<Vec<Decision>> {
        let mut statement = self.conn.prepare_cached(
            "WITH closed AS (
                SELECT data, CAST(data AS TEXT) AS text FROM object WHERE kind = 'decision_closed'
             )
             SELECT data FROM closed
             WHERE json_extract(text, '$.workspace') = ?1 AND json_type(text, '$.kind.question') IS NOT NULL
                AND json_extract(text, '$.answered_at') < ?2
             ORDER BY json_extract(text, '$.answered_at') DESC",
        )?;
        let before = before.map_or(i64::MAX, |before| before.0);
        let rows = statement.query_map(params![workspace.as_str(), before], |row| row.get::<_, Vec<u8>>(0))?;
        let mut found = Vec::new();
        for data in rows {
            found.extend(readable(&data?).filter(&wanted));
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
