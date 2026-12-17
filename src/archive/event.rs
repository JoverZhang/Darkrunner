use crate::{Result, paths, require};
use serde::Serialize;
use std::{
    io::{self, Write},
    path::Path,
};

#[derive(Serialize)]
struct Event {
    seq: i64,
    message_key: String,
    event: &'static str,
}

pub fn events(root: &Path, mut after: i64) -> Result<()> {
    require(after >= 0, "usage")?;
    let root = paths::absolute(root)?;
    paths::private_dir(&root, false)?;
    let db = super::open(&root, super::Access::ReadOnly)?;
    let high: i64 = db.query_row("SELECT COALESCE(max(seq),0) FROM events", [], |r| r.get(0))?;
    let mut read = db.prepare(
        "SELECT seq,message_key FROM events WHERE seq>? AND seq<=? ORDER BY seq LIMIT 128",
    )?;
    let mut out = io::stdout().lock();
    while after < high {
        let rows = read.query_map([after, high], |r| {
            Ok(Event {
                seq: r.get(0)?,
                message_key: r.get(1)?,
                event: "message_created",
            })
        })?;
        let start = after;
        for item in rows {
            let row = item?;
            serde_json::to_writer(&mut out, &row)?;
            writeln!(out)?;
            after = row.seq;
        }
        require(after > start, "event_gap")?;
    }
    Ok(())
}
