use crate::{
    Error, Result,
    archive::Writer,
    message::{Conversation, Kind, Message, Source, Timestamp, key, name, strong_id},
    paths, require,
};
use serde_json::{Value, json, value::RawValue};
use sha2::{Digest, Sha256};
use std::{
    io::{self, IsTerminal, Read},
    os::unix::fs::MetadataExt,
    path::Path,
};

const INPUT_LIMIT: usize = 16 * 1024 * 1024;

// The same four fields as chatlog-keeper's private receive request.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    source: Source,
    account_id: String,
    conversation_type: Kind,
    conversation_id: String,
}

struct Selection {
    chat: Conversation,
    since: u64,
    until: u64,
}

impl Selection {
    fn check_record(&self, message: &Message, record: &Value) -> Result<()> {
        let chat = &self.chat;
        require(
            message.chat == *chat
                && record.get("source").is_none_or(|v| v == chat.source.name())
                && record.get("chat_uid").is_none_or(|v| v == &chat.peer)
                && record
                    .get("is_group_chat")
                    .is_none_or(|v| v == (chat.kind == Kind::Group))
                && record.get("decode_status").is_none()
                && record.get("decode_error_code").is_none()
                && record["source_offset"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty()),
            "scope",
        )?;
        // The upstream window can name an attachment without its bytes.
        // Keep the whole window pending until we can link the actual media.
        require(
            !(chat.source == Source::Wechat && message.raw_type == Some(3))
                && record["attachment_meta"].is_null()
                && message.media.is_none(),
            "unsupported_media",
        )?;
        require(
            chat.source != Source::Wechat || message.raw_type == Some(1),
            "unsupported_type",
        )
    }
}

pub fn receive(request: &Path, since: u64, until: u64, store: &Path) -> Result<()> {
    let (request, store) = paths::disjoint(request, store)?;
    // The upstream CLI accepts inclusive Unix seconds through year 9999.
    require(since <= until && until <= 253_402_300_799, "scope")?;
    let file = paths::regular(&request, false)?;
    let meta = file.metadata()?;
    // SAFETY: geteuid has no preconditions or side effects.
    require(
        meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
        "private_request",
    )?;
    let mut bytes = Vec::new();
    file.take(16_385).read_to_end(&mut bytes)?;
    require(bytes.len() <= 16_384, "input_limit")?;
    let req: Request = serde_json::from_slice(&bytes)?;
    for id in [&req.account_id, &req.conversation_id] {
        require(
            !id.is_empty()
                && id.trim() == id
                && id.chars().count() <= 512
                && !id.chars().any(char::is_control)
                && id != "unknown"
                && !id.ends_with("...")
                && !id.ends_with('\u{2026}'),
            "scope",
        )?;
    }
    require(
        req.source != Source::Wechat
            || req.conversation_id.ends_with("@chatroom") == (req.conversation_type == Kind::Group),
        "scope",
    )?;
    let selection = Selection {
        chat: Conversation {
            source: req.source,
            account: req.account_id,
            kind: req.conversation_type,
            peer: req.conversation_id,
        },
        since,
        until,
    };
    require(!io::stdin().is_terminal(), "usage")?;
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take(INPUT_LIMIT as u64 + 1)
        .read_to_end(&mut input)?;
    require(input.len() <= INPUT_LIMIT, "input_limit")?;
    let rows = window(&input, Some(&selection))?;
    Writer::acquire(&store)?.initialize()?.commit_import(rows)
}

pub fn import(input: &Path, format: &str, store: &Path) -> Result<()> {
    let (input, store) = paths::disjoint(input, store)?;
    let bytes = paths::read_bounded(&input, INPUT_LIMIT)?;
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
        "window" => window(&bytes, None)?,
        _ => return Err(Error("usage")),
    };
    Writer::acquire(&store)?.initialize()?.commit_import(rows)
}

fn window(bytes: &[u8], selection: Option<&Selection>) -> Result<Vec<Message>> {
    let text = std::str::from_utf8(bytes).map_err(|_| Error("json"))?;
    let mut rows = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let frame: Value = serde_json::from_str(line)?;
        let source: Source = serde_json::from_value(frame["source"].clone())?;
        if let Some(expected) = selection {
            require(source == expected.chat.source, "scope")?;
        }
        match frame["event"].as_str() {
            Some("message") => {
                let record = &frame["record"];
                let message = decode(
                    line,
                    record,
                    source,
                    Some(name(&frame["event_id"])?.to_owned()),
                    None,
                )?;
                if let Some(expected) = selection {
                    expected.check_record(&message, record)?;
                }
                rows.push(message);
            }
            Some("window_end") => {
                if let Some(expected) = selection {
                    require(
                        frame["since"].as_u64() == Some(expected.since)
                            && frame["until"].as_u64() == Some(expected.until),
                        "scope",
                    )?;
                }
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
                }
                // Upstream omits the chat fields on window_end. If present,
                // check them even for a scoped window with no messages.
                let chat = selection
                    .map(|s| &s.chat)
                    .or_else(|| rows.first().map(|m| &m.chat));
                if let Some(chat) = chat {
                    for (field, value) in [
                        ("account_id", chat.account.as_str()),
                        ("conversation_id", &chat.peer),
                        ("conversation_type", chat.kind.name()),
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
    let mut sender: Value = [
        "sender_wxid",
        "sender_uid",
        "sender_id",
        "sender_uin",
        "is_self",
    ]
    .into_iter()
    .filter_map(|k| row.get(k).map(|v| (k.to_string(), v.clone())))
    .collect();
    if source == Source::Qq
        && let Some(number) = row.get("sender_qq")
    {
        sender["sender_qq"] = number.clone();
    }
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
