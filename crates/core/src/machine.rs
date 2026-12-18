//! Machine-local settings: which repo and which host this machine is.
//! Stored in `$XDG_CONFIG_HOME/loadout/machine.yaml`, never in the repo.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Machine {
    pub repo: Option<PathBuf>,
    pub host: Option<String>,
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
        std::fs::write(path, text).with_context(|| format!("machine: write {}", path.display()))
    }
}

/// This machine's hostname, used to pick a default host in the app.
pub fn hostname() -> Option<String> {
    hostname::get().ok()?.into_string().ok()
}
