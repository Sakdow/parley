//! The memory of the engine: one SQLite database and a folder of long outputs.
//!
//! [`Store::commit`] writes the changes, the effects to run and the receipt of the command in one
//! transaction. [`Reader`] has its own connection, so a read never waits for a write. The journal only
//! lets a window catch up. The objects are the truth.

mod blob;
mod foreign;
pub mod limits;
mod read;
mod schema;

pub use blob::Blobs;
pub use read::{Entry, Found, Reader};
pub use schema::TooNew;

use anyhow::{Context as _, Result};
use protocol::{wire::encode, *};
use rusqlite::{Connection, OptionalExtension as _, Params, params};
use serde::{Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};

const DATABASE: &str = "state.db";

pub struct Store {
    conn: Connection,
    path: PathBuf,
    /// The program that writes. A row of another program keeps the fields that this one does not know.
    build: String,
}

/// What a transaction gives back.
#[derive(Debug)]
pub struct Commit {
    /// The position of the changes in the journal. 0 if nothing changed.
    pub seq: u64,
    pub effects: Vec<i64>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Purged {
    pub journal: usize,
    pub receipts: usize,
    pub effects: usize,
    pub blobs: usize,
}

impl Store {
    /// Opens the database of a folder, or makes it. `build` names the program that writes.
    #[tracing::instrument(skip_all)]
    pub fn open(folder: &Path, build: &str) -> Result<Self> {
        std::fs::create_dir_all(folder).with_context(|| format!("cannot make the folder {}", folder.display()))?;
        let path = folder.join(DATABASE);
        let mut conn = Connection::open(&path).with_context(|| format!("cannot open {}", path.display()))?;
        schema::prepare(&mut conn, build)?;
        Ok(Self { conn, path, build: build.into() })
    }

    /// Puts back the copy of the database that the last migration of `maker` kept. The newer database stays beside
    /// it, and the result is its path. Only an update that did not start may call it: the copy misses all that came
    /// after it.
    pub fn restore_copy(folder: &Path, maker: &str) -> Result<PathBuf> {
        schema::restore_copy(&folder.join(DATABASE), maker)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn reader(&self) -> Result<Reader> {
        Reader::open(&self.path)
    }

    /// The answer to a command that the engine already did.
    pub fn receipt(&self, command: &CommandId) -> Result<Option<Result<(), Refusal>>> {
        let found: Option<Vec<u8>> = self
            .conn
            .prepare_cached("SELECT result FROM receipt WHERE command = ?1")?
            .query_row([command.as_str()], |row| row.get(0))
            .optional()?;
        found.map(|bytes| serde_json::from_slice(&bytes).context("a receipt is not readable")).transpose()
    }

    #[tracing::instrument(skip_all, fields(changes = changes.len(), effects = effects.len()))]
    pub fn commit(
        &mut self,
        at: Timestamp,
        receipt: Option<(&CommandId, &Result<(), Refusal>)>,
        changes: &[Change],
        effects: &[serde_json::Value],
    ) -> Result<Commit> {
        let tx = self.conn.transaction()?;
        for change in changes {
            write(&tx, &self.build, change)?;
        }
        let mut commit = Commit { seq: 0, effects: Vec::with_capacity(effects.len()) };
        if !changes.is_empty() {
            tx.prepare_cached("INSERT INTO journal (at, data) VALUES (?1, ?2)")?
                .execute(params![at.0, encode(&changes)])?;
            commit.seq = tx.last_insert_rowid() as u64;
        }
        for effect in effects {
            tx.prepare_cached("INSERT INTO effect (at, data) VALUES (?1, ?2)")?
                .execute(params![at.0, encode(effect)])?;
            commit.effects.push(tx.last_insert_rowid());
        }
        if let Some((command, result)) = receipt {
            tx.prepare_cached("INSERT OR REPLACE INTO receipt (command, at, result) VALUES (?1, ?2, ?3)")?
                .execute(params![command.as_str(), at.0, encode(result)])?;
        }
        tx.commit()?;
        Ok(commit)
    }

    pub fn effect_done(&self, id: i64) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM effect WHERE id = ?1")?.execute([id])?;
        Ok(())
    }

    /// The effects that did not end before the last stop, from the oldest.
    pub fn pending_effects(&self) -> Result<Vec<(i64, serde_json::Value)>> {
        let mut rows = self.conn.prepare("SELECT id, data FROM effect ORDER BY id")?;
        let rows = rows.query_map([], |row| Ok((row.get(0)?, row.get::<_, Vec<u8>>(1)?)))?;
        rows.map(|row| {
            let (id, data) = row?;
            Ok((id, serde_json::from_slice(&data)?))
        })
        .collect()
    }

    pub fn last_seq(&self) -> Result<u64> {
        Ok(self
            .conn
            .query_row("SELECT seq FROM sqlite_sequence WHERE name = 'journal'", [], |r| r.get::<_, i64>(0))
            .optional()?
            .unwrap_or(0) as u64)
    }

