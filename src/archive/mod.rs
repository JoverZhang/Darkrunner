pub mod event;
mod media;
mod progress;

use crate::{Error, Result, message::Message, paths};
use rusqlite::{Connection, OpenFlags, params};
use std::{fs::File, path::Path};

pub struct Archive {
    conn: Connection,
    _writer: File,
}

fn open(root: &Path, write: bool) -> Result<Connection> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let path = root.join(format!("archive.db{suffix}"));
        if paths::metadata(&path)?.is_some() {
            paths::regular(&path, false)?;
        }
    }
    let path = root.join("archive.db");
    let file = paths::regular(&path, write)?;
    let access = if write {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(&path, access | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    drop(file);
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;",
    )?;
    Ok(db)
}

impl Archive {
    pub fn writer(root: &Path) -> Result<Self> {
        let root = paths::absolute(root)?;
        paths::private_dir(&root, true)?;
        let lock = File::open(&root)?;
        lock.try_lock().map_err(|_| Error("writer_busy"))?;
        #[cfg(feature = "fault-injection")]
        crate::gate("writer_gate", "writer_ready", true)?;
        let conn = open(&root, true)?;
        conn.execute_batch(include_str!("schema.sql"))?;
        Ok(Self {
            conn,
            _writer: lock,
        })
    }
    pub fn commit_import(&mut self, rows: Vec<Message>) -> Result<()> {
        let tx = self.conn.transaction()?;
        for row in &rows {
            if insert(&tx, row)? {
                create_event(&tx, &row.key)?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

fn insert(tx: &rusqlite::Transaction<'_>, m: &Message) -> Result<bool> {
    let chat = &m.chat;
    let sender = m.sender.to_string();
    let timestamp = m.timestamp.exact();
    let inserted = tx.execute(
        "INSERT INTO messages
            (message_key,source,account,kind,peer,source_id,text,type,raw,
             raw_type,sender,timestamp_exact,media,origin,record,event_id)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
         ON CONFLICT(message_key) DO NOTHING",
        params![
            m.key,
            chat.source.name(),
            chat.account,
            chat.kind.name(),
            chat.peer,
            m.source_id,
            m.text,
            m.kind,
            m.raw,
            m.raw_type,
            sender,
            timestamp,
            m.media,
            m.origin.to_string(),
            m.record,
            m.event_id
        ],
    )?;
    if inserted == 0 {
        let same: bool = tx.query_row(
            "SELECT raw=? AND raw_type IS ? AND sender=? AND timestamp_exact=?
                    AND media IS ?
             FROM messages WHERE message_key=?",
            params![m.raw, m.raw_type, sender, timestamp, m.media, m.key],
            |r| r.get(0),
        )?;
        crate::require(same, "conflict")?;
    }
    Ok(inserted > 0)
}
fn create_event(tx: &rusqlite::Transaction<'_>, key: &str) -> Result<()> {
    tx.execute("INSERT INTO events(message_key) VALUES(?)", [key])
        .map_err(|_| Error("event_write"))?;
    Ok(())
}
