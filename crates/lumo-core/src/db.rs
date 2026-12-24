use rusqlite::Connection;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(Duration::from_secs(5))?;
        init_schema(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn with<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
        let conn = self.conn.lock().unwrap();
        f(&conn)
    }
}

fn init_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS roots (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            scope TEXT NOT NULL CHECK(scope IN ('image','video')),
            path TEXT NOT NULL,
            name TEXT NOT NULL,
            color TEXT NOT NULL,
            max_depth INTEGER NOT NULL DEFAULT 5,
            created_at INTEGER NOT NULL,
            UNIQUE(scope, path)
        );

        CREATE TABLE IF NOT EXISTS items (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            root_id INTEGER NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
            rel_path TEXT NOT NULL,
            kind TEXT NOT NULL,
            size INTEGER NOT NULL,
            mtime_ms INTEGER NOT NULL,
            width INTEGER,
            height INTEGER,
            taken_at INTEGER,
            duration_ms INTEGER,
            v_codec TEXT,
            a_codec TEXT,
            probe_state INTEGER NOT NULL DEFAULT 0,
            direct_play INTEGER NOT NULL DEFAULT 0,
            UNIQUE(root_id, rel_path)
        );

        CREATE INDEX IF NOT EXISTS idx_items_kind_mtime ON items(kind, mtime_ms DESC);
        CREATE INDEX IF NOT EXISTS idx_items_root_kind_mtime ON items(root_id, kind, mtime_ms DESC);
        CREATE INDEX IF NOT EXISTS idx_items_kind_taken ON items(kind, taken_at DESC);
        CREATE INDEX IF NOT EXISTS idx_items_probe ON items(kind, probe_state);

        CREATE TABLE IF NOT EXISTS accounts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            username TEXT NOT NULL UNIQUE,
            password_hash TEXT NOT NULL,
            can_write INTEGER NOT NULL DEFAULT 0,
            enabled INTEGER NOT NULL DEFAULT 1,
            created_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        "#,
    )
}
