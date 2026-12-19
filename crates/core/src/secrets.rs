//! Secret references. The config holds refs only; values are resolved at
//! plan/apply time and kept in memory for the length of one run.
//!
//! | Ref                          | Backend                               |
//! | ---------------------------- | ------------------------------------- |
//! | `env://NAME`                 | process environment                   |
//! | `dotenv://path#NAME`         | an env file (path may start with `~/`) |
//! | `keychain://service/account` | macOS Keychain / Linux Secret Service |
//! | `op://vault/item/field`      | 1Password CLI (`op read`)             |
//!
//! Paths are `~/…`, absolute, or relative to the repo.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

use anyhow::{Context as _, Result, anyhow, bail};

use crate::paths;

/// Whether `reference` has the shape of a supported secret ref. Only checks
/// the form; [`Secrets::resolve`] is what looks the value up.
pub fn is_valid_reference(reference: &str) -> bool {
    let Some((scheme, rest)) = reference.split_once("://") else {
        return false;
    };
    match scheme {
        "env" => !rest.is_empty() && !rest.chars().any(char::is_whitespace),
        "dotenv" => rest
            .split_once('#')
            .is_some_and(|(file, key)| !file.is_empty() && !key.is_empty()),
        "keychain" => rest
            .split_once('/')
            .is_some_and(|(service, account)| !service.is_empty() && !account.is_empty()),
        "op" => !rest.is_empty(),
        _ => false,
    }
}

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
}
