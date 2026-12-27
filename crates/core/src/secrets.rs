//! Secret references. The config holds refs only; values are resolved at
//! plan/apply time and kept in memory for the length of one run.
//!
//! | Ref                          | Backend                               |
//! | ---------------------------- | ------------------------------------- |
//! | `dotenv://path#NAME`         | an env file (path may start with `~/`) |
//! | `keychain://service/account` | macOS Keychain / Linux Secret Service |
//! | `op://vault/item/field`      | 1Password CLI (`op read`)             |
//!
//! Paths are `~/…`, absolute, or relative to the repo.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result, anyhow, bail};
use serde::Serialize;

use crate::paths;
use crate::runner::{self, Executor};

/// Backend a secret reference points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum SecretScheme {
    Dotenv,
    Keychain,
    Op,
}

impl SecretScheme {
    /// The scheme name of `reference`, when it is one kitout knows.
    pub fn parse(reference: &str) -> Option<SecretScheme> {
        match reference.split_once("://")?.0 {
            "dotenv" => Some(SecretScheme::Dotenv),
            "keychain" => Some(SecretScheme::Keychain),
            "op" => Some(SecretScheme::Op),
            _ => None,
        }
    }
}

/// What a reference is used by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum SecretUseKind {
    Provider,
    Mcp,
    Template,
}

/// One place a reference appears.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SecretUse {
    pub kind: SecretUseKind,
    /// Provider id, MCP server name, or template source path.
    pub name: String,
    /// Config key, e.g. `apiKey`, `env.NAME`, `headers.Authorization`.
    pub field: Option<String>,
}

/// A secret reference in this host's config, with whether it resolves. The
/// value itself is never included.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SecretRef {
    pub reference: String,
    pub backend: Option<SecretScheme>,
    pub resolved: bool,
    pub error: Option<String>,
    pub uses: Vec<SecretUse>,
}

/// Whether `reference` has the shape of a supported secret ref. Only checks
/// the form; [`Secrets::resolve`] is what looks the value up.
pub fn is_valid_reference(reference: &str) -> bool {
    let Some((scheme, rest)) = reference.split_once("://") else {
        return false;
    };
    match scheme {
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
    exec: Arc<dyn Executor>,
    cache: Mutex<HashMap<String, String>>,
}

impl Secrets {
    pub fn new(home: PathBuf, repo: PathBuf) -> Secrets {
        Secrets::with_executor(home, repo, Arc::new(runner::Command))
    }

    /// For tests: keychain and `op` run through `exec`.
    pub fn with_executor(home: PathBuf, repo: PathBuf, exec: Arc<dyn Executor>) -> Secrets {
        Secrets {
            home,
            repo,
            exec,
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Stores `value` in the OS keychain at a `keychain://service/account` ref.
    pub fn set_keychain(&self, reference: &str, value: &str) -> Result<()> {
        if !reference.starts_with("keychain://") {
            bail!(
                "secret: {reference:?} is not a keychain:// reference; only keychain values can be stored here"
            );
        }
        if !is_valid_reference(reference) {
            bail!(
                "secret: {reference:?} is not a valid keychain reference (expected keychain://service/account)"
            );
        }
        let (service, account) = reference
            .strip_prefix("keychain://")
            .and_then(|rest| rest.split_once('/'))
            .ok_or_else(|| anyhow!("secret: expected keychain://service/account"))?;
        if value.is_empty() {
            bail!("secret: the value for {reference} is empty");
        }
        self.write_keychain(service, account, value)
            .with_context(|| format!("secret: store {reference} in the OS keychain"))?;
        self.cache.lock().unwrap().remove(reference);
        Ok(())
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
                self.keychain_get(service, account)
            }
            "op" => self.run("op", &["read", "--no-newline", reference]),
            other => bail!("unknown secret backend {other:?}"),
        }
    }

    fn run(&self, program: &str, args: &[&str]) -> Result<String> {
        let mut value = self.exec.output(program, args)?;
        while value.ends_with('\n') || value.ends_with('\r') {
            value.pop();
        }
        Ok(value)
    }

    #[cfg(target_os = "macos")]
    fn keychain_get(&self, service: &str, account: &str) -> Result<String> {
        self.run(
            "security",
            &["find-generic-password", "-s", service, "-a", account, "-w"],
        )
    }

    #[cfg(not(target_os = "macos"))]
    fn keychain_get(&self, service: &str, account: &str) -> Result<String> {
        self.run(
            "secret-tool",
            &["lookup", "service", service, "account", account],
        )
    }

    #[cfg(target_os = "macos")]
    fn write_keychain(&self, service: &str, account: &str, value: &str) -> Result<()> {
        self.exec.output(
            "security",
            &[
                "add-generic-password",
                "-U",
                "-s",
                service,
                "-a",
                account,
                "-w",
                value,
            ],
        )?;
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    fn write_keychain(&self, service: &str, account: &str, value: &str) -> Result<()> {
        let label = format!("kitout: {service}");
        self.exec.output_input(
            "secret-tool",
            &[
                "store", "--label", &label, "service", service, "account", account,
            ],
            value,
        )?;
        Ok(())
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

    #[test]
    fn scheme_parses_known_prefixes() {
        assert_eq!(
            SecretScheme::parse("dotenv://~/.env#K"),
            Some(SecretScheme::Dotenv)
        );
        assert_eq!(
            SecretScheme::parse("keychain://service/account"),
            Some(SecretScheme::Keychain)
        );
        assert_eq!(
            SecretScheme::parse("op://vault/item/field"),
            Some(SecretScheme::Op)
        );
        assert_eq!(SecretScheme::parse("plain"), None);
    }

    #[test]
    fn set_keychain_rejects_non_keychain_refs_and_empty_values() {
        let fake = Arc::new(runner::fake::Fake::default());
        let s = Secrets::with_executor(PathBuf::from("/"), PathBuf::from("/"), fake.clone());
        assert!(s.set_keychain("dotenv://~/.env#K", "v").is_err());
        assert!(s.set_keychain("keychain://only-service", "v").is_err());
        assert!(s.set_keychain("keychain://service/account", "").is_err());
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn set_keychain_writes_and_invalidates_the_cache() {
        #[cfg(target_os = "macos")]
        let lookup = "security find-generic-password -s svc -a acct -w";
        #[cfg(target_os = "macos")]
        let store = "security add-generic-password -U -s svc -a acct -w new";
        #[cfg(not(target_os = "macos"))]
        let lookup = "secret-tool lookup service svc account acct";
        #[cfg(not(target_os = "macos"))]
        let store = "secret-tool store --label kitout: svc service svc account acct";

        let fake = Arc::new(runner::fake::Fake::new(
            &[],
            &[(lookup, "old\n"), (store, "")],
        ));
        let s = Secrets::with_executor(PathBuf::from("/"), PathBuf::from("/"), fake.clone());
        assert_eq!(s.resolve("keychain://svc/acct").unwrap(), "old");
        s.set_keychain("keychain://svc/acct", "new").unwrap();
        assert_eq!(s.resolve("keychain://svc/acct").unwrap(), "old");
        assert_eq!(
            fake.calls(),
            vec![lookup.to_string(), store.to_string(), lookup.to_string()]
        );
    }
}
