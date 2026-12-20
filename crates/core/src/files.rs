//! The files layer: plan and apply symlinks, copies and templates.
//!
//! Every target gets exactly one action. A target is a **conflict** when what
//! is on disk is neither what loadout wants nor what loadout last left there.
//! Conflicts are never overwritten without an explicit resolution.

use std::collections::{BTreeMap, BTreeSet};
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
use crate::merge::{self, MergeEdit, MergeFormat, MergeSpec};
use crate::paths;
use crate::resolve::{Resolved, ResolvedFile};
use crate::secrets::Secrets;
use crate::state::{Entry, State, sha256};
use crate::template::{self, TemplateContext};

/// Diffs larger than this are not shown.
const MAX_DIFF_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    /// Already as desired.
    Ok,
    /// Target does not exist yet.
    Create,
    /// Target is as loadout left it (or equivalent); safe to change.
    Update,
    /// Target was removed from the config and is unchanged; safe to delete.
    Remove,
    /// Needs a decision: overwrite, adopt, or skip.
    Conflict,
    /// Cannot be computed (e.g. a secret did not resolve).
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Resolution {
    /// Back up what is on disk, then write the desired state.
    Overwrite,
    /// Copy what is on disk into the repo source, then apply.
    Adopt,
    /// Leave it for now.
    Skip,
}

#[derive(Debug, Clone, Serialize)]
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

#[derive(Debug, Clone, Default, Serialize)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Applied,
    Unchanged,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    pub id: String,
    pub target: String,
    pub outcome: Outcome,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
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

enum Desired {
    Link(PathBuf),
    Content {
        bytes: Vec<u8>,
        private: bool,
    },
    /// A shared config file with loadout's keys merged in. `keys` maps the
    /// JSON-encoded key path to the sha256 of the value written.
    Merge {
        bytes: Vec<u8>,
        private: bool,
        format: MergeFormat,
        keys: BTreeMap<String, String>,
        created: bool,
    },
}

enum Disk {
    Missing,
    Symlink(PathBuf),
    File(Vec<u8>),
    Dir,
    Other,
}

impl Disk {
    fn read(path: &Path) -> Result<Disk> {
        let meta = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Disk::Missing),
            Err(e) => return Err(e).with_context(|| format!("files: stat {}", path.display())),
        };
        let ft = meta.file_type();
        Ok(if ft.is_symlink() {
            Disk::Symlink(fs::read_link(path)?)
        } else if ft.is_file() {
            Disk::File(fs::read(path).with_context(|| format!("files: read {}", path.display()))?)
        } else if ft.is_dir() {
            Disk::Dir
        } else {
            Disk::Other
        })
    }

    fn matches(&self, entry: &Entry) -> bool {
        match (self, entry) {
            (Disk::Symlink(cur), Entry::Link { to }) => cur == to,
            (Disk::File(bytes), Entry::Content { sha256: h }) => &sha256(bytes) == h,
            _ => false,
        }
    }

    fn describe(&self) -> String {
        match self {
            Disk::Missing => "is missing".into(),
            Disk::Symlink(to) => format!("is a symlink to {}", to.display()),
            Disk::File(_) => "is a file".into(),
            Disk::Dir => "is a directory".into(),
            Disk::Other => "is a special file".into(),
        }
    }
}

struct Computed {
    item: PlanItem,
    desired: Option<Desired>,
    file: Option<ResolvedFile>,
    /// Drop the state entry after applying (pruning a file removed from config).
    forget: bool,
}

fn desired_for(
    f: &ResolvedFile,
    resolved: &Resolved,
    ctx: &FilesContext,
) -> std::result::Result<Desired, String> {
    let source = f.source.as_deref().unwrap_or("generated");
    let source_path = || f.source_path.as_ref().ok_or("no source file");
    match f.mode {
        Mode::Link => {
            let source_path = source_path()?;
            if fs::symlink_metadata(source_path).is_err() {
                return Err(format!("source {source} does not exist"));
            }
            Ok(Desired::Link(source_path.clone()))
        }
        Mode::Copy => fs::read(source_path()?)
            .map(|bytes| Desired::Content {
                bytes,
                private: false,
            })
            .map_err(|e| format!("read source {source}: {e}")),
        Mode::Template => {
            let text = fs::read_to_string(source_path()?)
                .map_err(|e| format!("read source {source}: {e}"))?;
            let home = ctx.home.display().to_string();
            let tctx = TemplateContext {
                vars: &resolved.vars,
                host: &resolved.host,
                home: &home,
            };
            template::render(source, &text, &tctx, ctx.secrets.clone())
                .map(|r| Desired::Content {
                    bytes: r.text.into_bytes(),
                    private: r.uses_secrets,
                })
                .map_err(|e| format!("{e:#}"))
        }
        Mode::Generated => f
            .generated
            .clone()
            .map(|text| Desired::Content {
                bytes: text.into_bytes(),
                private: false,
            })
            .ok_or_else(|| "nothing to generate".to_string()),
        Mode::Merge => Err("merge files are planned separately".into()),
    }
}

