use crate::collector::Sample;
use crate::config::Config;
use crate::theme::{self, Theme};
use anyhow::Result;
use chrono::{DateTime, Local};
use rusqlite::{params, Connection};
use std::path::Path;

pub struct Store {
    pub conn: Connection,
    // Session row is inserted/updated in the DB on every sample, so a crash
    // loses at most one poll interval -- flush() only drops the pointer.
    open: Option<OpenSession>,
}

struct OpenSession {
    id: i64,
    exe_path: String,
    last_ts: DateTime<Local>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS preferences (
               key TEXT PRIMARY KEY,
               value TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS apps (
               id INTEGER PRIMARY KEY,
               exe_path TEXT UNIQUE NOT NULL,
               exe_name TEXT NOT NULL,
               category TEXT NOT NULL DEFAULT 'Uncategorized',
               first_seen TEXT NOT NULL,
               last_seen TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS sessions (
               id INTEGER PRIMARY KEY,
               app_id INTEGER NOT NULL REFERENCES apps(id),
               title TEXT,
               started_at TEXT NOT NULL,
               ended_at TEXT NOT NULL,
               seconds INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_sessions_time ON sessions(started_at);",
        )?;
        Ok(Store { conn, open: None })
    }

    pub fn load_theme(&self) -> Result<&'static Theme> {
        use rusqlite::OptionalExtension;
        let saved: Option<String> = self
            .conn
            .query_row("SELECT value FROM preferences WHERE key='theme'", [], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(saved
            .as_deref()
            .and_then(theme::find)
            .unwrap_or(&theme::THEMES[0]))
    }

    pub fn save_theme(&self, theme: &Theme) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO preferences (key,value) VALUES ('theme',?1)",
            [theme.name],
        )?;
        Ok(())
    }

    pub fn ingest(&mut self, s: &Sample, cfg: &Config) -> Result<()> {
        if s.idle_secs > cfg.idle_after_secs {
            self.open = None;
            return Ok(());
        }
        let now = s.ts.format("%Y-%m-%dT%H:%M:%S").to_string();
        let category = cfg.category_for(&s.exe_name);
        self.conn.execute(
            "INSERT INTO apps (exe_path, exe_name, category, first_seen, last_seen)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(exe_path) DO UPDATE SET category = excluded.category, last_seen = excluded.last_seen",
            params![s.exe_path, s.exe_name, category, now],
        )?;
        let app_id: i64 = self.conn.query_row(
            "SELECT id FROM apps WHERE exe_path = ?1",
            params![s.exe_path],
            |r| r.get(0),
        )?;

        let extend = match &self.open {
            Some(o) => o.exe_path == s.exe_path && (s.ts - o.last_ts).num_seconds() <= 10,
            None => false,
        };
        let title: Option<&str> = if cfg.store_titles {
            Some(&s.title)
        } else {
            None
        };
        match &mut self.open {
            Some(o) if extend => {
                let started = o.last_ts; // placeholder replaced below via DB row
                let _ = started;
                self.conn.execute(
                    "UPDATE sessions SET ended_at = ?1, title = ?2,
                       seconds = CAST((julianday(?1) - julianday(started_at)) * 86400 AS INTEGER)
                     WHERE id = ?3",
                    params![now, title, o.id],
                )?;
                o.last_ts = s.ts;
            }
            _ => {
                self.conn.execute(
                    "INSERT INTO sessions (app_id, title, started_at, ended_at, seconds)
                     VALUES (?1, ?2, ?3, ?3, 0)",
                    params![app_id, title, now],
                )?;
                self.open = Some(OpenSession {
                    id: self.conn.last_insert_rowid(),
                    exe_path: s.exe_path.clone(),
                    last_ts: s.ts,
                });
            }
        }
        Ok(())
    }

    pub fn flush(&mut self) {
        self.open = None;
    }
}
