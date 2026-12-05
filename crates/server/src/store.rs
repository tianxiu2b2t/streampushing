use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;
use serde::Serialize;
use sp_core::LinkConfig;

#[derive(Clone, Debug, Serialize)]
pub struct LinkRow {
    pub id: String,
    pub name: String,
    pub url: String,
    pub proxy: Option<String>,
    pub resolver: String,
    pub script: Option<String>,
    pub args: Vec<String>,
}

impl From<LinkRow> for LinkConfig {
    fn from(row: LinkRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            url: row.url,
            proxy: row.proxy,
            resolver: row.resolver,
            script: row.script,
            args: row.args,
        }
    }
}

pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let conn = Connection::open(path)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS links (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                url TEXT NOT NULL,
                proxy TEXT,
                resolver TEXT NOT NULL DEFAULT 'direct',
                script TEXT,
                args TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );",
        )?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn links(&self) -> anyhow::Result<Vec<LinkRow>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, url, proxy, resolver, script, args FROM links ORDER BY created_at",
        )?;

        let rows = stmt.query_map([], |row| {
            let args: String = row.get(6)?;
            Ok(LinkRow {
                id: row.get(0)?,
                name: row.get(1)?,
                url: row.get(2)?,
                proxy: row.get(3)?,
                resolver: row.get(4)?,
                script: row.get(5)?,
                args: serde_json::from_str(&args).unwrap_or_default(),
            })
        })?;

        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn upsert_link(&self, link: &LinkConfig) -> anyhow::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO links (id, name, url, proxy, resolver, script, args)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name, url = excluded.url, proxy = excluded.proxy,
               resolver = excluded.resolver, script = excluded.script, args = excluded.args",
            rusqlite::params![
                link.id,
                link.name,
                link.url,
                link.proxy,
                link.resolver,
                link.script,
                serde_json::to_string(&link.args)?,
            ],
        )?;
        Ok(())
    }

    pub fn delete_link(&self, id: &str) -> anyhow::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM links WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn seed(&self, links: &[LinkConfig]) -> anyhow::Result<()> {
        if !self.links()?.is_empty() {
            return Ok(());
        }

        for link in links {
            self.upsert_link(link)?;
        }

        Ok(())
    }
}