/// Plans the key-level merge of `spec` into a shared config file.
fn merge_plan(
    spec: &MergeSpec,
    entry: Option<&Entry>,
    disk: &Disk,
    target: &str,
    ctx: &FilesContext,
) -> std::result::Result<(Action, Option<String>, Option<String>, Desired), String> {
    let mut resolved_ops: Vec<(&[String], serde_json::Value)> = Vec::new();
    let mut desired_keys = BTreeMap::new();
    let mut private = false;
    for op in &spec.ops {
        let value = match &op.value {
            merge::MergeValue::Literal(v) => v.clone(),
            merge::MergeValue::Secret(reference) => {
                let secret = ctx
                    .secrets
                    .resolve(reference)
                    .map_err(|e| format!("{e:#}"))?;
                private = true;
                serde_json::Value::String(secret)
            }
        };
        desired_keys.insert(merge::path_key(&op.path), merge::value_hash(&value));
        resolved_ops.push((op.path.as_slice(), value));
    }

    let (prev_keys, prev_created) = match entry {
        Some(Entry::Merged {
            format,
            keys,
            created,
        }) if *format == spec.format => (keys.clone(), *created),
        _ => (BTreeMap::new(), false),
    };

    let (base_text, forced, is_new_file) = match disk {
        Disk::Missing => (String::new(), None, true),
        Disk::File(bytes) => {
            let text = std::str::from_utf8(bytes)
                .map_err(|_| format!("{target} is not valid UTF-8"))?
                .to_string();
            (text, None, false)
        }
        other => (
            String::new(),
            Some(format!(
                "already exists and is not a regular file ({})",
                other.describe()
            )),
            false,
        ),
    };
    let created = is_new_file || prev_created;

    let doc = merge::parse_doc(&base_text, spec.format)
        .map_err(|e| format!("existing file cannot be merged: {e}"))?;

    let mut edits: Vec<MergeEdit> = Vec::new();
    let mut conflicts: Vec<String> = Vec::new();
    for (path, value) in &resolved_ops {
        let key = merge::path_key(path);
        let cur = merge::get_path(&doc, path);
        if let Some(cur) = &cur
            && let Some(want) = desired_keys.get(&key)
            && merge::value_hash(cur) == *want
        {
            continue;
        }
        if let Some(cur) = &cur {
            let cur_hash = merge::value_hash(cur);
            if prev_keys.get(&key) != Some(&cur_hash) {
                let name = merge::display_path(path);
                if prev_keys.contains_key(&key) {
                    conflicts.push(format!("{name} changed since last apply"));
                } else {
                    conflicts.push(format!("{name} is already set and not managed by loadout"));
                }
            }
        }
        edits.push(MergeEdit::Set {
            path: path.to_vec(),
            value: value.clone(),
        });
    }
    for (key, old_hash) in &prev_keys {
        if desired_keys.contains_key(key) {
            continue;
        }
        let path = merge::decode_path(key);
        let Some(cur) = merge::get_path(&doc, &path) else {
            continue;
        };
        if merge::value_hash(&cur) != *old_hash {
            conflicts.push(format!(
                "{} changed since last apply",
                merge::display_path(&path)
            ));
        }
        edits.push(MergeEdit::Remove { path });
    }

    let new_text = if edits.is_empty() {
        base_text.clone()
    } else {
        merge::apply_edits(&base_text, spec.format, &edits)
            .map_err(|e| format!("cannot merge into {target}: {e}"))?
    };

    let (action, reason) = if let Some(forced) = forced {
        let mut parts = vec![forced];
        parts.extend(conflicts);
        (Action::Conflict, Some(parts.join("; ")))
    } else if !conflicts.is_empty() {
        (Action::Conflict, Some(conflicts.join("; ")))
    } else if is_new_file {
        (Action::Create, None)
    } else if edits.is_empty() {
        (Action::Ok, None)
    } else {
        (Action::Update, None)
    };
    let diff = if private {
        None
    } else {
        diff(base_text.as_bytes(), new_text.as_bytes(), target)
    };
    let desired = Desired::Merge {
        bytes: new_text.into_bytes(),
        private,
        format: spec.format,
        keys: desired_keys,
        created,
    };
    Ok((action, reason, diff, desired))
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
                &format!("{target} (loadout)"),
            )
            .to_string(),
    )
}

