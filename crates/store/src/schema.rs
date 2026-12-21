use anyhow::{Context as _, Result, bail};
use rusqlite::{Connection, OptionalExtension as _};
use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};

/// One step of the schema. An entry never changes after a release.
struct Migration {
    sql: &'static str,
    /// A program that knows only the steps before this one still reads and writes the database. The app of the
    /// releases and the app of development share it, so a step that removes or renames waits until the release reads
    /// the new form.
    older_programs_read: bool,
}

/// Each entry brings the database from its index to the next version.
const MIGRATIONS: &[Migration] = &[
    Migration {
        older_programs_read: false,
        sql: r#"
    CREATE TABLE object (
        kind TEXT NOT NULL,
        id TEXT NOT NULL,
        parent TEXT NOT NULL,
        data BLOB NOT NULL,
        PRIMARY KEY (kind, id)
    ) WITHOUT ROWID;
    CREATE INDEX object_parent ON object (parent, kind) WHERE parent != '';

    CREATE TABLE turn (
        id TEXT PRIMARY KEY,
        thread TEXT NOT NULL,
        idx INTEGER NOT NULL,
        open INTEGER NOT NULL,
        data BLOB NOT NULL
    );
    CREATE UNIQUE INDEX turn_order ON turn (thread, idx);
    CREATE INDEX turn_open ON turn (open) WHERE open;

    CREATE TABLE step (
        id TEXT PRIMARY KEY,
        thread TEXT NOT NULL,
        turn TEXT NOT NULL,
        idx INTEGER NOT NULL,
        open INTEGER NOT NULL,
        data BLOB NOT NULL
    );
    CREATE INDEX step_order ON step (turn, idx);
    CREATE INDEX step_thread ON step (thread);
    CREATE INDEX step_open ON step (open) WHERE open;

    CREATE TABLE journal (seq INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, data BLOB NOT NULL);
    CREATE TABLE effect (id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, data BLOB NOT NULL);
    CREATE TABLE receipt (command TEXT PRIMARY KEY, at INTEGER NOT NULL, result BLOB NOT NULL) WITHOUT ROWID;

    CREATE TABLE wording (object TEXT NOT NULL UNIQUE, thread TEXT NOT NULL, text TEXT NOT NULL);
    CREATE INDEX wording_thread ON wording (thread);
    CREATE VIRTUAL TABLE words USING fts5 (
        text, content='', contentless_delete=1, tokenize='unicode61 remove_diacritics 2', prefix='2 3'
    );
"#,
    },
    Migration {
        older_programs_read: true,
        sql: r#"
    DELETE FROM words WHERE rowid IN (
        SELECT w.rowid FROM wording w JOIN object o ON o.id = w.object
        WHERE o.kind IN ('investigation', 'hypothesis', 'evidence')
    );
    DELETE FROM wording WHERE object IN (SELECT id FROM object WHERE kind IN ('investigation', 'hypothesis', 'evidence'));
    DELETE FROM object WHERE kind IN ('investigation', 'hypothesis', 'evidence');
    DELETE FROM object WHERE kind IN ('decision', 'decision_closed') AND CAST(data AS TEXT) LIKE '%"kind":{"tool_class"%';
    -- The journal holds changes of these objects. A window that asks for older changes takes the whole state.
    DELETE FROM journal;
"#,
    },
    Migration {
        older_programs_read: true,
        sql: r#"
    -- The mode `read_only` no longer exists. These threads take the mode by default.
    UPDATE object SET data = CAST(replace(CAST(data AS TEXT), '"mode":"read_only"', '"mode":"auto"') AS BLOB)
    WHERE kind IN ('thread', 'settings') AND CAST(data AS TEXT) LIKE '%"mode":"read_only"%';
    DELETE FROM journal;
"#,
    },
    Migration {
        older_programs_read: true,
        sql: r#"
    -- The program that wrote the row and knows each of its fields. Empty when the row keeps fields of another program.
    ALTER TABLE object ADD COLUMN build TEXT;
    ALTER TABLE turn ADD COLUMN build TEXT;
    ALTER TABLE step ADD COLUMN build TEXT;
"#,
    },
    Migration {
        older_programs_read: true,
        sql: r#"
    -- A review is one pass of Claude, without objectives. A turn of an objective becomes a pass on its pull request.
    UPDATE turn SET data = CAST(json_set(CAST(data AS TEXT), '$.origin', json(coalesce(
        (SELECT json_object('review', json_object('pull', json_extract(CAST(o.data AS TEXT), '$.pull')))
         FROM object o
         WHERE o.kind = 'objective'
           AND o.id = json_extract(CAST(turn.data AS TEXT), '$.origin.objective.objective')),
        '"you"'))) AS BLOB)
    WHERE json_extract(CAST(data AS TEXT), '$.origin.objective') IS NOT NULL;
    -- A message out of its objective waited for the user. It leaves the drafts, and the user can take it back.
    UPDATE object SET data = CAST(json_set(CAST(data AS TEXT), '$.state', 'discarded') AS BLOB)
    WHERE kind = 'message'
      AND json_extract(CAST(data AS TEXT), '$.aside') = 1
      AND json_extract(CAST(data AS TEXT), '$.state') IN ('draft', 'lost');
    DELETE FROM words WHERE rowid IN (
        SELECT w.rowid FROM wording w JOIN object o ON o.id = w.object WHERE o.kind IN ('objective', 'template')
    );
    DELETE FROM wording WHERE object IN (SELECT id FROM object WHERE kind IN ('objective', 'template'));
    DELETE FROM object WHERE kind IN ('objective', 'template');
    DELETE FROM journal;
"#,
    },
    Migration {
        older_programs_read: true,
        sql: r#"
    -- The first model menu of the app wrote the id of the newest model of each family. The alias of the family keeps
    -- the threads and the new threads on the newest model.
    WITH alias(id, name) AS (VALUES
        ('claude-opus-5-5', 'opus'), ('claude-sonnet-5-5', 'sonnet'),
        ('claude-fable-5-2', 'fable'), ('claude-haiku-5-5', 'haiku'))
    UPDATE object SET data = CAST(json_set(CAST(data AS TEXT), '$.model', alias.name) AS BLOB)
    FROM alias
    WHERE object.kind = 'thread' AND json_extract(CAST(object.data AS TEXT), '$.model') = alias.id;
    WITH alias(id, name) AS (VALUES
        ('claude-opus-5-5', 'opus'), ('claude-sonnet-5-5', 'sonnet'),
        ('claude-fable-5-2', 'fable'), ('claude-haiku-5-5', 'haiku'))
    UPDATE object SET data = CAST(json_set(CAST(data AS TEXT), '$.claude.model', alias.name) AS BLOB)
    FROM alias
    WHERE object.kind = 'settings' AND json_extract(CAST(object.data AS TEXT), '$.claude.model') = alias.id;
    DELETE FROM journal;
"#,
    },
];

