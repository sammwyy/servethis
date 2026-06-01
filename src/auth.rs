use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// In-memory set of valid session tokens. Sessions live for the lifetime of
/// the process only, which is appropriate for a short lived local server.
#[derive(Default)]
pub struct Sessions {
    tokens: Mutex<HashSet<String>>,
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

impl Sessions {
    pub fn new() -> Self {
        Sessions {
            tokens: Mutex::new(HashSet::new()),
        }
    }

    /// Create a new opaque session token and remember it as valid.
    pub fn issue(&self) -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);

        let mut hasher = Sha256::new();
        hasher.update(nanos.to_le_bytes());
        hasher.update(count.to_le_bytes());
        let token = hex_encode(&hasher.finalize());

        if let Ok(mut set) = self.tokens.lock() {
            set.insert(token.clone());
        }
        token
    }

    /// Return true when the given token belongs to an active session.
    pub fn is_valid(&self, token: &str) -> bool {
        self.tokens
            .lock()
            .map(|set| set.contains(token))
            .unwrap_or(false)
    }
}

/// Encode bytes as a lowercase hexadecimal string.
fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

/// Extract the value of a single named cookie from a Cookie header value.
pub fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    for pair in header.split(';') {
        let pair = pair.trim();
        if let Some((key, value)) = pair.split_once('=') {
            if key.trim() == name {
                return Some(value.trim());
            }
        }
    }
    None
}
