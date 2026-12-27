//! Machine-local settings: which repo and which host this machine is, and
//! whether its UI is served to a browser. Stored in
//! `$XDG_CONFIG_HOME/kitout/machine.yaml`, never in the repo.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::paths;

/// The port the web UI listens on unless the user picks another one.
pub const DEFAULT_WEB_PORT: u16 = 1421;

/// The web UI this machine serves to a browser.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Web {
    pub enabled: bool,
    pub port: u16,
    /// A hash from [`crate::auth::hash_password`]; the password itself is
    /// never stored.
    pub password: Option<String>,
}

impl Default for Web {
    fn default() -> Self {
        Web {
            enabled: false,
            port: DEFAULT_WEB_PORT,
            password: None,
        }
    }
}

/// A remote machine managed over SSH via `kitout rpc --stdio`.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteMachine {
    /// Unique friendly name (e.g. `dev-box`, `prod-web`).
    pub name: String,
    /// SSH target passed to `ssh` (e.g. `user@host` or `~/.ssh/config` alias).
    pub target: String,
    /// Optional SSH port (`-p`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// Optional path to the `kitout` binary on the remote machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Machine {
    pub repo: Option<PathBuf>,
    pub host: Option<String>,
    pub web: Web,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remotes: Vec<RemoteMachine>,
}

impl Machine {
    pub fn path() -> Result<PathBuf> {
        Ok(paths::config_dir()?.join("machine.yaml"))
    }

    pub fn load() -> Result<Machine> {
        Machine::load_from(&Machine::path()?)
    }

    pub fn load_from(path: &Path) -> Result<Machine> {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_yaml_ng::from_str(&text)
                .with_context(|| format!("machine: parse {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Machine::default()),
            Err(e) => Err(e).with_context(|| format!("machine: read {}", path.display())),
        }
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Machine::path()?)
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("machine: create {}", dir.display()))?;
        }
        let text = serde_yaml_ng::to_string(self)?;
        std::fs::write(path, text).with_context(|| format!("machine: write {}", path.display()))?;
        // It can carry the web UI's password hash: keep it to its owner.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                .with_context(|| format!("machine: chmod {}", path.display()))?;
        }
        Ok(())
    }
}

/// This machine's hostname, used to pick a default host in the app.
pub fn hostname() -> Option<String> {
    hostname::get().ok()?.into_string().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_settings_default_off() {
        let machine: Machine = serde_yaml_ng::from_str("repo: /repo\nhost: laptop\n").unwrap();
        assert_eq!(machine.web, Web::default());
        assert!(!machine.web.enabled);
        assert_eq!(machine.web.port, DEFAULT_WEB_PORT);
        assert!(machine.web.password.is_none());
    }

    #[test]
    fn web_settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("machine.yaml");
        let machine = Machine {
            repo: Some(PathBuf::from("/repo")),
            host: Some("laptop".into()),
            web: Web {
                enabled: true,
                port: 7000,
                password: Some("pbkdf2-sha256$1000$00$0f".into()),
            },
            remotes: vec![RemoteMachine {
                name: "dev".into(),
                target: "dev.example".into(),
                port: Some(2222),
                binary: None,
            }],
        };
        machine.save_to(&path).unwrap();
        assert_eq!(Machine::load_from(&path).unwrap(), machine);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn missing_file_is_the_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            Machine::load_from(&dir.path().join("machine.yaml")).unwrap(),
            Machine::default()
        );
    }
}
