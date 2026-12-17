use super::Archive;
use crate::{
    Result,
    driver::protocol::{Cursor, MediaRef},
    media::MediaJob,
    require,
};
use rusqlite::params;

impl Archive {
    pub fn next_job(&self, after: &str) -> Result<Option<MediaJob>> {
        let mut stmt = self.conn.prepare(
            "SELECT message_key,scope,position,row_hash,expected FROM media
            WHERE status IN ('pending','missing') AND message_key>? ORDER BY message_key LIMIT 1",
        )?;
        let mut rows = stmt.query([after])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        Ok(Some(MediaJob {
            key: row.get(0)?,
            source: MediaRef {
                scope: serde_json::from_str(&row.get::<_, String>(1)?)?,
                position: Cursor {
                    fixture_v1: row.get(2)?,
                },
                row_hash: row.get(3)?,
            },
            expected: row.get(4)?,
        }))
    }
    pub fn expect(&self, key: &str, sha: &str) -> Result<()> {
        let changed=self.conn.execute(
            "UPDATE media SET expected=?1 WHERE message_key=?2 AND (expected IS NULL OR expected=?1)",
            params![sha,key],
        )?;
        require(changed == 1, "media_changed")
    }
    pub fn media_status(&self, key: &str, status: &str) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE media SET status=? WHERE message_key=?",
            params![status, key],
        )?;
        require(changed == 1, "media_status")
    }
}
