//! The web UI's password: a PBKDF2 hash in `machine.yaml`, never the password
//! itself. Browser sessions use random tokens, of which only a hash is kept,
//! in `$XDG_STATE_HOME/loadout/web-sessions.json`, so signing in survives a
//! server restart. Changing the password ends every session.

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, anyhow};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

/// Rounds for new hashes. Verification uses the count stored in the hash, so
/// this can be raised later without invalidating existing passwords.
const ROUNDS: u32 = 210_000;
const SALT_LEN: usize = 16;
const KEY_LEN: usize = 32;
const ALGORITHM: &str = "pbkdf2-sha256";

/// Hashes `password` for storage: `pbkdf2-sha256$<rounds>$<salt>$<key>`, with
/// salt and key in hex.
pub fn hash_password(password: &str) -> Result<String> {
    hash_with(password, ROUNDS, &random_bytes(SALT_LEN)?)
}

/// True when `password` matches a hash made by [`hash_password`].
pub fn verify_password(password: &str, stored: &str) -> bool {
    let Some((rounds, salt, key)) = parse(stored) else {
        return false;
    };
    let mut hash = vec![0u8; key.len()];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, rounds, &mut hash);
    constant_time_eq(&hash, &key)
}

/// A fresh session token: 32 random bytes, hex.
pub fn random_token() -> Result<String> {
    Ok(hex(&random_bytes(32)?))
}

/// Live sessions are capped so the store cannot grow without end; the oldest
/// session is dropped first.
pub const MAX_SESSIONS: usize = 64;

/// The sessions signed in to the web UI, persisted across server restarts.
#[derive(Debug)]
pub struct Sessions {
    path: PathBuf,
    /// Digest of the password hash the sessions belong to, or `None` when no
    /// password is set and every request is let through.
    password: Option<String>,
    /// Digests of the live session tokens, oldest first.
    tokens: Vec<String>,
}

/// What [`Sessions`] writes to disk. Holds no usable token or password.
#[derive(Deserialize, Serialize)]
struct Saved {
    password: String,
    tokens: Vec<String>,
}

impl Sessions {
    pub fn path(state_dir: &Path) -> PathBuf {
        state_dir.join("web-sessions.json")
    }

    /// Loads the sessions for `password` (a hash from [`hash_password`]).
    /// Sessions from another password are forgotten, and a missing or
    /// unreadable file simply starts empty.
    pub fn load(state_dir: &Path, password: Option<&str>) -> Sessions {
        let path = Sessions::path(state_dir);
        let Some(password) = password else {
            return Sessions {
                path,
                password: None,
                tokens: Vec::new(),
            };
        };
        let digest = crate::state::sha256(password.as_bytes());
        let tokens = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok())
            .filter(|saved| saved.password == digest)
            .map(|saved| saved.tokens)
            .unwrap_or_default();
        Sessions {
            path,
            password: Some(digest),
            tokens,
        }
    }

    pub fn authorizes(&self, token: Option<&str>) -> bool {
        if self.password.is_none() {
            return true;
        }
        let Some(token) = token else {
            return false;
        };
        let digest = crate::state::sha256(token.as_bytes());
        self.tokens.contains(&digest)
    }

    /// Starts a session for `token` and saves it. Without a password there is
    /// nothing to remember.
    pub fn insert(&mut self, token: &str) -> Result<()> {
        if self.password.is_none() {
            return Ok(());
        }
        self.tokens.push(crate::state::sha256(token.as_bytes()));
        if self.tokens.len() > MAX_SESSIONS {
            let excess = self.tokens.len() - MAX_SESSIONS;
            self.tokens.drain(..excess);
        }
        self.save()
    }

    fn save(&self) -> Result<()> {
        let Some(password) = &self.password else {
            return Ok(());
        };
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("auth: create {}", dir.display()))?;
        }
        let saved = Saved {
            password: password.clone(),
            tokens: self.tokens.clone(),
        };
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&saved)?)
            .with_context(|| format!("auth: write {}", tmp.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))
                .with_context(|| format!("auth: chmod {}", tmp.display()))?;
        }
        std::fs::rename(&tmp, &self.path)
            .with_context(|| format!("auth: write {}", self.path.display()))
    }
}

/// Bytes from the OS, used for salts and session tokens.
pub fn random_bytes(len: usize) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; len];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut buf))
        .context("auth: read /dev/urandom")?;
    Ok(buf)
}

fn hash_with(password: &str, rounds: u32, salt: &[u8]) -> Result<String> {
    if password.is_empty() {
        return Err(anyhow!("auth: password is empty"));
    }
    let mut key = [0u8; KEY_LEN];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, rounds, &mut key);
    Ok(format!("{ALGORITHM}${rounds}${}${}", hex(salt), hex(&key)))
}

