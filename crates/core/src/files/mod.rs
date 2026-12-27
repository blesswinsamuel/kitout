//! The files layer: plan and apply symlinks, copies and templates.
//!
//! Every target gets exactly one action. A target is a **conflict** when what
//! is on disk is neither what kitout wants nor what kitout last left there.
//! Conflicts are never overwritten without an explicit resolution.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::config::Mode;
use crate::events::ApplyEvent;
use crate::resolve::{Resolved, ResolvedFile};
use crate::secrets::Secrets;
use crate::state::{Entry, State, sha256};

mod compute;

use compute::{Desired, compute, describe, does_work};

/// Diffs larger than this are not shown.
const MAX_DIFF_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    /// Already as desired.
    Ok,
    /// Target does not exist yet.
    Create,
    /// Target is as kitout left it (or equivalent); safe to change.
    Update,
    /// Target was removed from the config and is unchanged; safe to delete.
    Remove,
    /// Needs a decision: overwrite, adopt, or skip.
    Conflict,
    /// Cannot be computed (e.g. a secret did not resolve).
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum Resolution {
    /// Back up what is on disk, then write the desired state.
    Overwrite,
    /// Copy what is on disk into the repo source, then apply.
    Adopt,
    /// Leave it for now.
    Skip,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PlanItem {
    /// Absolute target path; the key for resolutions.
    pub id: String,
    /// Target path with `~` for home.
    pub target: String,
    pub source: Option<String>,
    pub mode: Option<Mode>,
    pub profile: Option<String>,
    pub action: Action,
    pub reason: Option<String>,
    /// Unified diff from what is on disk to what will be written.
    pub diff: Option<String>,
    pub can_adopt: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// Files: links, copies and templates.
    pub items: Vec<PlanItem>,
    /// Homebrew and mise packages.
    pub packages: Vec<crate::packages::PackageItem>,
    /// macOS dock and default applications.
    pub macos: Vec<crate::macos::MacosItem>,
}

impl Plan {
    /// Every action across files, packages and macOS.
    pub fn actions(&self) -> impl Iterator<Item = Action> + '_ {
        self.items
            .iter()
            .map(|i| i.action)
            .chain(self.packages.iter().map(|i| i.action))
            .chain(self.macos.iter().map(|i| i.action))
    }

    pub fn count(&self, action: Action) -> usize {
        self.actions().filter(|a| *a == action).count()
    }

    pub fn has_changes(&self) -> bool {
        self.actions().any(|a| a != Action::Ok)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Applied,
    Unchanged,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    pub id: String,
    pub target: String,
    pub outcome: Outcome,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ApplyReport {
    pub results: Vec<ApplyResult>,
    /// Where overwritten files were moved, if any were.
    pub backup_dir: Option<String>,
}

impl ApplyReport {
    pub fn count(&self, outcome: Outcome) -> usize {
        self.results.iter().filter(|r| r.outcome == outcome).count()
    }
}

pub struct FilesContext<'a> {
    pub home: &'a Path,
    pub state_dir: &'a Path,
    pub secrets: Arc<Secrets>,
}

pub(crate) fn diff(old: &[u8], new: &[u8], target: &str) -> Option<String> {
    if old.len() + new.len() > MAX_DIFF_BYTES {
        return None;
    }
    let (Ok(old), Ok(new)) = (std::str::from_utf8(old), std::str::from_utf8(new)) else {
        return None;
    };
    let d = similar::TextDiff::from_lines(old, new);
    Some(
        d.unified_diff()
            .context_radius(3)
            .header(
                &format!("{target} (on disk)"),
                &format!("{target} (kitout)"),
            )
            .to_string(),
    )
}

pub fn plan(resolved: &Resolved, ctx: &FilesContext) -> Result<Plan> {
    let state = State::load(ctx.state_dir)?;
    Ok(Plan {
        items: compute(resolved, &state, ctx)?
            .into_iter()
            .map(|c| c.item)
            .collect(),
        ..Plan::default()
    })
}

/// Recomputes the plan and applies it. Conflicts are applied only when
/// `resolutions` says how; everything else that is safe is applied.
pub fn apply(
    resolved: &Resolved,
    ctx: &FilesContext,
    resolutions: &BTreeMap<String, Resolution>,
    on_event: &mut dyn FnMut(ApplyEvent),
) -> Result<ApplyReport> {
    let mut state = State::load(ctx.state_dir)?;
    let computed = compute(resolved, &state, ctx)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let backup_root = ctx.state_dir.join("backups").join(stamp.to_string());
    let mut report = ApplyReport::default();

    on_event(ApplyEvent::Stage {
        label: "Files".into(),
        total: computed
            .iter()
            .filter(|c| does_work(c, resolutions))
            .count(),
    });
    let mut index = 0;

    for c in computed {
        let item = &c.item;
        let path = PathBuf::from(&item.id);
        let resolution = resolutions.get(&item.id).copied();
        if does_work(&c, resolutions) {
            index += 1;
            on_event(ApplyEvent::Step {
                index,
                text: describe(&c, resolution),
                command: false,
            });
        }
        let result = (|| -> Result<Outcome> {
            match item.action {
                Action::Ok => {
                    if let Some(d) = &c.desired {
                        record(&mut state, &path, d);
                    }
                    Ok(Outcome::Unchanged)
                }
                Action::Blocked => Ok(Outcome::Skipped),
                Action::Create | Action::Update => {
                    if let Some(d) = &c.desired {
                        write(&path, d, c.file.as_ref())?;
                        record(&mut state, &path, d);
                    }
                    if c.forget {
                        state.files.remove(&path);
                    }
                    Ok(Outcome::Applied)
                }
                Action::Remove => {
                    remove(&path)?;
                    state.files.remove(&path);
                    Ok(Outcome::Applied)
                }
                Action::Conflict => match resolution {
                    None | Some(Resolution::Skip) => Ok(Outcome::Skipped),
                    Some(Resolution::Overwrite) => {
                        backup(&path, &backup_root)?;
                        match (&c.desired, &c.file) {
                            (Some(d), Some(f)) => {
                                write(&path, d, Some(f))?;
                                record(&mut state, &path, d);
                                if c.forget {
                                    state.files.remove(&path);
                                }
                            }
                            _ => {
                                if c.forget && item.mode == Some(Mode::Merge) {
                                    remove(&path)?;
                                }
                                state.files.remove(&path);
                            }
                        }
                        Ok(Outcome::Applied)
                    }
                    Some(Resolution::Adopt) => {
                        if !item.can_adopt {
                            bail!("cannot adopt this target");
                        }
                        let f = c.file.as_ref().expect("file");
                        let source_path = f
                            .source_path
                            .as_ref()
                            .ok_or_else(|| anyhow!("cannot adopt into a generated file"))?;
                        let bytes =
                            fs::read(&path).with_context(|| format!("read {}", path.display()))?;
                        fs::write(source_path, &bytes)
                            .with_context(|| format!("write {}", source_path.display()))?;
                        let d = match f.mode {
                            Mode::Link => Desired::Link(source_path.clone()),
                            _ => Desired::Content {
                                bytes,
                                private: false,
                            },
                        };
                        write(&path, &d, Some(f))?;
                        record(&mut state, &path, &d);
                        Ok(Outcome::Applied)
                    }
                },
            }
        })();
        let (outcome, message) = match result {
            Ok(o) => (o, None),
            Err(e) => {
                on_event(ApplyEvent::Output {
                    stderr: true,
                    text: format!("{e:#}"),
                });
                (Outcome::Failed, Some(format!("{e:#}")))
            }
        };
        report.results.push(ApplyResult {
            id: item.id.clone(),
            target: item.target.clone(),
            outcome,
            message: message.or_else(|| {
                (outcome == Outcome::Skipped)
                    .then(|| item.reason.clone())
                    .flatten()
            }),
        });
    }

    state.save(ctx.state_dir)?;
    if backup_root.exists() {
        report.backup_dir = Some(backup_root.display().to_string());
    }
    Ok(report)
}

fn record(state: &mut State, path: &Path, d: &Desired) {
    let entry = match d {
        Desired::Link(to) => Entry::Link { to: to.clone() },
        Desired::Content { bytes, .. } => Entry::Content {
            sha256: sha256(bytes),
        },
        Desired::Merge {
            format,
            keys,
            created,
            ..
        } => Entry::Merged {
            format: *format,
            keys: keys.clone(),
            created: *created,
        },
    };
    state.files.insert(path.to_path_buf(), entry);
}

fn existing_mode(path: &Path) -> Option<u32> {
    fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.file_type().is_file())
        .map(|m| m.permissions().mode() & 0o777)
}

