use super::{Archive, Writer, insert};
use crate::{
    Error, Result,
    driver::protocol::{Checkpoint, Cursor, Scope},
    engine::CommitBatch,
    require,
};
use rusqlite::{Connection, OptionalExtension, params};

fn checkpoint(conn: &Connection, scope: &Scope) -> Result<Option<Checkpoint>> {
    Ok(conn
        .query_row(
            "SELECT last_rowid,anchor FROM progress WHERE scope=?",
            [serde_json::to_string(scope)?],
            |r| {
                Ok(Checkpoint {
                    scope: scope.clone(),
                    position: Cursor {
                        fixture_v1: r.get(0)?,
                    },
                    anchor: r.get(1)?,
                })
            },
        )
        .optional()?)
}

impl Writer<'_> {
    pub fn prepare(&self, scopes: &[Scope]) -> Result<(String, Vec<Checkpoint>)> {
        let mut sorted = scopes.to_vec();
        sorted.sort();
        let manifest = serde_json::to_string(&sorted)?;
        let Some(conn) = &self.existing else {
            return Ok((manifest, Vec::new()));
        };
        let empty: bool =
            conn.query_row("SELECT NOT EXISTS(SELECT 1 FROM sqlite_schema)", [], |r| {
                r.get(0)
            })?;
        if empty {
            return Ok((manifest, Vec::new()));
        }
        let stored: Option<String> = conn
            .query_row("SELECT manifest FROM binding WHERE id=1", [], |r| r.get(0))
            .optional()?;
        require(stored.is_none_or(|s| s == manifest), "manifest_changed")?;
        let mut resume = Vec::new();
        for scope in scopes {
            if let Some(c) = checkpoint(conn, scope)? {
                resume.push(c);
            }
        }
        Ok((manifest, resume))
    }
}

impl Archive {
    pub fn bind(&self, manifest: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO binding VALUES(1,?) ON CONFLICT(id) DO NOTHING",
            [manifest],
        )?;
        Ok(())
    }
    pub fn commit_page(&mut self, batch: CommitBatch) -> Result<Checkpoint> {
        let tx = self.conn.transaction()?;
        let scope = &batch.next.scope;
        require(checkpoint(&tx, scope)? == batch.expected, "stale_page")?;
        let encoded = serde_json::to_string(scope)?;
        let mut created = Vec::new();
        for (message, source) in &batch.rows {
            if !insert(&tx, message)? {
                continue;
            }
            created.push(&message.key);
            if message.kind == "image" {
                tx.execute(
                    "INSERT INTO media(message_key,scope,position,row_hash) VALUES(?,?,?,?)",
                    params![
                        message.key,
                        encoded,
                        source.position.fixture_v1,
                        source.digest()?
                    ],
                )?;
            }
        }
        for key in &created {
            super::create_event(&tx, key)?;
        }
        tx.execute(
            "INSERT INTO progress(scope,last_rowid,anchor) VALUES(?,?,?)
             ON CONFLICT(scope) DO UPDATE SET last_rowid=excluded.last_rowid, anchor=excluded.anchor",
            params![encoded, batch.next.position.fixture_v1, batch.next.anchor],
        ).map_err(|_|Error("progress_write"))?;
        #[cfg(feature = "fault-injection")]
        if !created.is_empty() {
            crate::interrupt("before_commit", 71);
        }
        tx.commit()?;
        #[cfg(feature = "fault-injection")]
        if !created.is_empty() {
            crate::interrupt("after_commit", 72);
        }
        Ok(batch.next)
    }
}
