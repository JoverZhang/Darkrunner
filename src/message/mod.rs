pub(crate) mod decode;
mod identity;
mod time;
pub use time::Timestamp;

use crate::{Error, Result};
pub use identity::{key, strong_id};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Wechat,
    Qq,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Direct,
    Group,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Hash, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct Conversation {
    pub source: Source,
    #[serde(deserialize_with = "crate::driver::protocol::text")]
    pub account: String,
    pub kind: Kind,
    #[serde(deserialize_with = "crate::driver::protocol::text")]
    pub peer: String,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::Wechat => "wechat",
            Self::Qq => "qq",
        }
    }
}
impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Group => "group",
        }
    }
}

pub struct Message {
    pub key: String,
    pub chat: Conversation,
    pub source_id: Option<String>,
    pub timestamp: Timestamp,
    pub raw: Vec<u8>,
    pub raw_type: Option<i64>,
    pub kind: &'static str,
    pub text: Option<String>,
    pub sender: Value,
    pub record: String,
    pub origin: Value,
    pub event_id: Option<String>,
    pub media: Option<Vec<u8>>,
}

pub fn name(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error("identifier"))
}
