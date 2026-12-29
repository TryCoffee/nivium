//! Requests of the browser's own, and what comes back. (Chromium's helper, which does some of them, includes this file, too.)

use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    #[serde(with = "bytes")]
    pub body: Vec<u8>,
    pub patience: Duration,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Answer {
    pub status: u16,
    pub etag: String,
    #[serde(with = "bytes")]
    pub body: Vec<u8>,
}

/// Of a download too big for memory.
#[derive(Debug, Serialize, Deserialize)]
pub enum Part {
    /// How much of it there is, of how much in all (0 where the server does not say).
    Progress(u64, u64),
    Bytes(#[serde(with = "bytes")] Vec<u8>),
    /// The end: whether all of it came.
    End(bool),
}

mod bytes {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'d, D: Deserializer<'d>>(from: D) -> Result<Vec<u8>, D::Error> {
        STANDARD.decode(String::deserialize(from)?).map_err(serde::de::Error::custom)
    }
}
