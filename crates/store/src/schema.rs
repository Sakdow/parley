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
