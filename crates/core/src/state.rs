//! What loadout last applied on this machine. Used to tell safe updates
//! (the file is as loadout left it) from conflicts (someone changed it).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct State {
    #[serde(default)]
    pub files: BTreeMap<PathBuf, Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Entry {
    Link {
        to: PathBuf,
    },
    Content {
        sha256: String,
    },
    /// Keys loadout last merged into a shared config file. `keys` maps the
    /// JSON-encoded key path to the sha256 of the value written; values
    /// (including secrets) are never stored.
    Merged {
        format: crate::merge::MergeFormat,
        keys: BTreeMap<String, String>,
        created: bool,
    },
}

impl State {
    pub fn path(state_dir: &Path) -> PathBuf {
        state_dir.join("state.json")
    }

    pub fn load(state_dir: &Path) -> Result<State> {
        let path = State::path(state_dir);
        match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .with_context(|| format!("state: parse {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
            Err(e) => Err(e).with_context(|| format!("state: read {}", path.display())),
        }
    }

    pub fn save(&self, state_dir: &Path) -> Result<()> {
        std::fs::create_dir_all(state_dir)
            .with_context(|| format!("state: create {}", state_dir.display()))?;
        let path = State::path(state_dir);
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)
            .with_context(|| format!("state: write {}", tmp.display()))?;
        std::fs::rename(&tmp, &path).with_context(|| format!("state: write {}", path.display()))
    }
}

pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
