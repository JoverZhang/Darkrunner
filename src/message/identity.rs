use super::Conversation;
use crate::{Error, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub fn strong_id(x: &Value) -> Result<Option<String>> {
    match x {
        Value::Null => Ok(None),
        Value::String(s) if s.is_empty() || s == "0" => Ok(None),
        Value::String(s) => Ok(Some(s.clone())),
        Value::Number(n) if !n.as_str().contains(['.', 'e', 'E']) => {
            Ok((n.as_str() != "0" && n.as_str() != "-0").then(|| n.to_string()))
        }
        _ => Err(Error("invalid_id")),
    }
}

pub fn key(
    chat: &Conversation,
    namespace: &str,
    dataset: &str,
    id: Option<&str>,
    fallback: &[&str],
) -> String {
    let mut hash = Sha256::new();
    let mut add = |v: &str| {
        hash.update((v.len() as u64).to_be_bytes());
        hash.update(v.as_bytes());
    };
    for v in [
        "message-v1",
        chat.source.name(),
        &chat.account,
        chat.kind.name(),
        &chat.peer,
        namespace,
        dataset,
    ] {
        add(v);
    }
    match id {
        Some(value) => {
            add("strong");
            add(value);
        }
        None => {
            add("weak");
            for part in fallback {
                add(part);
            }
        }
    }
    hex::encode(hash.finalize())
}
