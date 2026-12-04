//! Merges a host's profiles into one flat description of what to manage.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use anyhow::{Result, anyhow, bail};
use serde::Serialize;

use crate::config::{Config, Mode, Vars};
use crate::paths;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolved {
    pub host: String,
    pub profiles: Vec<String>,
    pub vars: Vars,
    pub files: Vec<ResolvedFile>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedFile {
    /// Absolute target path.
    pub path: PathBuf,
    /// Source path relative to the repo, as written in the config.
    pub source: String,
    /// Absolute source path.
    pub source_path: PathBuf,
    pub mode: Mode,
    /// The profile that defined this file (the last one, if several did).
    pub profile: String,
}

pub fn resolve(config: &Config, host: &str, repo: &Path, home: &Path) -> Result<Resolved> {
    let h = config.hosts.get(host).ok_or_else(|| {
        let known: Vec<_> = config.hosts.keys().map(String::as_str).collect();
        anyhow!("unknown host {host:?} (known: {})", known.join(", "))
    })?;

    let mut vars = Vars::new();
    let mut files: BTreeMap<PathBuf, ResolvedFile> = BTreeMap::new();
    for name in &h.profiles {
        let profile = &config.profiles[name];
        vars.extend(profile.vars.clone());
        for (target, entry) in &profile.files {
            let spec = entry.spec();
            let path = paths::expand(target, home);
            if !path.is_absolute() {
                bail!("profile {name:?}: target {target:?} must be absolute or start with ~/");
            }
            check_source(&spec.source).map_err(|e| anyhow!("profile {name:?}: {target}: {e}"))?;
            files.insert(
                path.clone(),
                ResolvedFile {
                    path,
                    source_path: repo.join(&spec.source),
                    source: spec.source,
                    mode: spec.mode,
                    profile: name.clone(),
                },
            );
        }
    }
    vars.extend(h.vars.clone());

    Ok(Resolved {
        host: host.to_string(),
        profiles: h.profiles.clone(),
        vars,
        files: files.into_values().collect(),
    })
}

fn check_source(source: &str) -> Result<()> {
    let p = Path::new(source);
    if p.is_absolute() {
        bail!("source {source:?} must be relative to the repo");
    }
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        bail!("source {source:?} must stay inside the repo");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CFG: &str = r#"
version: 1
hosts:
  laptop: { profiles: [base, work], vars: { name: host } }
profiles:
  base:
    vars: { name: base, editor: vim }
    files:
      ~/.zshrc: files/zshrc
      ~/.gitconfig: { source: files/gitconfig, mode: template }
  work:
    vars: { name: work }
    files:
      ~/.zshrc: files/zshrc-work
"#;

    #[test]
    fn later_profiles_and_host_vars_win() {
        let cfg = Config::parse(CFG).unwrap();
        let r = resolve(&cfg, "laptop", Path::new("/repo"), Path::new("/home/u")).unwrap();
        assert_eq!(r.vars["name"], "host");
        assert_eq!(r.vars["editor"], "vim");
        let zshrc = r
            .files
            .iter()
            .find(|f| f.path == Path::new("/home/u/.zshrc"))
            .unwrap();
        assert_eq!(zshrc.source, "files/zshrc-work");
        assert_eq!(zshrc.profile, "work");
        assert_eq!(r.files.len(), 2);
    }

    #[test]
    fn unknown_host_and_escaping_source_fail() {
        let cfg = Config::parse(CFG).unwrap();
        assert!(resolve(&cfg, "nope", Path::new("/r"), Path::new("/h")).is_err());
        let bad = Config::parse(
            "version: 1\nhosts: { h: { profiles: [p] } }\nprofiles: { p: { files: { ~/.x: ../x } } }",
        )
        .unwrap();
        assert!(resolve(&bad, "h", Path::new("/r"), Path::new("/h")).is_err());
    }

    #[test]
    fn unknown_profile_is_rejected_at_parse() {
        assert!(Config::parse("version: 1\nhosts: { h: { profiles: [missing] } }").is_err());
    }
}
