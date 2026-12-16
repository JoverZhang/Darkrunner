use crate::{
    Error, Result,
    archive::Writer,
    message::{Conversation, Message, Source, Timestamp, key, name, strong_id},
    paths, require,
};
use serde_json::{Value, json, value::RawValue};
use sha2::{Digest, Sha256};
use std::path::Path;

pub fn import(input: &Path, format: &str, store: &Path) -> Result<()> {
    let (input, store) = paths::disjoint(input, store)?;
    let bytes = paths::read_bounded(&input, 16 * 1024 * 1024)?;
    let rows = match format {
        "inbox" => {
            let digest = hex::encode(Sha256::digest(&bytes));
            let records: Vec<&RawValue> = serde_json::from_slice(&bytes)?;
            records
                .into_iter()
                .enumerate()
                .map(|(index, record)| {
                    let row: Value = serde_json::from_str(record.get())?;
                    let source = match (row.get("chat_room"), row.get("chat_uid")) {
                        (Some(_), None) => Source::Wechat,
                        (None, Some(_)) => Source::Qq,
                        _ => return Err(Error("channel")),
                    };
                    decode(record.get(), &row, source, None, Some((&digest, index)))
                })
                .collect::<Result<Vec<_>>>()?
        }
        "window" => window(std::str::from_utf8(&bytes).map_err(|_| Error("json"))?)?,
        _ => return Err(Error("usage")),
    };
    Writer::acquire(&store)?.initialize()?.commit_import(rows)
}

fn window(text: &str) -> Result<Vec<Message>> {
    let mut rows = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let frame: Value = serde_json::from_str(line)?;
        let source: Source = serde_json::from_value(frame["source"].clone())?;
        match frame["event"].as_str() {
            Some("message") => rows.push(decode(
                line,
                &frame["record"],
                source,
                Some(name(&frame["event_id"])?.to_owned()),
                None,
            )?),
            Some("window_end") => {
                let bad = Error("window");
                let count = frame["emitted"].as_u64().ok_or(bad)?;
                let since = Timestamp::new(frame["since"].as_number().ok_or(bad)?)?;
                let until = Timestamp::new(frame["until"].as_number().ok_or(bad)?)?;
                require(
                    lines.peek().is_none()
                        && frame["coverage"] == "local_only"
                        && count == rows.len() as u64
                        && frame["records"].as_u64().ok_or(bad)? >= count
                        && since <= until,
                    "window",
                )?;
                for m in &rows {
                    require(
                        m.chat.source == source
                            && m.chat == rows[0].chat
                            && since <= m.timestamp
                            && m.timestamp <= until,
                        "window",
                    )?;
                    for (field, value) in [
                        ("account_id", m.chat.account.as_str()),
                        ("conversation_id", &m.chat.peer),
                        ("conversation_type", m.chat.kind.name()),
                    ] {
                        require(frame.get(field).is_none_or(|v| v == value), "window")?;
                    }
                }
                return Ok(rows);
            }
            _ => return Err(Error("window")),
        }
    }
    Err(Error("window"))
}

fn decode(
    record: &str,
    row: &Value,
    source: Source,
    event_id: Option<String>,
    inbox: Option<(&str, usize)>,
) -> Result<Message> {
    let chat = Conversation {
        source,
        account: name(&row["account_id"])?.to_owned(),
        kind: serde_json::from_value(row["conversation_type"].clone())?,
        peer: name(&row["conversation_id"])?.to_owned(),
    };
    let id = strong_id(
        &row[if source == Source::Wechat {
            "server_id"
        } else {
            "msg_id"
        }],
    )?;
    let (key, origin) = if let Some((digest, index)) = inbox {
        (
            key(
                &chat,
                "inbox",
                "",
                id.as_deref(),
                &[digest, &index.to_string()],
            ),
            json!({"inbox":digest,"index":index}),
        )
    } else {
        (
            key(
                &chat,
                "window",
                "",
                id.as_deref(),
                &[event_id.as_deref().ok_or(Error("window"))?],
            ),
            json!({"window":event_id}),
        )
    };
    let timestamp = Timestamp::new(row["ts"].as_number().ok_or(Error("timestamp"))?)?;
    let content = row["content"].as_str().ok_or(Error("content"))?;
    let raw_type = row
        .get("msg_type")
        .map(|x| x.as_i64().ok_or(Error("message_type")))
        .transpose()?;
    let sender: Value = [
        "sender_wxid",
        "sender_uid",
        "sender_id",
        "sender_uin",
        "is_self",
    ]
    .into_iter()
    .filter_map(|k| row.get(k).map(|v| (k.to_string(), v.clone())))
    .collect();
    let meta: Value = ["packed_info_data", "media", "media_metadata"]
        .into_iter()
        .filter_map(|k| row.get(k).map(|v| (k.to_string(), v.clone())))
        .collect();
    let media =
        (!meta.as_object().is_some_and(|m| m.is_empty())).then(|| meta.to_string().into_bytes());
    Ok(Message {
        key,
        chat,
        source_id: id,
        timestamp,
        raw: content.as_bytes().to_owned(),
        raw_type,
        kind: "text",
        text: Some(content.to_owned()),
        sender,
        record: record.to_owned(),
        origin,
        event_id,
        media,
    })
}