/// The database needs a program that knows more migrations than this one.
#[derive(Debug)]
pub struct TooNew {
    version: usize,
    oldest: usize,
}

impl fmt::Display for TooNew {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { version, oldest } = self;
        write!(
            f,
            "the database has version {version}, and only a program that knows version {oldest} reads it. This \
             program knows version {}. Update the program",
            MIGRATIONS.len()
        )
    }
}

impl std::error::Error for TooNew {}

/// `build` names this program in the copy that a migration keeps.
pub fn prepare(conn: &mut Connection, build: &str) -> Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA mmap_size = 268435456;
         PRAGMA busy_timeout = 5000;",
    )?;
    conn.set_prepared_statement_cache_capacity(64);
    let version = conn.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))? as usize;
    if version > MIGRATIONS.len() {
        let oldest = conn
            .query_row("SELECT oldest FROM reader", [], |row| row.get::<_, u32>(0))
            .optional()
            .unwrap_or_default()
            .map_or(version, |oldest| oldest as usize);
        if oldest > MIGRATIONS.len() {
            return Err(TooNew { version, oldest }.into());
        }
        return Ok(());
    }
    if version > 0 && version < MIGRATIONS.len() {
        keep_copy(conn, version, build)?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS reader (id INTEGER PRIMARY KEY CHECK (id = 1), oldest INTEGER NOT NULL)",
    )?;
    // Each step says which programs read it, so a migration that stops half way never lets an older program in.
    for (index, migration) in MIGRATIONS.iter().enumerate().skip(version) {
        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql).with_context(|| format!("the migration {} failed", index + 1))?;
        tx.pragma_update(None, "user_version", index as u32 + 1)?;
        tx.execute("INSERT OR REPLACE INTO reader (id, oldest) VALUES (1, ?1)", [oldest(index + 1) as u32])?;
        tx.commit()?;
    }
    conn.execute("INSERT OR REPLACE INTO reader (id, oldest) VALUES (1, ?1)", [oldest(MIGRATIONS.len()) as u32])?;
    Ok(())
}

