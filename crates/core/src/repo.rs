//! Getting the repo onto this machine: cloning it from git. Cloning is left
//! to `git`, so credentials and transports behave exactly as they do in a
//! terminal.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, bail};

use crate::config::Config;

/// Clones `url` into `dest` and checks that the result holds a
/// `loadout.yaml`. Returns the canonical repo path.
pub fn clone(url: &str, dest: &Path) -> Result<PathBuf> {
    if dest.exists() {
        bail!("repo: {} already exists", dest.display());
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("repo: create {}", parent.display()))?;
    }
    let out = Command::new("git")
        .args(["clone", "--", url])
        .arg(dest)
        .output()
        .context("repo: run git clone")?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        bail!("repo: git clone {url}: {}", stderr.trim());
    }
    let dest =
        std::fs::canonicalize(dest).with_context(|| format!("repo: resolve {}", dest.display()))?;
    Config::load(&dest)?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clone_refuses_existing_dest() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("dotfiles");
        std::fs::create_dir(&dest).unwrap();
        let err = clone("https://example.com/x.git", &dest).unwrap_err();
        assert!(err.to_string().contains("already exists"), "{err}");
    }
}
