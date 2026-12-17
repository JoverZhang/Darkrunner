use super::Affinity;
use super::protocol::{Cell, Fields};
use crate::{Result, message::Kind};
pub fn table(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Direct => ("c2c_msg_table", "40030"),
        Kind::Group => ("group_msg_table", "40021"),
    }
}

pub(super) const COLUMNS: &[(&str, Affinity)] = &[
    ("40001", Affinity::Integer),
    ("40050", Affinity::Real),
    ("40090", Affinity::Text),
    ("40033", Affinity::Integer),
    ("40020", Affinity::Text),
    ("40800", Affinity::Blob),
];

pub fn fields(r: &rusqlite::Row<'_>) -> Result<Fields> {
    Ok(Fields::Qq {
        id: Cell::get(r, 1)?,
        timestamp: Cell::get(r, 2)?,
        name: Cell::get(r, 3)?,
        uin: Cell::get(r, 4)?,
        uid: Cell::get(r, 5)?,
        body: Cell::get(r, 6)?,
        peer: Cell::get(r, 7)?,
        fixture_image: if let Ok(index) = r.as_ref().column_index("fixture_image") {
            match Cell::get(r, index)? {
                Cell::Null => None,
                metadata => Some(metadata),
            }
        } else {
            None
        },
    })
}
