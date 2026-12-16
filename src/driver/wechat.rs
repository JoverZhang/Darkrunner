use super::protocol::{Cell, Fields};
use crate::{Error, Result};
use md5::{Digest, Md5};
use rusqlite::{Connection, Row};

pub fn table(peer: &str) -> String {
    format!("Msg_{:x}", Md5::digest(peer.as_bytes()))
}
pub const COLUMNS: &[&str] = &[
    "local_type",
    "create_time",
    "real_sender_id",
    "message_content",
    "server_id",
    "packed_info_data",
];

pub fn fields(db: &Connection, r: &Row<'_>) -> Result<Fields> {
    let real_sender_id = r.get(3)?;
    let mut stmt = db.prepare("SELECT user_name FROM Name2Id WHERE rowid=?")?;
    let value = stmt
        .query([real_sender_id])?
        .next()?
        .map(|row| Cell::get(row, 0))
        .transpose()?;
    let user_name = match value {
        None | Some(Cell::Null) => None,
        Some(Cell::Text(name)) => (!name.is_empty()).then_some(name),
        _ => return Err(Error("mapping")),
    };
    Ok(Fields::Wechat {
        local_type: r.get(1)?,
        create_time: r.get(2)?,
        real_sender_id,
        user_name,
        message_content: Cell::get(r, 4)?,
        server_id: Cell::get(r, 5)?,
        packed_info_data: Cell::get(r, 6)?,
    })
}