    /// Deletes what passed its limit.
    #[tracing::instrument(skip_all)]
    pub fn purge(&self, now: Timestamp) -> Result<Purged> {
        let old = |age| (now - age).0;
        let journal = self.conn.execute(
            "DELETE FROM journal WHERE at < ?1 OR seq <= (SELECT max(seq) FROM journal) - ?2",
            params![old(limits::JOURNAL_AGE), limits::JOURNAL_ROWS as i64],
        )?;
        let receipts = self.conn.execute("DELETE FROM receipt WHERE at < ?1", [old(limits::RECEIPT_AGE)])?;
        let effects = self.conn.execute("DELETE FROM effect WHERE at < ?1", [old(limits::RECEIPT_AGE)])?;
        self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA optimize;")?;
        Ok(Purged { journal, receipts, effects, blobs: 0 })
    }
}

fn write(tx: &Connection, build: &str, change: &Change) -> Result<()> {
    let object = |kind: &str, id: &str, parent: &str, value: &dyn Object| value.put(tx, build, kind, id, parent);
    let gone = |kind: &str, id: &str| -> Result<()> {
        tx.prepare_cached("DELETE FROM object WHERE kind = ?1 AND id = ?2")?.execute([kind, id])?;
        Ok(())
    };
    match change {
        Change::Workspace(w) => object("workspace", w.id.as_str(), "", w),
        Change::WorkspaceGone(id) => gone("workspace", id.as_str()),
        Change::Repo(r) => object("repo", r.id.as_str(), "", r),
        Change::RepoGone(id) => gone("repo", id.as_str()),
        Change::Settings(s) => object("settings", "settings", "", s),
        Change::Thread(t) => {
            object("thread", t.id.as_str(), t.workspace.as_str(), t)?;
            index_text(tx, t.id.as_str(), t.id.as_str(), &t.title)
        }
        Change::ThreadGone(id) => {
            for sql in [
                "DELETE FROM turn WHERE thread = ?1",
                "DELETE FROM step WHERE thread = ?1",
                "DELETE FROM object WHERE parent = ?1",
                "DELETE FROM object WHERE kind = 'thread' AND id = ?1",
                "DELETE FROM words WHERE rowid IN (SELECT rowid FROM wording WHERE thread = ?1)",
                "DELETE FROM wording WHERE thread = ?1",
            ] {
                tx.prepare_cached(sql)?.execute([id.as_str()])?;
            }
            Ok(())
        }
        Change::Turn(t) => {
            let old = foreign_data(tx, "turn", "id = ?2", params![build, t.id.as_str()])?;
            let (data, by) = keeping(t, old, build)?;
            tx.prepare_cached(
                "INSERT OR REPLACE INTO turn (id, thread, idx, open, data, build) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(params![t.id.as_str(), t.thread.as_str(), t.index, t.state.is_open(), data, by])?;
            index_text(tx, t.id.as_str(), t.thread.as_str(), &t.text)
        }
        Change::TurnGone(_, id) => {
            for sql in [
                "DELETE FROM step WHERE turn = ?1",
                "DELETE FROM turn WHERE id = ?1",
                "DELETE FROM words WHERE rowid IN (SELECT rowid FROM wording WHERE object = ?1)",
                "DELETE FROM wording WHERE object = ?1",
            ] {
                tx.prepare_cached(sql)?.execute([id.as_str()])?;
            }
            Ok(())
        }
        Change::Step(s) => {
            let open = matches!(&s.body, StepBody::Tool(t) if t.state == ToolState::Running);
            let old = foreign_data(tx, "step", "id = ?2", params![build, s.id.as_str()])?;
            let (data, by) = keeping(&*within_limit(s), old, build)?;
            tx.prepare_cached(
                "INSERT OR REPLACE INTO step (id, thread, turn, idx, open, data, build) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![s.id.as_str(), s.thread.as_str(), s.turn.as_str(), s.index, open, data, by])?;
            match &s.body {
                StepBody::Say { text, .. } => index_text(tx, s.id.as_str(), s.thread.as_str(), text),
                _ => Ok(()),
            }
        }
        Change::Decision(d) => {
            let kind = if d.is_live() { "decision" } else { "decision_closed" };
            gone(if d.is_live() { "decision_closed" } else { "decision" }, d.id.as_str())?;
            object(kind, d.id.as_str(), d.thread.as_ref().map_or("", ThreadId::as_str), d)
        }
        Change::Checkpoint(c) => object("checkpoint", c.id.as_str(), c.thread.as_str(), c),
        Change::CheckpointGone(id) => gone("checkpoint", id.as_str()),
        Change::Pull(p) => object("pull", p.id.as_str(), "", p),
        Change::PullGone(id) => {
            tx.prepare_cached("DELETE FROM object WHERE parent = ?1")?.execute([id.as_str()])?;
            gone("pull", id.as_str())
        }
        Change::Ticket(t) => object("ticket", t.id.as_str(), "", t),
        Change::TicketGone(id) => gone("ticket", id.as_str()),
        Change::Work(work) => object("work", work.id.as_str(), "", work),
        Change::WorkGone(id) => gone("work", id.as_str()),
        Change::Todo(todo) => object("todo", todo.id.as_str(), "", todo),
        Change::TodoGone(id) => gone("todo", id.as_str()),
        Change::Message(m) => object("message", m.id.as_str(), m.pull.as_str(), m),
        Change::MessageGone(_, id) => gone("message", id.as_str()),
        Change::Fault(f) => object("fault", f.id.as_str(), "", f),
        Change::FaultGone(id) => gone("fault", id.as_str()),
        Change::Delivery(d) => object("delivery", d.id.as_str(), d.thread.as_str(), d),
        Change::Post(p) => object("post", p.id.as_str(), p.thread.as_str(), p),
    }
}

/// A value of the `object` table.
trait Object {
    fn put(&self, tx: &Connection, build: &str, kind: &str, id: &str, parent: &str) -> Result<()>;
}

impl<T: Serialize + DeserializeOwned> Object for T {
    fn put(&self, tx: &Connection, build: &str, kind: &str, id: &str, parent: &str) -> Result<()> {
        let old = foreign_data(tx, "object", "kind = ?2 AND id = ?3", params![build, kind, id])?;
        let (data, by) = keeping(self, old, build)?;
        tx.prepare_cached("INSERT OR REPLACE INTO object (kind, id, parent, data, build) VALUES (?1, ?2, ?3, ?4, ?5)")?
            .execute(params![kind, id, parent, data, by])?;
        Ok(())
    }
}

/// The data of a row that another program wrote last. `?1` is the build of this one.
fn foreign_data(tx: &Connection, table: &str, row: &str, params: impl Params) -> Result<Option<Vec<u8>>> {
    let sql = format!("SELECT CASE WHEN build IS ?1 THEN NULL ELSE data END FROM {table} WHERE {row}");
    let found = tx.prepare_cached(&sql)?.query_row(params, |row| row.get::<_, Option<Vec<u8>>>(0)).optional()?;
    Ok(found.flatten())
}

/// The data of `value` and the program that knows all of it. A row that keeps fields of another program has no
/// such program, so the next write looks at it again.
fn keeping<'a, T: Serialize + DeserializeOwned>(
    value: &T,
    old: Option<Vec<u8>>,
    build: &'a str,
) -> Result<(Vec<u8>, Option<&'a str>)> {
    let unknown = old.map(|old| foreign::unknown::<T>(&old)).unwrap_or_default();
    if unknown.is_empty() {
        return Ok((encode(value), Some(build)));
    }
    Ok((foreign::with(value, unknown)?, None))
}

/// Keeps a text for the search. One entry for each object, so a new version replaces the old one.
fn index_text(tx: &Connection, object: &str, thread: &str, text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let old: Option<(i64, String)> = tx
        .prepare_cached("SELECT rowid, text FROM wording WHERE object = ?1")?
        .query_row([object], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    match old {
        Some((_, old)) if old == text => return Ok(()),
        Some((row, _)) => {
            tx.prepare_cached("DELETE FROM words WHERE rowid = ?1")?.execute([row])?;
            tx.prepare_cached("DELETE FROM wording WHERE rowid = ?1")?.execute([row])?;
        }
        None => {}
    }
    tx.prepare_cached("INSERT INTO wording (object, thread, text) VALUES (?1, ?2, ?3)")?
        .execute([object, thread, text])?;
    tx.prepare_cached("INSERT INTO words (rowid, text) VALUES (?1, ?2)")?
        .execute(params![tx.last_insert_rowid(), text])?;
    Ok(())
}

/// A step of more than 64 KB loses the end of its longest texts.
fn within_limit(step: &Step) -> std::borrow::Cow<'_, Step> {
    let size = |step: &Step| serde_json::to_vec(step).map_or(0, |v| v.len());
    if size(step) <= limits::STEP_BYTES {
        return std::borrow::Cow::Borrowed(step);
    }
    let mut step = step.clone();
    let mut keep = limits::STEP_BYTES / 2;
    while size(&step) > limits::STEP_BYTES && keep > 256 {
        match &mut step.body {
            StepBody::Say { text, .. } | StepBody::Think { text, .. } => cut(text, keep),
            StepBody::Raw { json, .. } => cut_json(json, keep),
            StepBody::Tool(tool) => {
                cut_json(&mut tool.input, keep);
                if let Some(output) = &mut tool.output {
                    output.cut |= output.head.len() > keep;
                    cut(&mut output.head, keep);
                }
            }
        }
        keep /= 2;
    }
    std::borrow::Cow::Owned(step)
}

fn cut_json(value: &mut serde_json::Value, keep: usize) {
    match value {
        serde_json::Value::String(text) => cut(text, keep),
        serde_json::Value::Array(items) => items.iter_mut().for_each(|item| cut_json(item, keep)),
        serde_json::Value::Object(fields) => fields.values_mut().for_each(|field| cut_json(field, keep)),
        _ => {}
    }
}

pub(crate) fn cut(text: &mut String, keep: usize) {
    if text.len() > keep {
        text.truncate(text.floor_char_boundary(keep));
        text.push('…');
    }
}
