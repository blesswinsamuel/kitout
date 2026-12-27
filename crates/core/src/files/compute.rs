//! Computing desired state, reading disk state, and classifying file actions
//! (including key-level merges for harness configs).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

use crate::config::Mode;
use crate::merge::{self, MergeEdit, MergeFormat, MergeSpec};
use crate::paths;
use crate::resolve::{Resolved, ResolvedFile};
use crate::state::{Entry, State, sha256};
use crate::template::{self, TemplateContext};

use super::{Action, FilesContext, PlanItem, Resolution, diff};

pub(super) enum Desired {
    Link(PathBuf),
    Content {
        bytes: Vec<u8>,
        private: bool,
    },
    /// A shared config file with kitout's keys merged in. `keys` maps the
    /// JSON-encoded key path to the sha256 of the value written.
    Merge {
        bytes: Vec<u8>,
        private: bool,
        format: MergeFormat,
        keys: BTreeMap<String, String>,
        created: bool,
    },
}

pub(super) enum Disk {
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

    pub(super) fn describe(&self) -> String {
        match self {
            Disk::Missing => "is missing".into(),
            Disk::Symlink(to) => format!("is a symlink to {}", to.display()),
            Disk::File(_) => "is a file".into(),
            Disk::Dir => "is a directory".into(),
            Disk::Other => "is a special file".into(),
        }
    }
}

pub(super) struct Computed {
    pub(super) item: PlanItem,
    pub(super) desired: Option<Desired>,
    pub(super) file: Option<ResolvedFile>,
    /// Drop the state entry after applying (pruning a file removed from config).
    pub(super) forget: bool,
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
                    conflicts.push(format!("{name} is already set and not managed by kitout"));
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

pub(super) fn compute(
    resolved: &Resolved,
    state: &State,
    ctx: &FilesContext,
) -> Result<Vec<Computed>> {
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
                Some("kitout-managed; mode or source changed".into()),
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
pub(super) fn does_work(c: &Computed, resolutions: &BTreeMap<String, Resolution>) -> bool {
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
pub(super) fn describe(c: &Computed, resolution: Option<Resolution>) -> String {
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

pub(super) fn conflict_reason(entry: Option<&Entry>, disk: &Disk) -> String {
    match entry {
        Some(_) => format!("changed since last apply ({})", disk.describe()),
        None => format!(
            "already exists and is not managed by kitout ({})",
            disk.describe()
        ),
    }
}
