use crate::{Error, Result, message::Conversation, require};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{self, DeserializeOwned, IgnoredAny, SeqAccess, Visitor},
};
use sha2::{Digest, Sha256};
use std::{
    fmt,
    io::{BufRead, Write},
};

pub const FRAME: usize = 1_048_576;
pub const FIELD: usize = 65_536;
pub const PAGE: u32 = 32;
pub const VERSION: u16 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame<T> {
    pub version: u16,
    pub request_id: u64,
    pub session: Option<u64>,
    pub body: T,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Request {
    Open {
        resume: Vec<Checkpoint>,
    },
    ReadPage(PageRequest),
    ReadMedia {
        item: MediaRef,
        offset: u64,
        limit: u32,
    },
    Close,
}
#[derive(Serialize, Deserialize)]
pub enum Response {
    Opened(Vec<ScopeWindow>),
    Page(Page),
    Media(MediaReply),
    Closed,
    Failed(#[serde(deserialize_with = "text")] String),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    #[serde(deserialize_with = "text")]
    pub dataset: String,
    #[serde(deserialize_with = "text")]
    pub file: String,
    pub chat: Conversation,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    pub fixture_v1: i64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    pub scope: Scope,
    pub position: Cursor,
    #[serde(deserialize_with = "text")]
    pub anchor: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeWindow {
    pub scope: Scope,
    pub high: Cursor,
    #[serde(deserialize_with = "optional_text")]
    pub previous_anchor: Option<String>,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct PageRequest {
    pub scope: Scope,
    pub after: Cursor,
    pub limit: u32,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub scope: Scope,
    #[serde(deserialize_with = "page_rows")]
    pub rows: Vec<SourceRow>,
    pub next: Cursor,
    pub has_more: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRow {
    pub position: Cursor,
    pub fields: Fields,
}
impl SourceRow {
    pub fn digest(&self) -> Result<String> {
        Ok(hex::encode(Sha256::digest(serde_json::to_vec(
            &serde_json::to_value(self)?,
        )?)))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Fields {
    Wechat {
        local_type: i64,
        create_time: i64,
        real_sender_id: i64,
        #[serde(deserialize_with = "optional_text")]
        user_name: Option<String>,
        message_content: Cell,
        server_id: Cell,
        packed_info_data: Cell,
    },
    Qq {
        #[serde(rename = "40001")]
        id: Cell,
        #[serde(rename = "40050")]
        timestamp: Cell,
        #[serde(rename = "40090")]
        name: Cell,
        #[serde(rename = "40033")]
        uin: Cell,
        #[serde(rename = "40020")]
        uid: Cell,
        #[serde(rename = "40800")]
        body: Cell,
        peer: Cell,
        // Keep the wire representation and checkpoint digests of text rows stable.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fixture_image: Option<Cell>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cell {
    Integer(i64),
    Real(f64),
    Text(#[serde(deserialize_with = "text")] String),
    Blob(#[serde(with = "binary")] Vec<u8>),
    Null,
}
impl Cell {
    pub(crate) fn bytes(&self) -> Result<&[u8]> {
        match self {
            Self::Blob(b) => Ok(b),
            Self::Text(s) => Ok(s.as_bytes()),
            _ => Err(Error("body")),
        }
    }

    pub fn get(row: &rusqlite::Row<'_>, i: usize) -> Result<Self> {
        use rusqlite::types::ValueRef;
        Ok(match row.get_ref(i)? {
            ValueRef::Integer(n) => Self::Integer(n),
            ValueRef::Real(n) if n.is_finite() => Self::Real(n),
            ValueRef::Real(_) => return Err(Error("invalid_number")),
            ValueRef::Text(bytes) => {
                require(bytes.len() <= FIELD, "field_limit")?;
                Self::Text(
                    std::str::from_utf8(bytes)
                        .map_err(|_| Error("encoding"))?
                        .to_owned(),
                )
            }
            ValueRef::Blob(bytes) => {
                require(bytes.len() <= FIELD, "field_limit")?;
                Self::Blob(bytes.to_vec())
            }
            ValueRef::Null => Self::Null,
        })
    }
}

fn page_rows<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<SourceRow>, D::Error> {
    struct Rows;
    impl<'de> Visitor<'de> for Rows {
        type Value = Vec<SourceRow>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a bounded page")
        }
        fn visit_seq<A: SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut rows = Vec::new();
            for _ in 0..PAGE {
                let Some(row) = seq.next_element()? else {
                    return Ok(rows);
                };
                rows.push(row);
            }
            if seq.next_element::<IgnoredAny>()?.is_some() {
                return Err(de::Error::custom("page_limit"));
            }
            Ok(rows)
        }
    }
    d.deserialize_seq(Rows)
}

pub(crate) fn text<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    struct Text;
    impl Visitor<'_> for Text {
        type Value = String;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a bounded string")
        }
        fn visit_str<E: de::Error>(self, s: &str) -> std::result::Result<String, E> {
            if s.len() > FIELD {
                return Err(E::custom("field_limit"));
            }
            Ok(s.to_owned())
        }
    }
    d.deserialize_str(Text)
}

fn optional_text<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    #[derive(Deserialize)]
    struct Bounded(#[serde(deserialize_with = "text")] String);
    Ok(Option::<Bounded>::deserialize(d)?.map(|v| v.0))
}

mod binary {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(bytes))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let s = <&str>::deserialize(d)?;
        let padding = if s.ends_with("==") {
            2
        } else {
            usize::from(s.ends_with('='))
        };
        if (s.len() / 4 * 3).saturating_sub(padding) > super::FIELD {
            return Err(D::Error::custom("field_limit"));
        }
        STANDARD.decode(s).map_err(D::Error::custom)
    }
}

pub fn read<T: DeserializeOwned>(input: &mut impl BufRead) -> Result<Frame<T>> {
    let mut bytes = Vec::new();
    loop {
        let part = input.fill_buf()?;
        require(
            !part.is_empty(),
            if bytes.is_empty() {
                "driver_exit"
            } else {
                "truncated"
            },
        )?;
        let end = part.iter().position(|&x| x == b'\n');
        let count = end.unwrap_or(part.len());
        require(bytes.len() + count <= FRAME, "frame_limit")?;
        bytes.extend_from_slice(&part[..count]);
        input.consume(count + usize::from(end.is_some()));
        if end.is_some() {
            break;
        }
    }
    serde_json::from_slice(&bytes).map_err(|e| {
        let reason = e.to_string();
        if reason.starts_with("field_limit") {
            Error("field_limit")
        } else if reason.starts_with("page_limit") {
            Error("page_limit")
        } else {
            Error("json")
        }
    })
}

pub fn encode<T: Serialize>(frame: &Frame<T>) -> Result<Vec<u8>> {
    // Encode into a fixed budget so expansion and escaping cannot bypass the limit.
    let mut bytes = vec![0; FRAME + 1];
    let mut dst = &mut bytes[..FRAME];
    serde_json::to_writer(&mut dst, frame).map_err(|_| Error("frame_limit"))?;
    let used = FRAME - dst.len();
    bytes.truncate(used);
    bytes.write_all(b"\n")?;
    Ok(bytes)
}
pub const BLOCK: u32 = FIELD as u32;
pub const OBJECT: u64 = 2 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct MediaRef {
    pub scope: Scope,
    pub position: Cursor,
    #[serde(deserialize_with = "text")]
    pub row_hash: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum MediaReply {
    Chunk {
        offset: u64,
        total: u64,
        eof: bool,
        #[serde(with = "binary")]
        bytes: Vec<u8>,
    },
    Missing,
    Rejected,
}