/// The fewest migrations that a program must know to read a database after the first `steps`.
fn oldest(steps: usize) -> usize {
    MIGRATIONS.iter().take(steps).rposition(|migration| !migration.older_programs_read).map_or(0, |index| index + 1)
}

/// A copy of the database before a migration, beside it, so the user can go back to an older program. Only the last
/// copy stays. The file `<copy>.maker` names the program that made the migration.
fn keep_copy(conn: &Connection, version: usize, build: &str) -> Result<()> {
    let Some(path) = conn.path().filter(|path| !path.is_empty()).map(Path::new) else { return Ok(()) };
    let (Some(folder), Some(stem)) = (path.parent(), path.file_stem()) else { return Ok(()) };
    let stem = stem.to_string_lossy();
    for entry in fs::read_dir(folder)?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(&format!("{stem}-v")) && (name.ends_with(".db") || name.ends_with(MAKER)) {
            fs::remove_file(entry.path())?;
        }
    }
    let copy = folder.join(format!("{stem}-v{version}.db"));
    conn.execute("VACUUM INTO ?1", [copy.to_string_lossy()])
        .with_context(|| format!("cannot copy the database to {} before its migration", copy.display()))?;
    fs::write(maker_of(&copy), build).with_context(|| format!("cannot name the maker of {}", copy.display()))?;
    Ok(())
}

const MAKER: &str = ".maker";

fn maker_of(copy: &Path) -> PathBuf {
    let mut name = copy.as_os_str().to_owned();
    name.push(MAKER);
    PathBuf::from(name)
}

