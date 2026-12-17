pub mod event;
mod media;
mod progress;

use crate::{Error, Result, message::Message, paths};
use rusqlite::{Connection, OpenFlags, params};
use std::{fs::File, path::Path};

pub struct Writer<'a> {
    root: &'a Path,
    existing: Option<Connection>,
    lock: File,
}

pub struct Archive {
    conn: Connection,
    _writer: File,
}

fn check_sidecars(root: &Path) -> Result<()> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let path = root.join(format!("archive.db{suffix}"));
        if paths::metadata(&path)?.is_some() {
            paths::regular(&path, false)?;
        }
    }
    Ok(())
}

enum Access {
    ReadOnly,
    Resume,
    Create,
}

fn open(root: &Path, access: Access) -> Result<Connection> {
    check_sidecars(root)?;
    let path = root.join("archive.db");
    let file = paths::regular(&path, matches!(access, Access::Create))?;
    let flags = match access {
        Access::ReadOnly => OpenFlags::SQLITE_OPEN_READ_ONLY,
        Access::Resume | Access::Create => OpenFlags::SQLITE_OPEN_READ_WRITE,
    };
    let db = Connection::open_with_flags(&path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    drop(file);
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;",
    )?;
    Ok(db)
}

impl<'a> Writer<'a> {
    pub fn acquire(root: &'a Path) -> Result<Self> {
        // Keep one stable lock inode even when the first preflight fails.
        paths::private_dir(root, true)?;
        let lock = File::open(root)?;
        lock.try_lock().map_err(|_| Error("writer_busy"))?;
        #[cfg(feature = "fault-injection")]
        crate::gate("writer_gate", "writer_ready", true)?;
        let existing = if paths::metadata(&root.join("archive.db"))?.is_some() {
            // A previously interrupted write may require SQLite journal recovery.
            Some(open(root, Access::Resume)?)
        } else {
            check_sidecars(root)?;
            None
        };
        Ok(Self {
            root,
            lock,
            existing,
        })
    }

    pub fn initialize(self) -> Result<Archive> {
        let mut conn = match self.existing {
            Some(conn) => conn,
            None => open(self.root, Access::Create)?,
        };
        let schema = conn.transaction()?;
        schema.execute_batch(include_str!("schema.sql"))?;
        schema.commit()?;
        Ok(Archive {
            conn,
            _writer: self.lock,
        })
    }
}

impl Archive {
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
        // Early QQ imports kept sender_qq only in the inbox item or window
        // frame. Compare that original number before accepting a legacy row.
        let same: bool = tx.query_row(
            "SELECT raw=?1 AND raw_type IS ?2 AND timestamp_exact=?4 AND media IS ?5
                AND (sender=?3 OR (
                    source='qq' AND sender=json_remove(?3, '$.sender_qq')
                    AND ?3 -> '$.sender_qq' IS CASE WHEN event_id IS NULL
                        THEN record -> '$.sender_qq' ELSE record -> '$.record.sender_qq' END))
             FROM messages WHERE message_key=?6",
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
