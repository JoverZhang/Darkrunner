use super::protocol::{Cell, Fields};
use crate::{Result, message::Kind};
pub fn table(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Direct => ("c2c_msg_table", "40030"),
        Kind::Group => ("group_msg_table", "40021"),
    }
}
pub const COLUMNS: &[&str] = &["40001", "40050", "40090", "40033", "40020", "40800"];
pub fn fields(r: &rusqlite::Row<'_>) -> Result<Fields> {
    Ok(Fields::Qq {
        id: Cell::get(r, 1)?,
        timestamp: Cell::get(r, 2)?,
        name: Cell::get(r, 3)?,
        uin: Cell::get(r, 4)?,
        uid: Cell::get(r, 5)?,
        body: Cell::get(r, 6)?,
        peer: Cell::get(r, 7)?,
    })
}