/// Puts back the copy that a migration of `maker` kept, if this program reads it. The database at `path` stays beside
/// it as `<stem>-newer.db`, with its journal, and the result is its path. A copy of another program misses the work of
/// that program, so it stays where it is.
pub fn restore_copy(path: &Path, maker: &str) -> Result<PathBuf> {
    let (Some(folder), Some(stem)) = (path.parent(), path.file_stem()) else {
        bail!("{} is not the path of a database", path.display());
    };
    let stem = stem.to_string_lossy();
    let copy = fs::read_dir(folder)?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let version: usize = name.strip_prefix(&format!("{stem}-v"))?.strip_suffix(".db")?.parse().ok()?;
            (version <= MIGRATIONS.len()).then(|| (version, entry.path()))
        })
        .max_by_key(|(version, _)| *version)
        .map(|(_, copy)| copy)
        .context("no copy of the database is old enough for this program")?;
    let made_by = fs::read_to_string(maker_of(&copy)).unwrap_or_default();
    if made_by.trim() != maker {
        bail!("the copy {} comes from another program than {maker}, so it stays where it is", copy.display());
    }
    let newer = folder.join(format!("{stem}-newer.db"));
    let with = |path: &Path, suffix: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    };
    for suffix in ["", "-wal", "-shm"] {
        let aside = with(&newer, suffix);
        if let Err(error) = fs::remove_file(&aside)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error).with_context(|| format!("cannot remove {}", aside.display()));
        }
    }
    // The journal goes with its database, so the newer database keeps the steps that it did not write back yet.
    for suffix in ["", "-wal", "-shm"] {
        let (from, to) = (with(path, suffix), with(&newer, suffix));
        if let Err(error) = fs::rename(&from, &to)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error).with_context(|| format!("cannot move {} aside", from.display()));
        }
    }
    fs::copy(&copy, path).with_context(|| format!("cannot put back {}", copy.display()))?;
    Ok(newer)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: &str = "2026.12.21.3";

    /// A database as a newer program leaves it: one more step, which `oldest` programs read.
    fn newer(oldest: usize) -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        prepare(&mut conn, BUILD).unwrap();
        conn.pragma_update(None, "user_version", MIGRATIONS.len() as u32 + 1).unwrap();
        conn.execute("UPDATE reader SET oldest = ?1", [oldest as u32]).unwrap();
        conn
    }

    #[test]
    fn a_newer_database_opens_when_its_new_steps_are_for_older_programs_too() {
        prepare(&mut newer(MIGRATIONS.len()), BUILD).unwrap();
    }

    #[test]
    fn a_newer_database_that_needs_a_newer_program_says_why() {
        let error = prepare(&mut newer(MIGRATIONS.len() + 1), BUILD).unwrap_err().to_string();
        assert!(error.contains("Update the program"), "{error}");
    }

    #[test]
    fn the_copy_that_a_migration_kept_comes_back_and_the_newer_database_stays() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.db");
        let mut conn = Connection::open(&path).unwrap();
        prepare(&mut conn, BUILD).unwrap();
        keep_copy(&conn, MIGRATIONS.len(), BUILD).unwrap();
        conn.pragma_update(None, "user_version", MIGRATIONS.len() as u32 + 1).unwrap();
        conn.execute("UPDATE reader SET oldest = ?1", [MIGRATIONS.len() as u32 + 1]).unwrap();
        drop(conn);
        let error = prepare(&mut Connection::open(&path).unwrap(), BUILD).unwrap_err();
        assert!(error.downcast_ref::<TooNew>().is_some(), "{error:#}");

        assert!(restore_copy(&path, "0.1.0-dev").is_err(), "a copy of another program misses its work");
        let newer = restore_copy(&path, BUILD).unwrap();
        prepare(&mut Connection::open(&path).unwrap(), BUILD).unwrap();
        let version: u32 =
            Connection::open(&newer).unwrap().query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
        assert_eq!(version as usize, MIGRATIONS.len() + 1, "the newer database stays as it was");
        assert!(folder.path().join(format!("state-v{}.db", MIGRATIONS.len())).exists(), "the copy stays");
    }

    #[test]
    fn without_a_copy_the_database_stays_where_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.db");
        prepare(&mut Connection::open(&path).unwrap(), BUILD).unwrap();
        assert!(restore_copy(&path, BUILD).is_err());
        assert!(path.exists() && !folder.path().join("state-newer.db").exists());
    }

    #[test]
    fn each_step_names_the_oldest_program_that_reads_it() {
        assert_eq!((oldest(0), oldest(1), oldest(MIGRATIONS.len())), (0, 1, 1));
    }

    #[test]
    fn the_database_says_which_programs_read_it() {
        let mut conn = Connection::open_in_memory().unwrap();
        prepare(&mut conn, BUILD).unwrap();
        let oldest: u32 = conn.query_row("SELECT oldest FROM reader", [], |row| row.get(0)).unwrap();
        assert_eq!(oldest, 1, "each step after the first one keeps the older programs");
    }

    #[test]
    fn a_turn_of_an_objective_becomes_a_pass_on_its_pull_request() {
        let mut conn = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..4] {
            conn.execute_batch(migration.sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 4).unwrap();
        let turn = |id: &str, idx: &str, origin: &str| {
            let data = format!(r#"{{"id":"{id}","text":"x","origin":{origin}}}"#);
            let sql = "INSERT INTO turn (id, thread, idx, open, data) VALUES (?1, 'th', ?2, 0, ?3)";
            conn.execute(sql, [id, idx, &data]).unwrap();
        };
        turn("t1", "0", r#"{"objective":{"objective":"ob_1"}}"#);
        turn("t2", "1", r#"{"objective":{"objective":"ob_gone"}}"#);
        turn("t3", "2", r#""you""#);
        let object = |kind: &str, id: &str, data: &str| {
            conn.execute("INSERT INTO object (kind, id, parent, data) VALUES (?1, ?2, '', ?3)", [kind, id, data])
                .unwrap();
        };
        object("objective", "ob_1", r#"{"id":"ob_1","pull":"pr_7"}"#);
        object("template", "own-1", r#"{"key":"own-1"}"#);
        object("message", "m1", r#"{"id":"m1","aside":true,"state":"draft"}"#);
        object("message", "m2", r#"{"id":"m2","aside":false,"state":"draft"}"#);
        object("message", "m3", r#"{"id":"m3","aside":true,"state":{"sent":{"at":1,"remote":4}}}"#);

        prepare(&mut conn, BUILD).unwrap();
        let origin = |id: &str| -> String {
            let sql = "SELECT json_extract(CAST(data AS TEXT), '$.origin') FROM turn WHERE id = ?1";
            conn.query_row(sql, [id], |row| row.get(0)).unwrap()
        };
        assert_eq!(origin("t1"), r#"{"review":{"pull":"pr_7"}}"#);
        assert_eq!(origin("t2"), "you", "an objective that is gone leaves a message of the user");
        assert_eq!(origin("t3"), "you");
        let kinds: u32 = conn
            .query_row("SELECT count(*) FROM object WHERE kind IN ('objective', 'template')", [], |row| row.get(0))
            .unwrap();
        assert_eq!(kinds, 0);
        let state = |id: &str| -> String {
            let sql = "SELECT json_extract(CAST(data AS TEXT), '$.state') FROM object WHERE id = ?1";
            conn.query_row(sql, [id], |row| row.get(0)).unwrap()
        };
        assert_eq!((state("m1").as_str(), state("m2").as_str()), ("discarded", "draft"));
        assert!(state("m3").contains("sent"), "a message that left stays as it is");
    }

    #[test]
    fn a_model_of_the_first_menu_becomes_the_alias_of_its_family() {
        let mut conn = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..5] {
            conn.execute_batch(migration.sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 5).unwrap();
        let object = |kind: &str, id: &str, data: &str| {
            conn.execute("INSERT INTO object (kind, id, parent, data) VALUES (?1, ?2, '', ?3)", [kind, id, data])
                .unwrap();
        };
        object("thread", "th_1", r#"{"id":"th_1","model":"claude-opus-5-5"}"#);
        object("thread", "th_2", r#"{"id":"th_2","model":"claude-opus-4-8"}"#);
        object("thread", "th_3", r#"{"id":"th_3","model":null}"#);
        object("settings", "settings", r#"{"claude":{"model":"claude-sonnet-5-5","mode":"auto"}}"#);

        prepare(&mut conn, BUILD).unwrap();
        let read = |id: &str, path: &str| -> Option<String> {
            let sql = "SELECT json_extract(CAST(data AS TEXT), ?2) FROM object WHERE id = ?1";
            conn.query_row(sql, [id, path], |row| row.get(0)).unwrap()
        };
        assert_eq!(read("th_1", "$.model").as_deref(), Some("opus"));
        assert_eq!(read("th_2", "$.model").as_deref(), Some("claude-opus-4-8"), "a model chosen elsewhere stays");
        assert_eq!(read("th_3", "$.model"), None);
        assert_eq!(read("settings", "$.claude.model").as_deref(), Some("sonnet"));
        assert_eq!(read("settings", "$.claude.mode").as_deref(), Some("auto"));
    }

    #[test]
    fn a_migration_keeps_a_copy_of_the_older_database() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.db");
        let older = Connection::open(&path).unwrap();
        older.execute_batch(MIGRATIONS[0].sql).unwrap();
        older.pragma_update(None, "user_version", 1).unwrap();
        drop(older);
        std::fs::write(folder.path().join("state-v0.db"), "an older copy").unwrap();

        prepare(&mut Connection::open(&path).unwrap(), BUILD).unwrap();
        let copy = Connection::open(folder.path().join("state-v1.db")).unwrap();
        assert_eq!(copy.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0)).unwrap(), 1);
        assert!(!folder.path().join("state-v0.db").exists(), "only the last copy stays");

        prepare(&mut Connection::open(&path).unwrap(), BUILD).unwrap();
        assert!(folder.path().join("state-v1.db").exists(), "a database without a migration makes no copy");
        assert!(!folder.path().join(format!("state-v{}.db", MIGRATIONS.len())).exists());
    }
}