fn compute(resolved: &Resolved, state: &State, ctx: &FilesContext) -> Result<Vec<Computed>> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();

    for f in &resolved.files {
        seen.insert(f.path.clone());
        let target = paths::display(&f.path, ctx.home);
        let mut item = PlanItem {
            id: f.path.display().to_string(),
            target: target.clone(),
            source: f.source.clone(),
            mode: Some(f.mode),
            profile: Some(f.profile.clone()),
            action: Action::Ok,
            reason: None,
            diff: None,
            can_adopt: false,
        };
        if let Some(spec) = &f.merge {
            let disk = Disk::read(&f.path)?;
            let entry = state.files.get(&f.path);
            match merge_plan(spec, entry, &disk, &target, ctx) {
                Ok((action, reason, diff, desired)) => {
                    item.action = action;
                    item.reason = reason;
                    item.diff = diff;
                    out.push(Computed {
                        item,
                        desired: Some(desired),
                        file: Some(f.clone()),
                        forget: false,
                    });
                }
                Err(reason) => {
                    item.action = Action::Blocked;
                    item.reason = Some(reason);
                    out.push(Computed {
                        item,
                        desired: None,
                        file: Some(f.clone()),
                        forget: false,
                    });
                }
            }
            continue;
        }
        let desired = match desired_for(f, resolved, ctx) {
            Ok(d) => d,
            Err(reason) => {
                item.action = Action::Blocked;
                item.reason = Some(reason);
                out.push(Computed {
                    item,
                    desired: None,
                    file: Some(f.clone()),
                    forget: false,
                });
                continue;
            }
        };
        let disk = Disk::read(&f.path)?;
        let entry = state.files.get(&f.path);
        let managed_unchanged = entry.is_some_and(|e| disk.matches(e));

        let (action, reason) = match (&desired, &disk) {
            (_, Disk::Missing) => (Action::Create, None),
            (Desired::Link(to), Disk::Symlink(cur)) if cur == to => (Action::Ok, None),
            (Desired::Link(_), Disk::File(bytes)) => {
                let src = f.source_path.as_deref().and_then(|p| fs::read(p).ok());
                if src.as_deref() == Some(bytes.as_slice()) {
                    (Action::Update, Some("identical file becomes a link".into()))
                } else if managed_unchanged {
                    item.diff = src.as_deref().and_then(|s| diff(bytes, s, &target));
                    (Action::Update, Some("copy becomes a link".into()))
                } else {
                    item.diff = src.as_deref().and_then(|s| diff(bytes, s, &target));
                    item.can_adopt = true;
                    (Action::Conflict, Some(conflict_reason(entry, &disk)))
                }
            }
            (Desired::Content { bytes: want, .. }, Disk::File(have)) => {
                if want == have {
                    (Action::Ok, None)
                } else {
                    item.diff = diff(have, want, &target);
                    if managed_unchanged {
                        (Action::Update, None)
                    } else {
                        item.can_adopt = f.mode == Mode::Copy;
                        (Action::Conflict, Some(conflict_reason(entry, &disk)))
                    }
                }
            }
            _ if managed_unchanged => (
                Action::Update,
                Some("loadout-managed; mode or source changed".into()),
            ),
            _ => (Action::Conflict, Some(conflict_reason(entry, &disk))),
        };
        item.action = action;
        item.reason = reason;
        out.push(Computed {
            item,
            desired: Some(desired),
            file: Some(f.clone()),
            forget: false,
        });
    }

    if let Some(reason) = &resolved.agents.blocked {
        out.push(Computed {
            item: PlanItem {
                id: "agents:skills".into(),
                target: resolved.agents.source.clone(),
                source: None,
                mode: None,
                profile: None,
                action: Action::Blocked,
                reason: Some(reason.clone()),
                diff: None,
                can_adopt: false,
            },
            desired: None,
            file: None,
            forget: false,
        });
    }

    for (path, entry) in &state.files {
        if seen.contains(path) {
            continue;
        }
        let target = paths::display(path, ctx.home);
        match entry {
            Entry::Merged {
                format,
                keys,
                created,
            } => {
                let disk = Disk::read(path)?;
                let mut item = PlanItem {
                    id: path.display().to_string(),
                    target: target.clone(),
                    source: None,
                    mode: Some(Mode::Merge),
                    profile: None,
                    action: Action::Ok,
                    reason: None,
                    diff: None,
                    can_adopt: false,
                };
                let mut desired = None;
                let forget = true;
                match disk {
                    Disk::Missing => {
                        item.action = Action::Remove;
                        item.reason = Some("removed from config".into());
                    }
                    Disk::File(bytes) => {
                        let parsed = std::str::from_utf8(&bytes)
                            .map_err(|_| "not valid UTF-8".to_string())
                            .and_then(|text| {
                                merge::parse_doc(text, *format).map(|doc| (text.to_string(), doc))
                            });
                        match parsed {
                            Err(e) => {
                                item.action = Action::Blocked;
                                item.reason = Some(format!(
                                    "removed from config, but the existing file cannot be parsed: {e}"
                                ));
                            }
                            Ok((text, doc)) => {
                                let mut edits = Vec::new();
                                let mut conflicts = Vec::new();
                                for (key, old_hash) in keys {
                                    let key_path = merge::decode_path(key);
                                    let Some(cur) = merge::get_path(&doc, &key_path) else {
                                        continue;
                                    };
                                    if merge::value_hash(&cur) != *old_hash {
                                        conflicts.push(format!(
                                            "{} changed since last apply",
                                            merge::display_path(&key_path)
                                        ));
                                    }
                                    edits.push(MergeEdit::Remove { path: key_path });
                                }
                                let pruned = if edits.is_empty() {
                                    Ok(text.clone())
                                } else {
                                    merge::apply_edits(&text, *format, &edits)
                                };
                                match pruned {
                                    Err(e) => {
                                        item.action = Action::Blocked;
                                        item.reason = Some(format!(
                                            "removed from config, but the file cannot be updated: {e}"
                                        ));
                                    }
                                    Ok(pruned) => {
                                        let empty = merge::is_empty(&pruned, *format);
                                        let delete = *created && empty;
                                        item.diff = if delete {
                                            None
                                        } else {
                                            diff(&bytes, pruned.as_bytes(), &target)
                                        };
                                        if !conflicts.is_empty() {
                                            item.action = Action::Conflict;
                                            item.reason = Some(format!(
                                                "removed from config, but {}",
                                                conflicts.join("; ")
                                            ));
                                            if !delete {
                                                desired = Some(Desired::Merge {
                                                    bytes: pruned.into_bytes(),
                                                    private: false,
                                                    format: *format,
                                                    keys: BTreeMap::new(),
                                                    created: *created,
                                                });
                                            }
                                        } else if delete {
                                            item.action = Action::Remove;
                                            item.reason = Some("removed from config".into());
                                        } else {
                                            item.action = Action::Update;
                                            item.reason = Some(if edits.is_empty() {
                                                "removed from config".into()
                                            } else {
                                                "removed from config (pruned managed keys)".into()
                                            });
                                            if !edits.is_empty() {
                                                desired = Some(Desired::Merge {
                                                    bytes: pruned.into_bytes(),
                                                    private: false,
                                                    format: *format,
                                                    keys: BTreeMap::new(),
                                                    created: *created,
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    other => {
                        item.action = Action::Conflict;
                        item.reason = Some(format!(
                            "removed from config, but changed on disk ({})",
                            other.describe()
                        ));
                    }
                }
                out.push(Computed {
                    item,
                    desired,
                    file: None,
                    forget,
                });
            }
            Entry::Link { .. } | Entry::Content { .. } => {
                let disk = Disk::read(path)?;
                let (action, reason) = if matches!(disk, Disk::Missing) || disk.matches(entry) {
                    (Action::Remove, Some("removed from config".to_string()))
                } else {
                    (
                        Action::Conflict,
                        Some(format!(
                            "removed from config, but changed on disk ({})",
                            disk.describe()
                        )),
                    )
                };
                out.push(Computed {
                    item: PlanItem {
                        id: path.display().to_string(),
                        target: target.clone(),
                        source: None,
                        mode: None,
                        profile: None,
                        action,
                        reason,
                        diff: None,
                        can_adopt: false,
                    },
                    desired: None,
                    file: None,
                    forget: false,
                });
            }
        }
    }
    out.sort_by(|a, b| a.item.target.cmp(&b.item.target));
    Ok(out)
}

/// Whether applying this item touches the disk at all.
fn does_work(c: &Computed, resolutions: &BTreeMap<String, Resolution>) -> bool {
    match c.item.action {
        Action::Create | Action::Update | Action::Remove => true,
        Action::Conflict => matches!(
            resolutions.get(&c.item.id),
            Some(Resolution::Overwrite | Resolution::Adopt)
        ),
        Action::Ok | Action::Blocked => false,
    }
}

/// One line for the apply log: what happens to this target.
fn describe(c: &Computed, resolution: Option<Resolution>) -> String {
    let target = &c.item.target;
    match c.item.action {
        Action::Remove => format!("remove {target}"),
        Action::Conflict => match resolution {
            Some(Resolution::Overwrite) => format!("back up and overwrite {target}"),
            Some(Resolution::Adopt) => format!("adopt {target}"),
            Some(Resolution::Skip) | None => format!("skip {target}"),
        },
        _ => {
            let verb = match c.item.mode {
                Some(Mode::Link) => "link",
                Some(Mode::Copy) => "copy",
                Some(Mode::Template) => "render",
                Some(Mode::Generated) => "write",
                Some(Mode::Merge) => "merge",
                None => "write",
            };
            format!("{verb} {target}")
        }
    }
}

fn conflict_reason(entry: Option<&Entry>, disk: &Disk) -> String {
    match entry {
        Some(_) => format!("changed since last apply ({})", disk.describe()),
        None => format!(
            "already exists and is not managed by loadout ({})",
            disk.describe()
        ),
    }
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
        ".{}.loadout-tmp",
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
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::resolve::resolve;

    struct Env {
        _tmp: tempfile::TempDir,
        repo: PathBuf,
        home: PathBuf,
        state: PathBuf,
    }

    impl Env {
        fn new(config: &str, sources: &[(&str, &str)]) -> Env {
            let tmp = tempfile::tempdir().unwrap();
            let repo = tmp.path().join("repo");
            let home = tmp.path().join("home");
            let state = tmp.path().join("state");
            fs::create_dir_all(&home).unwrap();
            fs::create_dir_all(&repo).unwrap();
            fs::write(repo.join("loadout.yaml"), config).unwrap();
            for (p, c) in sources {
                let p = repo.join(p);
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(p, c).unwrap();
            }
            Env {
                _tmp: tmp,
                repo,
                home,
                state,
            }
        }

        fn resolved(&self) -> Resolved {
            let cfg = Config::load(&self.repo).unwrap();
            resolve(
                &cfg,
                "h",
                &self.repo,
                &self.home,
                &self.home.join(".config"),
            )
            .unwrap()
        }

        fn ctx(&self) -> FilesContext<'_> {
            FilesContext {
                home: &self.home,
                state_dir: &self.state,
                secrets: Arc::new(Secrets::new(self.home.clone(), self.repo.clone())),
            }
        }

        fn plan(&self) -> Plan {
            plan(&self.resolved(), &self.ctx()).unwrap()
        }

        fn apply(&self, res: &[(&str, Resolution)]) -> ApplyReport {
            let res = res
                .iter()
                .map(|(t, r)| (self.home.join(t).display().to_string(), *r))
                .collect();
            apply(&self.resolved(), &self.ctx(), &res, &mut |_| {}).unwrap()
        }

        fn action(&self, target: &str) -> Action {
            let id = self.home.join(target).display().to_string();
            self.plan()
                .items
                .iter()
                .find(|i| i.id == id)
                .unwrap()
                .action
        }
    }

    fn cfg(files: &str) -> String {
        format!(
            "version: 1\nhosts: {{ h: {{ profiles: [p], vars: {{ name: Ada }} }} }}\nprofiles:\n  p:\n    files:\n{files}"
        )
    }

    #[test]
    fn link_create_then_ok() {
        let e = Env::new(&cfg("      ~/.zshrc: z\n"), &[("z", "zsh\n")]);
        assert_eq!(e.action(".zshrc"), Action::Create);
        let r = e.apply(&[]);
        assert_eq!(r.count(Outcome::Applied), 1);
        assert_eq!(
            fs::read_link(e.home.join(".zshrc")).unwrap(),
            e.repo.join("z")
        );
        assert_eq!(e.action(".zshrc"), Action::Ok);
    }

    #[test]
    fn existing_unmanaged_file_is_a_conflict_with_diff() {
        let e = Env::new(&cfg("      ~/.zshrc: z\n"), &[("z", "new\n")]);
        fs::write(e.home.join(".zshrc"), "old\n").unwrap();
        let p = e.plan();
        let item = &p.items[0];
        assert_eq!(item.action, Action::Conflict);
        assert!(item.can_adopt);
        assert!(item.diff.as_ref().unwrap().contains("-old\n+new"));

        // Not resolved → skipped, file untouched.
        e.apply(&[]);
        assert_eq!(fs::read_to_string(e.home.join(".zshrc")).unwrap(), "old\n");

        // Overwrite → backed up, then linked.
        let r = e.apply(&[(".zshrc", Resolution::Overwrite)]);
        let backup = PathBuf::from(r.backup_dir.unwrap())
            .join(e.home.join(".zshrc").strip_prefix("/").unwrap());
        assert_eq!(fs::read_to_string(backup).unwrap(), "old\n");
        assert_eq!(e.action(".zshrc"), Action::Ok);
    }

    #[test]
    fn identical_existing_file_becomes_link_without_conflict() {
        let e = Env::new(&cfg("      ~/.zshrc: z\n"), &[("z", "same\n")]);
        fs::write(e.home.join(".zshrc"), "same\n").unwrap();
        assert_eq!(e.action(".zshrc"), Action::Update);
    }

    #[test]
    fn adopt_pulls_disk_change_into_repo() {
        let e = Env::new(&cfg("      ~/.zshrc: z\n"), &[("z", "repo\n")]);
        fs::write(e.home.join(".zshrc"), "mine\n").unwrap();
        e.apply(&[(".zshrc", Resolution::Adopt)]);
        assert_eq!(fs::read_to_string(e.repo.join("z")).unwrap(), "mine\n");
        assert_eq!(e.action(".zshrc"), Action::Ok);
    }

    #[test]
    fn template_update_is_safe_until_edited_on_disk() {
        let e = Env::new(
            &cfg("      ~/.gitconfig: { source: g, mode: template }\n"),
            &[("g", "name = {{ name }}\n")],
        );
        e.apply(&[]);
        assert_eq!(
            fs::read_to_string(e.home.join(".gitconfig")).unwrap(),
            "name = Ada\n"
        );

        fs::write(e.repo.join("g"), "user = {{ name }}\n").unwrap();
        assert_eq!(e.action(".gitconfig"), Action::Update);
        e.apply(&[]);

        fs::write(e.home.join(".gitconfig"), "hand edit\n").unwrap();
        fs::write(e.repo.join("g"), "v3\n").unwrap();
        assert_eq!(e.action(".gitconfig"), Action::Conflict);
    }

    #[test]
    fn removed_from_config_is_removed_if_unchanged() {
        let e = Env::new(
            &cfg("      ~/.a: a\n      ~/.b: { source: b, mode: copy }\n"),
            &[("a", "a"), ("b", "b")],
        );
        e.apply(&[]);
        fs::write(e.repo.join("loadout.yaml"), cfg("      ~/.a: a\n")).unwrap();
        assert_eq!(e.action(".b"), Action::Remove);
        e.apply(&[]);
        assert!(!e.home.join(".b").exists());
        assert!(e.plan().items.iter().all(|i| i.action == Action::Ok));
    }

    #[test]
    fn missing_secret_blocks_only_that_file() {
        let e = Env::new(
            &cfg("      ~/.a: a\n      ~/.tok: { source: t, mode: template }\n"),
            &[("a", "a"), ("t", "{{ secret('dotenv://~/.env#UNSET') }}")],
        );
        assert_eq!(e.action(".tok"), Action::Blocked);
        let r = e.apply(&[]);
        assert_eq!(r.count(Outcome::Applied), 1);
        assert_eq!(r.count(Outcome::Skipped), 1);
    }

    #[test]
    fn existing_directory_is_a_conflict_and_never_removed() {
        let e = Env::new(
            &cfg("      ~/.config/nvim: nvim\n"),
            &[("nvim/init.lua", "x")],
        );
        fs::create_dir_all(e.home.join(".config/nvim")).unwrap();
        assert_eq!(e.action(".config/nvim"), Action::Conflict);
        let r = e.apply(&[(".config/nvim", Resolution::Overwrite)]);
        assert_eq!(r.count(Outcome::Applied), 1, "{:?}", r.results);
        assert_eq!(e.action(".config/nvim"), Action::Ok);
    }

    fn skills_cfg(skills: &str) -> String {
        format!(
            "version: 1\nhosts: {{ h: {{ profiles: [p] }} }}\nprofiles:\n  p:\n    agents:\n      harnesses: {{ claude-code: {{}}, opencode: {{ skillsDir: ~/custom/skills }} }}\n      skills: {skills}\n"
        )
    }

    #[test]
    fn skills_are_linked_per_harness_and_removed_when_disabled() {
        let e = Env::new(
            &skills_cfg("{ source: home/agents/skills }"),
            &[
                (
                    "home/agents/skills/alpha/SKILL.md",
                    "---\ndescription: A\n---\n",
                ),
                (
                    "home/agents/skills/beta/SKILL.md",
                    "---\ndescription: B\n---\n",
                ),
            ],
        );
        let plan = e.plan();
        assert_eq!(plan.count(Action::Create), 4, "{:?}", plan.items);
        e.apply(&[]);
        assert_eq!(
            fs::read_link(e.home.join(".claude/skills/alpha")).unwrap(),
            e.repo.join("home/agents/skills/alpha")
        );
        assert_eq!(
            fs::read_link(e.home.join("custom/skills/beta")).unwrap(),
            e.repo.join("home/agents/skills/beta")
        );
        assert_eq!(e.action(".claude/skills/alpha"), Action::Ok);

        // Excluding a skill removes it from every harness that had it.
        fs::write(
            e.repo.join("loadout.yaml"),
            skills_cfg("{ source: home/agents/skills, exclude: [beta] }"),
        )
        .unwrap();
        assert_eq!(e.action(".claude/skills/beta"), Action::Remove);
        assert_eq!(e.action(".claude/skills/alpha"), Action::Ok);
        e.apply(&[]);
        assert!(fs::symlink_metadata(e.home.join(".claude/skills/beta")).is_err());
        assert!(fs::symlink_metadata(e.home.join("custom/skills/beta")).is_err());
    }

    #[test]
    fn a_missing_skills_source_is_blocked_in_the_plan() {
        let e = Env::new(&skills_cfg("{ source: home/agents/skills }"), &[]);
        let plan = e.plan();
        let blocked = plan
            .items
            .iter()
            .find(|i| i.id == "agents:skills")
            .expect("blocked item");
        assert_eq!(blocked.action, Action::Blocked);
        assert!(blocked.reason.as_ref().unwrap().contains("does not exist"));
        e.apply(&[]);
    }

    #[test]
    fn an_unmanaged_skill_directory_is_a_conflict() {
        let e = Env::new(
            &skills_cfg("{ source: home/agents/skills }"),
            &[("home/agents/skills/alpha/SKILL.md", "x")],
        );
        fs::create_dir_all(e.home.join(".claude/skills/alpha")).unwrap();
        assert_eq!(e.action(".claude/skills/alpha"), Action::Conflict);
        let r = e.apply(&[(".claude/skills/alpha", Resolution::Overwrite)]);
        assert_eq!(r.count(Outcome::Applied), 2, "{:?}", r.results);
        assert_eq!(e.action(".claude/skills/alpha"), Action::Ok);
        // The backed-up directory is gone from the target, not deleted.
        let backup = PathBuf::from(r.backup_dir.unwrap()).join(
            e.home
                .join(".claude/skills/alpha")
                .strip_prefix("/")
                .unwrap(),
        );
        assert!(backup.is_dir());
    }

    fn mise_cfg(extra: &str) -> String {
        format!(
            "version: 1\nhosts: {{ h: {{ profiles: [p] }} }}\nprofiles:\n  p:\n    packages:\n      mise:\n        tools: {{ bun: latest }}\n{extra}"
        )
    }

    #[test]
    fn a_generated_file_is_created_tracked_and_removed() {
        let e = Env::new(&mise_cfg(""), &[]);
        let target = e.home.join(".config/mise/config.toml");
        assert_eq!(e.action(".config/mise/config.toml"), Action::Create);
        e.apply(&[]);
        assert_eq!(
            fs::read_to_string(&target).unwrap(),
            "[tools]\nbun = \"latest\"\n"
        );
        assert_eq!(e.action(".config/mise/config.toml"), Action::Ok);

        // A hand edit is drift, not an update: the generated file is tracked.
        fs::write(&target, "[tools]\nnode = \"22\"\n").unwrap();
        assert_eq!(e.action(".config/mise/config.toml"), Action::Conflict);
        e.apply(&[(".config/mise/config.toml", Resolution::Overwrite)]);
        assert_eq!(e.action(".config/mise/config.toml"), Action::Ok);

        // Dropping packages.mise removes the file loadout wrote.
        fs::write(
            e.repo.join("loadout.yaml"),
            "version: 1\nhosts: { h: { profiles: [p] } }\nprofiles: { p: {} }",
        )
        .unwrap();
        assert_eq!(e.action(".config/mise/config.toml"), Action::Remove);
        e.apply(&[]);
        assert!(!target.exists());
    }

    fn provider_cfg(provider: &str, harness: &str) -> String {
        format!(
            "version: 1\nhosts: {{ h: {{ profiles: [p] }} }}\nprofiles:\n  p:\n    agents:\n      providers:\n        p:\n{provider}      harnesses:\n        claude-code:\n{harness}"
        )
    }

    const BASE_URL: &str = "          baseUrl: https://api.example.com\n";
    const HARNESS: &str = "          providers:\n            p:\n              model: claude-x\n          default: p\n";

    fn claude_settings_path(e: &Env) -> PathBuf {
        e.home.join(".claude/settings.json")
    }

    #[test]
    fn provider_config_merges_keys_into_existing_settings_and_updates() {
        let e = Env::new(
            &provider_cfg(&format!("          api: anthropic\n{BASE_URL}"), HARNESS),
            &[],
        );
        let settings = claude_settings_path(&e);
        fs::create_dir_all(settings.parent().unwrap()).unwrap();
        fs::write(&settings, "{\n  // mine\n  \"theme\": \"dark\"\n}\n").unwrap();

        let plan = e.plan();
        let item = plan
            .items
            .iter()
            .find(|i| i.target == "~/.claude/settings.json")
            .expect("merge item");
        assert_eq!(item.action, Action::Update, "{:?}", item);
        assert_eq!(item.mode, Some(Mode::Merge));
        assert!(item.diff.as_ref().unwrap().contains("api.example.com"));
        e.apply(&[]);

        let text = fs::read_to_string(&settings).unwrap();
        assert!(text.contains("// mine"), "{text}");
        assert!(text.contains("\"theme\": \"dark\""), "{text}");
        assert!(text.contains("ANTHROPIC_BASE_URL"), "{text}");
        assert!(text.contains("\"model\": \"claude-x\""), "{text}");
        assert_eq!(e.action(".claude/settings.json"), Action::Ok);

        // Changing the provider updates only the managed keys.
        fs::write(
            e.repo.join("loadout.yaml"),
            provider_cfg(
                "          api: anthropic\n          baseUrl: https://new.example.com\n",
                HARNESS,
            ),
        )
        .unwrap();
        assert_eq!(e.action(".claude/settings.json"), Action::Update);
        e.apply(&[]);
        let text = fs::read_to_string(&settings).unwrap();
        assert!(text.contains("https://new.example.com"), "{text}");
        assert!(text.contains("// mine"), "{text}");

        // A hand edit of a managed key is a conflict.
        let hand = text.replace("https://new.example.com", "https://hand.example.com");
        fs::write(&settings, hand).unwrap();
        let plan = e.plan();
        let item = plan
            .items
            .iter()
            .find(|i| i.target == "~/.claude/settings.json")
            .unwrap();
        assert_eq!(item.action, Action::Conflict);
        assert!(
            item.reason
                .as_ref()
                .unwrap()
                .contains("changed since last apply")
        );
        e.apply(&[(".claude/settings.json", Resolution::Overwrite)]);
        assert!(
            fs::read_to_string(&settings)
                .unwrap()
                .contains("https://new.example.com")
        );
        assert_eq!(e.action(".claude/settings.json"), Action::Ok);
    }

    #[test]
    fn provider_config_conflicts_on_unmanaged_keys_and_preserves_them() {
        let e = Env::new(
            &provider_cfg(&format!("          api: anthropic\n{BASE_URL}"), HARNESS),
            &[],
        );
        let settings = claude_settings_path(&e);
        fs::create_dir_all(settings.parent().unwrap()).unwrap();
        fs::write(
            &settings,
            "{\n  \"model\": \"user-model\",\n  \"theme\": \"dark\"\n}\n",
        )
        .unwrap();
        let plan = e.plan();
        let item = plan
            .items
            .iter()
            .find(|i| i.target == "~/.claude/settings.json")
            .unwrap();
        assert_eq!(item.action, Action::Conflict);
        assert!(
            item.reason.as_ref().unwrap().contains("model"),
            "{:?}",
            item.reason
        );
        assert!(!item.can_adopt);

        // Skipped, nothing written.
        e.apply(&[]);
        assert!(
            fs::read_to_string(&settings)
                .unwrap()
                .contains("user-model")
        );

        e.apply(&[(".claude/settings.json", Resolution::Overwrite)]);
        let text = fs::read_to_string(&settings).unwrap();
        assert!(text.contains("\"model\": \"claude-x\""), "{text}");
        assert!(text.contains("\"theme\": \"dark\""), "{text}");
        assert_eq!(e.action(".claude/settings.json"), Action::Ok);
    }

    #[test]
    fn provider_config_creates_file_private_with_secret_and_state_has_no_secret() {
        let e = Env::new(
            &provider_cfg(
                "          api: anthropic\n          baseUrl: https://api.example.com\n          apiKey: \"dotenv://~/.env#TOKEN\"\n",
                "          providers:\n            p: {}\n          default: p\n",
            ),
            &[],
        );
        fs::write(e.home.join(".env"), "TOKEN=sekret\n").unwrap();
        let plan = e.plan();
        let item = plan
            .items
            .iter()
            .find(|i| i.target == "~/.claude/settings.json")
            .unwrap();
        assert_eq!(item.action, Action::Create);
        assert!(item.diff.is_none(), "private file hides diff");
        e.apply(&[]);

        let settings = claude_settings_path(&e);
        let text = fs::read_to_string(&settings).unwrap();
        assert!(text.contains("sekret"), "{text}");
        assert_eq!(
            fs::metadata(&settings).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let state = fs::read_to_string(e.state.join("state.json")).unwrap();
        assert!(
            !state.contains("sekret"),
            "state must not hold secret values"
        );
        assert_eq!(e.action(".claude/settings.json"), Action::Ok);

        // A missing secret blocks and leaves the file untouched.
        fs::remove_file(e.home.join(".env")).unwrap();
        fs::write(
            e.repo.join("loadout.yaml"),
            provider_cfg(
                "          api: anthropic\n          baseUrl: https://api.example.com\n          apiKey: \"dotenv://~/.env#TOKEN\"\n",
                "          providers:\n            p:\n              model: claude-x\n          default: p\n",
            ),
        )
        .unwrap();
        assert_eq!(e.action(".claude/settings.json"), Action::Blocked);
        assert!(fs::read_to_string(&settings).unwrap().contains("sekret"));
    }

    #[test]
    fn dropping_provider_prunes_managed_keys_and_deletes_created_files() {
        // Created file: removed entirely once no managed keys remain.
        let e = Env::new(
            &provider_cfg(&format!("          api: anthropic\n{BASE_URL}"), HARNESS),
            &[],
        );
        e.apply(&[]);
        assert!(claude_settings_path(&e).exists());
        fs::write(
            e.repo.join("loadout.yaml"),
            "version: 1\nhosts: { h: { profiles: [p] } }\nprofiles: { p: {} }",
        )
        .unwrap();
        assert_eq!(e.action(".claude/settings.json"), Action::Remove);
        e.apply(&[]);
        assert!(!claude_settings_path(&e).exists());

        // User file: only loadout's keys are pruned; the file stays.
        let e = Env::new(
            &provider_cfg(&format!("          api: anthropic\n{BASE_URL}"), HARNESS),
            &[],
        );
        let settings = claude_settings_path(&e);
        fs::create_dir_all(settings.parent().unwrap()).unwrap();
        fs::write(&settings, "{\n  \"theme\": \"dark\"\n}\n").unwrap();
        e.apply(&[]);
        fs::write(
            e.repo.join("loadout.yaml"),
            "version: 1\nhosts: { h: { profiles: [p] } }\nprofiles: { p: {} }",
        )
        .unwrap();
        let plan = e.plan();
        let item = plan
            .items
            .iter()
            .find(|i| i.target == "~/.claude/settings.json")
            .unwrap();
        assert_eq!(item.action, Action::Update, "{:?}", item);
        assert!(item.reason.as_ref().unwrap().contains("pruned"));
        e.apply(&[]);
        let text = fs::read_to_string(&settings).unwrap();
        assert!(text.contains("\"theme\": \"dark\""), "{text}");
        assert!(!text.contains("ANTHROPIC_BASE_URL"), "{text}");
        assert!(
            e.plan()
                .items
                .iter()
                .all(|i| i.target != "~/.claude/settings.json")
        );
        assert!(settings.exists());
    }
}
