//! The `loadout.yaml` schema.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};

pub const CONFIG_FILE: &str = "loadout.yaml";
pub const SCHEMA_VERSION: u32 = 1;

pub type Vars = BTreeMap<String, serde_yaml_ng::Value>;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    pub version: u32,
    #[serde(default)]
    pub hosts: BTreeMap<String, Host>,
    #[serde(default)]
    pub profiles: BTreeMap<String, Profile>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Host {
    /// Profiles merged in order; later profiles win.
    #[serde(default)]
    pub profiles: Vec<String>,
    /// Template variables; win over profile variables.
    #[serde(default)]
    pub vars: Vars,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Profile {
    #[serde(default)]
    pub vars: Vars,
    /// Target path (may start with `~/`) → source in the repo.
    #[serde(default)]
    pub files: BTreeMap<String, FileEntry>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum FileEntry {
    Source(String),
    Spec(FileSpec),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FileSpec {
    pub source: String,
    #[serde(default)]
    pub mode: Mode,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Symlink the target to the source. Edits are live.
    #[default]
    Link,
    /// Copy the source to the target.
    Copy,
    /// Render the source as a template and write the result.
    Template,
}

impl FileEntry {
    pub fn spec(&self) -> FileSpec {
        match self {
            FileEntry::Source(source) => FileSpec {
                source: source.clone(),
                mode: Mode::Link,
            },
            FileEntry::Spec(spec) => spec.clone(),
        }
    }
}

impl Config {
    pub fn load(repo: &Path) -> Result<Config> {
        let path = repo.join(CONFIG_FILE);
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("config: read {}", path.display()))?;
        Config::parse(&text).with_context(|| format!("config: parse {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Config> {
        let config: Config = serde_yaml_ng::from_str(text)?;
        if config.version != SCHEMA_VERSION {
            bail!(
                "unsupported version {} (this build supports {SCHEMA_VERSION})",
                config.version
            );
        }
        for (name, host) in &config.hosts {
            for profile in &host.profiles {
                if !config.profiles.contains_key(profile) {
                    bail!("host {name:?} uses unknown profile {profile:?}");
                }
            }
        }
        Ok(config)
    }
}
