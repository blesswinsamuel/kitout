//! Machine-local paths. Uses XDG locations on macOS and Linux alike.

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};

pub fn home() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("paths: HOME is not set"))
}

fn xdg(var: &str, fallback: &str) -> Result<PathBuf> {
    match std::env::var_os(var).filter(|v| !v.is_empty()) {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => Ok(home()?.join(fallback)),
    }
}

/// `$XDG_CONFIG_HOME/loadout`
pub fn config_dir() -> Result<PathBuf> {
    Ok(xdg("XDG_CONFIG_HOME", ".config")?.join("loadout"))
}

/// `$XDG_CONFIG_HOME`, or `home/.config` — what mise and other XDG tools use.
pub fn config_home(home: &Path) -> PathBuf {
    match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => home.join(".config"),
    }
}

/// `$XDG_STATE_HOME/loadout`
pub fn state_dir() -> Result<PathBuf> {
    Ok(xdg("XDG_STATE_HOME", ".local/state")?.join("loadout"))
}

/// Expands a leading `~/` against `home`. Relative paths are rejected by the
/// caller; targets must be absolute or home-relative.
pub fn expand(path: &str, home: &Path) -> PathBuf {
    if path == "~" {
        home.to_path_buf()
    } else if let Some(rest) = path.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(path)
    }
}

/// Expands a leading `~/` against this machine's home directory.
pub fn expand_home(path: &str) -> Result<PathBuf> {
    Ok(expand(path, &home()?))
}

/// Shows `path` with `home` replaced by `~`.
pub fn display(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}
