use anyhow::{Context as _, Result, bail};
use rusqlite::{Connection, OptionalExtension as _};
use std::{fs, path::Path};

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

pub fn prepare(conn: &mut Connection) -> Result<()> {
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
            bail!(
                "the database has version {version}, and only a program that knows version {oldest} reads it. This \
                 program knows version {}. Update the program",
                MIGRATIONS.len()
            );
        }
        return Ok(());
    }
    if version > 0 && version < MIGRATIONS.len() {
        keep_copy(conn, version)?;
    }
    for (index, migration) in MIGRATIONS.iter().enumerate().skip(version) {
        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql).with_context(|| format!("the migration {} failed", index + 1))?;
        tx.pragma_update(None, "user_version", index as u32 + 1)?;
        tx.commit()?;
    }
    let oldest = MIGRATIONS.iter().rposition(|migration| !migration.older_programs_read).map_or(0, |index| index + 1);
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS reader (id INTEGER PRIMARY KEY CHECK (id = 1), oldest INTEGER NOT NULL)",
    )?;
    conn.execute("INSERT OR REPLACE INTO reader (id, oldest) VALUES (1, ?1)", [oldest as u32])?;
    Ok(())
}

/// A copy of the database before a migration, beside it, so the user can go back to an older program. Only the last
/// copy stays.
fn keep_copy(conn: &Connection, version: usize) -> Result<()> {
    let Some(path) = conn.path().filter(|path| !path.is_empty()).map(Path::new) else { return Ok(()) };
    let (Some(folder), Some(stem)) = (path.parent(), path.file_stem()) else { return Ok(()) };
    let stem = stem.to_string_lossy();
    for entry in fs::read_dir(folder)?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(&format!("{stem}-v")) && name.ends_with(".db") {
            fs::remove_file(entry.path())?;
        }
    }
    let copy = folder.join(format!("{stem}-v{version}.db"));
    conn.execute("VACUUM INTO ?1", [copy.to_string_lossy()])
        .with_context(|| format!("cannot copy the database to {} before its migration", copy.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A database as a newer program leaves it: one more step, which `oldest` programs read.
    fn newer(oldest: usize) -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        prepare(&mut conn).unwrap();
        conn.pragma_update(None, "user_version", MIGRATIONS.len() as u32 + 1).unwrap();
        conn.execute("UPDATE reader SET oldest = ?1", [oldest as u32]).unwrap();
        conn
    }

    #[test]
    fn a_newer_database_opens_when_its_new_steps_are_for_older_programs_too() {
        prepare(&mut newer(MIGRATIONS.len())).unwrap();
    }

    #[test]
    fn a_newer_database_that_needs_a_newer_program_says_why() {
        let error = prepare(&mut newer(MIGRATIONS.len() + 1)).unwrap_err().to_string();
        assert!(error.contains("Update the program"), "{error}");
    }

    #[test]
    fn the_database_says_which_programs_read_it() {
        let mut conn = Connection::open_in_memory().unwrap();
        prepare(&mut conn).unwrap();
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

        prepare(&mut conn).unwrap();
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

        prepare(&mut conn).unwrap();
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

        prepare(&mut Connection::open(&path).unwrap()).unwrap();
        let copy = Connection::open(folder.path().join("state-v1.db")).unwrap();
        assert_eq!(copy.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0)).unwrap(), 1);
        assert!(!folder.path().join("state-v0.db").exists(), "only the last copy stays");

        prepare(&mut Connection::open(&path).unwrap()).unwrap();
        assert!(folder.path().join("state-v1.db").exists(), "a database without a migration makes no copy");
        assert!(!folder.path().join(format!("state-v{}.db", MIGRATIONS.len())).exists());
    }
}
