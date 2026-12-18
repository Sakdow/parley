use anyhow::{Context as _, Result, bail};
use rusqlite::Connection;
use std::{fs, path::Path};

/// Each entry brings the database from its index to the next version. An entry never changes after a release.
const MIGRATIONS: &[&str] = &[
    r#"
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
    r#"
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
    r#"
    -- The mode `read_only` no longer exists. These threads take the mode by default.
    UPDATE object SET data = CAST(replace(CAST(data AS TEXT), '"mode":"read_only"', '"mode":"auto"') AS BLOB)
    WHERE kind IN ('thread', 'settings') AND CAST(data AS TEXT) LIKE '%"mode":"read_only"%';
    DELETE FROM journal;
"#,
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
        bail!(
            "the database has version {version} and this program knows version {}. Update the program",
            MIGRATIONS.len()
        );
    }
    if version > 0 && version < MIGRATIONS.len() {
        keep_copy(conn, version)?;
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql).with_context(|| format!("the migration {} failed", index + 1))?;
        tx.pragma_update(None, "user_version", index as u32 + 1)?;
        tx.commit()?;
    }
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

    #[test]
    fn a_migration_keeps_a_copy_of_the_older_database() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.db");
        let older = Connection::open(&path).unwrap();
        older.execute_batch(MIGRATIONS[0]).unwrap();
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
