//! The web UI's password: a PBKDF2 hash in `machine.yaml`, never the password
//! itself. Browser sessions use random tokens, held in memory by the server.

use std::fmt::Write as _;
use std::io::Read as _;

use anyhow::{Context as _, Result, anyhow};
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
}
