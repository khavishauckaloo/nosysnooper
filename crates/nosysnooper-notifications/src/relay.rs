//! Relay client. The relay only ever sees ciphertext: envelopes are sealed
//! with a key shared at pairing and bound to their channel and direction.

use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::time::Duration;

/// The channel is derived from the write token, so only its holder can post.
pub fn channel_id(write_token: &str) -> String {
    nosysnooper_security::sha256_hex(write_token.as_bytes())[..32].to_string()
}

pub struct Relay<'a> {
    pub url: &'a str,
    pub secret: Option<&'a str>,
}

impl Relay<'_> {
    fn agent() -> ureq::Agent {
        ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).redirects(0).build()
    }

    fn request(&self, method: &str, path: &str) -> ureq::Request {
        let mut r = Self::agent().request(method, &format!("{}{path}", self.url.trim_end_matches('/')));
        if let Some(s) = self.secret {
            r = r.set("X-Relay-Secret", s);
        }
        r
    }

    pub fn publish(&self, write: &str, read: &str, key: &[u8; 32], payload: &serde_json::Value) -> Result<()> {
        let ch = channel_id(write);
        let sealed = nosysnooper_security::seal_gcm(key, &format!("{ch}:down"), payload.to_string().as_bytes())?;
        self.request("POST", &format!("/c/{ch}/down"))
            .set("Authorization", &format!("Bearer {write}"))
            .set("X-Read-Hash", &nosysnooper_security::sha256_hex(read.as_bytes()))
            .send_string(&STANDARD.encode(sealed))
            .map_err(|e| anyhow!("relay: {e}"))?;
        Ok(())
    }

    /// Replaces the computer's status on the relay.
    pub fn set_state(&self, write: &str, read: &str, key: &[u8; 32], state: &serde_json::Value) -> Result<()> {
        let ch = channel_id(write);
        let sealed = nosysnooper_security::seal_gcm(key, &format!("{ch}:state"), state.to_string().as_bytes())?;
        self.request("POST", &format!("/c/{ch}/state"))
            .set("Authorization", &format!("Bearer {write}"))
            .set("X-Read-Hash", &nosysnooper_security::sha256_hex(read.as_bytes()))
            .send_string(&STANDARD.encode(sealed))
            .map_err(|e| anyhow!("relay: {e}"))?;
        Ok(())
    }

    /// Commands the phone posted upstream. Envelopes that fail to
    /// authenticate are dropped.
    pub fn commands(&self, write: &str, key: &[u8; 32], after: i64) -> Result<Vec<(i64, serde_json::Value)>> {
        let ch = channel_id(write);
        let body: serde_json::Value = self
            .request("GET", &format!("/c/{ch}/up?after={after}"))
            .set("Authorization", &format!("Bearer {write}"))
            .call()
            .map_err(|e| anyhow!("relay: {e}"))?
            .into_string()
            .map_err(Into::into)
            .and_then(|s| serde_json::from_str(&s).map_err(anyhow::Error::from))?;
        let mut out = Vec::new();
        for m in body["messages"].as_array().into_iter().flatten() {
            let (Some(n), Some(data)) = (m["n"].as_i64(), m["data"].as_str()) else { continue };
            let plain = STANDARD
                .decode(data)
                .ok()
                .and_then(|b| nosysnooper_security::open_gcm(key, &format!("{ch}:up"), &b).ok())
                .and_then(|p| serde_json::from_slice(&p).ok());
            out.push((n, plain.unwrap_or(serde_json::Value::Null)));
        }
        Ok(out)
    }
}