fn write(path: &Path, d: &Desired, f: Option<&ResolvedFile>) -> Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| anyhow!("{} has no parent", path.display()))?;
    fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    let tmp = dir.join(format!(
        ".{}.kitout-tmp",
        path.file_name().unwrap_or_default().to_string_lossy()
    ));
    let _ = fs::remove_file(&tmp);
    match d {
        Desired::Link(to) => {
            symlink(to, &tmp).with_context(|| format!("symlink {}", tmp.display()))?;
        }
        Desired::Content { bytes, private } | Desired::Merge { bytes, private, .. } => {
            let mode = if *private {
                0o600
            } else {
                match f {
                    Some(f) if f.mode == Mode::Copy => f
                        .source_path
                        .as_deref()
                        .and_then(|p| fs::metadata(p).ok())
                        .map(|m| m.permissions().mode() & 0o777)
                        .unwrap_or(0o644),
                    _ => existing_mode(path).unwrap_or(0o644),
                }
            };
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(mode)
                .open(&tmp)
                .with_context(|| format!("create {}", tmp.display()))?;
            file.write_all(bytes)?;
            file.sync_all()?;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(mode))?;
        }
    }
    if fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
        bail!("{} is a directory; back it up first", path.display());
    }
    fs::rename(&tmp, path).with_context(|| format!("write {}", path.display()))
}

fn remove(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
        Ok(m) if m.is_dir() => bail!("{} is a directory; not removing", path.display()),
        Ok(_) => fs::remove_file(path).with_context(|| format!("remove {}", path.display())),
    }
}

/// Moves whatever is at `path` into `root`, mirroring its absolute path.
fn backup(path: &Path, root: &Path) -> Result<()> {
    if fs::symlink_metadata(path).is_err() {
        return Ok(());
    }
    let rel = path.strip_prefix("/").unwrap_or(path);
    let dest = root.join(rel);
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    }
    fs::rename(path, &dest)
        .with_context(|| format!("back up {} to {}", path.display(), dest.display()))
}

#[cfg(test)]
mod tests;
