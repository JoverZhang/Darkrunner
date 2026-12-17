use super::{Message, Source, key};
use crate::{
    Error, Result,
    driver::protocol::{Cell, Fields, Scope, SourceRow},
    require,
};
use serde_json::{Number, json};

impl Cell {
    fn id(&self) -> Result<Option<String>> {
        match self {
            Self::Integer(0) | Self::Null => Ok(None),
            Self::Integer(n) => Ok(Some(n.to_string())),
            Self::Text(s) => Ok((!s.is_empty() && s != "0").then(|| s.clone())),
            _ => Err(Error("invalid_id")),
        }
    }
}

pub fn decode(scope: &Scope, row: &SourceRow) -> Result<Message> {
    let chat = &scope.chat;
    let (source_id, timestamp, raw_type, raw, sender, media, kind) =
        match (&row.fields, chat.source) {
            (
                Fields::Wechat {
                    local_type,
                    create_time,
                    real_sender_id,
                    user_name,
                    message_content,
                    server_id,
                    packed_info_data,
                },
                Source::Wechat,
            ) => {
                let sender = if let Some(name) = user_name.as_ref().filter(|s| !s.is_empty()) {
                    json!(["name", name])
                } else {
                    json!(["local", scope.file, real_sender_id])
                };
                let media = match packed_info_data {
                    Cell::Null => None,
                    v => Some(v.bytes()?.to_vec()),
                };
                let kind = match local_type {
                    1 => "text",
                    3 => "image",
                    _ => "unknown",
                };
                (
                    server_id.id()?,
                    Number::from(*create_time),
                    Some(*local_type),
                    message_content.bytes()?,
                    sender,
                    media,
                    kind,
                )
            }
            (
                Fields::Qq {
                    id,
                    timestamp,
                    name: _,
                    uin,
                    uid,
                    body,
                    peer,
                    fixture_image,
                },
                Source::Qq,
            ) => {
                require(matches!(peer,Cell::Text(id) if *id==chat.peer), "peer")?;
                let ts = match timestamp {
                    Cell::Integer(n) => Number::from(*n),
                    Cell::Real(n) => Number::from_f64(*n).ok_or(Error("timestamp"))?,
                    _ => return Err(Error("timestamp")),
                };
                let sender = match (uid, uin) {
                    (Cell::Text(s), _) if !s.is_empty() => json!(["uid", s]),
                    (Cell::Null | Cell::Text(_), Cell::Integer(n)) if *n > 0 => json!(["uin", n]),
                    _ => return Err(Error("sender")),
                };
                let (kind, media) = match fixture_image {
                    None => ("text", None),
                    Some(meta) => ("image", Some(meta.bytes()?.to_vec())),
                };
                (id.id()?, ts, None, body.bytes()?, sender, media, kind)
            }
            _ => return Err(Error("platform")),
        };
    let text = if kind == "text" {
        Some(
            std::str::from_utf8(raw)
                .map_err(|_| Error("encoding"))?
                .to_owned(),
        )
    } else {
        None
    };
    let key = key(
        chat,
        "database",
        &scope.dataset,
        source_id.as_deref(),
        &[&scope.file, &row.position.fixture_v1.to_string()],
    );
    Ok(Message {
        key,
        chat: chat.clone(),
        source_id,
        timestamp: super::Timestamp::new(&timestamp)?,
        raw: raw.to_owned(),
        raw_type,
        kind,
        text,
        sender,
        media,
        origin: json!({"scope":scope,"position":row.position}),
        record: serde_json::to_string(row)?,
        event_id: None,
    })
}