/// Splits a stored hash into its rounds, salt and key. Anything malformed is
/// rejected rather than guessed at.
fn parse(stored: &str) -> Option<(u32, Vec<u8>, Vec<u8>)> {
    let mut parts = stored.split('$');
    if parts.next()? != ALGORITHM {
        return None;
    }
    let rounds: u32 = parts.next()?.parse().ok()?;
    if rounds == 0 || rounds > 1_000_000 {
        return None;
    }
    let salt = unhex(parts.next()?)?;
    let key = unhex(parts.next()?)?;
    if parts.next().is_some() || salt.is_empty() || !(16..=64).contains(&key.len()) {
        return None;
    }
    Some((rounds, salt, key))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks(2) {
        out.push(digit(pair[0])? << 4 | digit(pair[1])?);
    }
    Some(out)
}

fn digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Compares without leaking where the first difference is.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let salt = [7u8; SALT_LEN];
        let stored = hash_with("hunter2", 1_000, &salt).unwrap();
        assert!(stored.starts_with("pbkdf2-sha256$1000$"));
        assert!(verify_password("hunter2", &stored));
        assert!(!verify_password("hunter3", &stored));
    }

    #[test]
    fn salts_change_the_hash() {
        let one = hash_with("hunter2", 1_000, &[1u8; SALT_LEN]).unwrap();
        let two = hash_with("hunter2", 1_000, &[2u8; SALT_LEN]).unwrap();
        assert_ne!(one, two);
    }

    #[test]
    fn malformed_hashes_never_verify() {
        for stored in [
            "",
            "hunter2",
            "sha256$1$00$00",
            "pbkdf2-sha256$0$0f$0f",
            "pbkdf2-sha256$1$$",
            "pbkdf2-sha256$abc$0f$0f",
            "pbkdf2-sha256$1000$0f$0f$00",
            "pbkdf2-sha256$1000$00$zz",
            &format!("pbkdf2-sha256$1000$00${}", "0f".repeat(8)),
        ] {
            assert!(!verify_password("hunter2", stored), "{stored:?}");
        }
    }

    #[test]
    fn tokens_are_long_and_differ() {
        let one = random_token().unwrap();
        let two = random_token().unwrap();
        assert_eq!(one.len(), 64);
        assert_ne!(one, two);
    }

    #[test]
    fn sessions_survive_a_reload() {
        let dir = tempfile::tempdir().unwrap();
        let hash = hash_password("hunter2").unwrap();
        let mut sessions = Sessions::load(dir.path(), Some(&hash));
        assert!(!sessions.authorizes(None));
        sessions.insert("good").unwrap();
        assert!(sessions.authorizes(Some("good")));

        let reloaded = Sessions::load(dir.path(), Some(&hash));
        assert!(reloaded.authorizes(Some("good")));
        assert!(!reloaded.authorizes(Some("bad")));
    }

    #[test]
    fn the_session_file_holds_no_usable_token() {
        let dir = tempfile::tempdir().unwrap();
        let hash = hash_password("hunter2").unwrap();
        let mut sessions = Sessions::load(dir.path(), Some(&hash));
        sessions.insert("good").unwrap();
        let text = std::fs::read_to_string(Sessions::path(dir.path())).unwrap();
        assert!(!text.contains("good"), "{text}");
        assert!(!text.contains("hunter2"), "{text}");
    }

    #[test]
    fn a_new_password_ends_old_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let old = hash_password("hunter2").unwrap();
        let mut sessions = Sessions::load(dir.path(), Some(&old));
        sessions.insert("good").unwrap();

        let new = hash_password("hunter2").unwrap();
        let reloaded = Sessions::load(dir.path(), Some(&new));
        assert!(!reloaded.authorizes(Some("good")));
    }

    #[test]
    fn the_oldest_session_is_dropped_first() {
        let dir = tempfile::tempdir().unwrap();
        let hash = hash_password("hunter2").unwrap();
        let mut sessions = Sessions::load(dir.path(), Some(&hash));
        for n in 0..MAX_SESSIONS + 2 {
            sessions.insert(&format!("token-{n}")).unwrap();
        }
        let reloaded = Sessions::load(dir.path(), Some(&hash));
        assert!(!reloaded.authorizes(Some("token-0")));
        assert!(!reloaded.authorizes(Some("token-1")));
        assert!(reloaded.authorizes(Some("token-2")));
        assert!(reloaded.authorizes(Some(&format!("token-{}", MAX_SESSIONS + 1))));
    }
}
