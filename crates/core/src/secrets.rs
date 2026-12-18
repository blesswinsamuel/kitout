//! Secret references. The config holds refs only; values are resolved at
//! plan/apply time and kept in memory for the length of one run.
//!
//! | Ref                          | Backend                               |
//! | ---------------------------- | ------------------------------------- |
//! | `env://NAME`                 | process environment                   |
//! | `dotenv://path#NAME`         | an env file (path may start with `~/`) |
//! | `keychain://service/account` | macOS Keychain / Linux Secret Service |
//! | `op://vault/item/field`      | 1Password CLI (`op read`)             |
//! | `age://path#key.path`        | an age-encrypted file, decrypted here |
//!
//! Paths are `~/…`, absolute, or relative to the repo. An `age` ref may name
//! its identity: `age://secrets.age#git.email?identity=op://Private/key/private key`.
//! Without one, the identities in `$AGE_KEY_FILE` are used, then
//! `~/.config/age/keys.txt`. Both age and SSH private keys are accepted.

use std::collections::HashMap;
use std::io::{BufReader, Read as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use anyhow::{Context as _, Result, anyhow, bail};

use crate::paths;

pub struct Secrets {
    home: PathBuf,
    repo: PathBuf,
    cache: Mutex<HashMap<String, String>>,
}

impl Secrets {
    pub fn new(home: PathBuf, repo: PathBuf) -> Secrets {
        Secrets {
            home,
            repo,
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn resolve(&self, reference: &str) -> Result<String> {
        if let Some(v) = self.cache.lock().unwrap().get(reference) {
            return Ok(v.clone());
        }
        let value = self
            .fetch(reference)
            .with_context(|| format!("secret {reference}"))?;
        self.cache
            .lock()
            .unwrap()
            .insert(reference.to_string(), value.clone());
        Ok(value)
    }

    fn fetch(&self, reference: &str) -> Result<String> {
        let (scheme, rest) = reference
            .split_once("://")
            .ok_or_else(|| anyhow!("not a secret ref (expected scheme://...)"))?;
        match scheme {
            "env" => std::env::var(rest).map_err(|_| anyhow!("environment variable not set")),
            "dotenv" => {
                let (file, key) = rest
                    .split_once('#')
                    .ok_or_else(|| anyhow!("expected dotenv://path#NAME"))?;
                let path = self.path(file);
                let text = std::fs::read_to_string(&path)
                    .with_context(|| format!("read {}", path.display()))?;
                parse_dotenv(&text)
                    .remove(key)
                    .ok_or_else(|| anyhow!("{key} not found in {}", path.display()))
            }
            "keychain" => {
                let (service, account) = rest
                    .split_once('/')
                    .ok_or_else(|| anyhow!("expected keychain://service/account"))?;
                keychain_get(service, account)
            }
            "op" => run("op", &["read", "--no-newline", reference]),
            "age" => {
                let (rest, identity) = match rest.split_once("?identity=") {
                    Some((rest, identity)) => (rest, Some(identity)),
                    None => (rest, None),
                };
                let (file, key) = match rest.split_once('#') {
                    Some((file, key)) => (file, Some(key)),
                    None => (rest, None),
                };
                let path = self.path(file);
                let text = self.age_decrypt(&path, identity)?;
                match key {
                    Some(key) => yaml_value(&text, key, &path),
                    None => Ok(text),
                }
            }
            other => bail!("unknown secret backend {other:?}"),
        }
    }

    /// `~/…` against home, absolute as-is, anything else inside the repo.
    fn path(&self, path: &str) -> PathBuf {
        let path = paths::expand(path, &self.home);
        if path.is_absolute() {
            path
        } else {
            self.repo.join(path)
        }
    }

    fn age_decrypt(&self, path: &Path, identity: Option<&str>) -> Result<String> {
        let (text, from) = self.age_identity(identity)?;
        let identities = age_identities(&text, &from)?;
        let file = std::fs::File::open(path).with_context(|| format!("read {}", path.display()))?;
        let decryptor =
            age::Decryptor::new_buffered(age::armor::ArmoredReader::new(BufReader::new(file)))
                .with_context(|| format!("read age header {}", path.display()))?;
        let mut reader = decryptor
            .decrypt(
                identities
                    .iter()
                    .map(|id| id.as_ref() as &dyn age::Identity),
            )
            .with_context(|| {
                format!(
                    "decrypt {}: no matching identity from {from}",
                    path.display()
                )
            })?;
        let mut out = String::new();
        reader
            .read_to_string(&mut out)
            .with_context(|| format!("decrypt {}", path.display()))?;
        Ok(out)
    }

    fn age_identity(&self, spec: Option<&str>) -> Result<(String, String)> {
        match spec {
            Some(spec) if spec.contains("://") => Ok((self.resolve(spec)?, spec.to_string())),
            Some(spec) => {
                let path = self.path(spec);
                let text = std::fs::read_to_string(&path)
                    .with_context(|| format!("read age identity {}", path.display()))?;
                Ok((text, path.display().to_string()))
            }
            None => {
                let path = match std::env::var_os("AGE_KEY_FILE") {
                    Some(file) => PathBuf::from(file),
                    None => paths::expand("~/.config/age/keys.txt", &self.home),
                };
                let text = std::fs::read_to_string(&path).with_context(|| {
                    format!(
                        "read age identity {} (set AGE_KEY_FILE or add ?identity=)",
                        path.display()
                    )
                })?;
                Ok((text, path.display().to_string()))
            }
        }
    }
}

/// Identities from an age identity file (`AGE-SECRET-KEY-…` lines) or a
/// single OpenSSH private key, which 1Password and `ssh-keygen` produce.
fn age_identities(text: &str, from: &str) -> Result<Vec<Box<dyn age::Identity>>> {
    if let Ok(file) = age::IdentityFile::from_buffer(text.as_bytes()) {
        let identities = file
            .into_identities()
            .map_err(|e| anyhow!("read age identity from {from}: {e}"))?;
        if !identities.is_empty() {
            return Ok(identities
                .into_iter()
                .map(|id| -> Box<dyn age::Identity> { id })
                .collect());
        }
    }
    let ssh = age::ssh::Identity::from_buffer(text.as_bytes(), Some(from.to_string()))
        .map_err(|e| anyhow!("parse age identity from {from}: {e}"))?;
    Ok(vec![Box::new(ssh)])
}

/// Reads `key.path` from decrypted YAML, where dots separate mapping keys.
fn yaml_value(text: &str, key: &str, path: &Path) -> Result<String> {
    let doc: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(text).with_context(|| format!("parse {}", path.display()))?;
    let mut value = &doc;
    for part in key.split('.') {
        value = value
            .get(part)
            .ok_or_else(|| anyhow!("{key}: {part} not found in {}", path.display()))?;
    }
    match value {
        serde_yaml_ng::Value::String(s) => Ok(s.clone()),
        serde_yaml_ng::Value::Number(n) => Ok(n.to_string()),
        serde_yaml_ng::Value::Bool(b) => Ok(b.to_string()),
        serde_yaml_ng::Value::Null => bail!("{key} is empty"),
        _ => bail!("{key} is not a plain value"),
    }
}

fn parse_dotenv(text: &str) -> HashMap<String, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let l = l.strip_prefix("export ").unwrap_or(l);
            let (k, v) = l.split_once('=')?;
            let v = v.trim();
            let v = v
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .or_else(|| v.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                .unwrap_or(v);
            Some((k.trim().to_string(), v.to_string()))
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn keychain_get(service: &str, account: &str) -> Result<String> {
    run(
        "security",
        &["find-generic-password", "-s", service, "-a", account, "-w"],
    )
}

#[cfg(not(target_os = "macos"))]
fn keychain_get(service: &str, account: &str) -> Result<String> {
    run(
        "secret-tool",
        &["lookup", "service", service, "account", account],
    )
}

fn run(program: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(program)
        .args(args)
        .output()
        .with_context(|| format!("run {program}"))?;
    if !out.status.success() {
        bail!(
            "{program} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let mut value = String::from_utf8(out.stdout).context("value is not UTF-8")?;
    while value.ends_with('\n') || value.ends_with('\r') {
        value.pop();
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotenv_parses_quotes_comments_and_export() {
        let env = parse_dotenv("# c\nA=1\nexport B=\"two words\"\nC='x'\n\nD = y \n");
        assert_eq!(env["A"], "1");
        assert_eq!(env["B"], "two words");
        assert_eq!(env["C"], "x");
        assert_eq!(env["D"], "y");
    }

    #[test]
    fn dotenv_ref_resolves_relative_to_home() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".env"), "TOKEN=abc\n").unwrap();
        let s = Secrets::new(dir.path().to_path_buf(), dir.path().to_path_buf());
        assert_eq!(s.resolve("dotenv://~/.env#TOKEN").unwrap(), "abc");
        assert!(s.resolve("dotenv://~/.env#MISSING").is_err());
    }

    #[test]
    fn unknown_scheme_is_an_error() {
        let s = Secrets::new(PathBuf::from("/"), PathBuf::from("/"));
        assert!(s.resolve("nope://x").is_err());
        assert!(s.resolve("plain").is_err());
    }

    use age::secrecy::ExposeSecret as _;

    const SSH_KEY: &str = "\
-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW
QyNTUxOQAAACD2aYoE0goT1F4tJUo4TyJZ8HXOfc5L3ZaxouYIzbkhzwAAAJA9nJs2PZyb
NgAAAAtzc2gtZWQyNTUxOQAAACD2aYoE0goT1F4tJUo4TyJZ8HXOfc5L3ZaxouYIzbkhzw
AAAED/busib+K30Fy2wc3SCGJg/b3GUuMh2dYU8GdrmDSgSvZpigTSChPUXi0lSjhPIlnw
dc59zkvdlrGi5gjNuSHPAAAADGxvYWRvdXQtdGVzdAE=
-----END OPENSSH PRIVATE KEY-----
";
    const SSH_PUB: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIPZpigTSChPUXi0lSjhPIlnwdc59zkvdlrGi5gjNuSHP loadout-test";

    /// Writes an age file encrypted to `identity`, returning this repo's dir.
    fn repo_with(identity: &age::x25519::Identity, plaintext: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let encrypted = age::encrypt(&identity.to_public(), plaintext.as_bytes()).unwrap();
        std::fs::write(dir.path().join("secrets.yaml.age"), encrypted).unwrap();
        dir
    }

    #[allow(deprecated)]
    #[test]
    fn age_reads_values_by_dotted_path() {
        let home = tempfile::tempdir().unwrap();
        let id = age::x25519::Identity::generate();
        std::fs::create_dir_all(home.path().join(".config/age")).unwrap();
        std::fs::write(
            home.path().join(".config/age/keys.txt"),
            id.to_string().expose_secret(),
        )
        .unwrap();
        let repo = repo_with(&id, "git:\n  email: me@example.com\n  port: 22\n");
        let s = Secrets::new(home.path().to_path_buf(), repo.path().to_path_buf());

        assert_eq!(
            s.resolve("age://secrets.yaml.age#git.email").unwrap(),
            "me@example.com"
        );
        assert_eq!(s.resolve("age://secrets.yaml.age#git.port").unwrap(), "22");
        assert_eq!(
            s.resolve("age://secrets.yaml.age").unwrap(),
            "git:\n  email: me@example.com\n  port: 22\n"
        );
        assert!(s.resolve("age://secrets.yaml.age#git").is_err());
        assert!(s.resolve("age://secrets.yaml.age#git.nope").is_err());
    }

    #[allow(deprecated)]
    #[test]
    fn age_accepts_ssh_identities_named_by_the_ref() {
        let home = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        std::fs::write(repo.path().join("id_ed25519"), SSH_KEY).unwrap();
        let recipient: age::ssh::Recipient = SSH_PUB.parse().unwrap();
        let encrypted = age::encrypt(&recipient, b"git:\n  email: ssh@example.com\n").unwrap();
        std::fs::write(repo.path().join("secrets.yaml.age"), encrypted).unwrap();
        let s = Secrets::new(home.path().to_path_buf(), repo.path().to_path_buf());

        let reference = "age://secrets.yaml.age#git.email?identity=id_ed25519";
        assert_eq!(s.resolve(reference).unwrap(), "ssh@example.com");
        // No default identity file in this home, so the bare ref cannot decrypt.
        assert!(s.resolve("age://secrets.yaml.age#git.email").is_err());
    }
}
