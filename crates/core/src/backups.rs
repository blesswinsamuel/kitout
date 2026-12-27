//! Browse, diff, and restore files saved under `$XDG_STATE_HOME/kitout/backups/<timestamp>/`.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, anyhow, bail};
use serde::Serialize;
use similar::TextDiff;

use crate::paths;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    /// Path relative to the snapshot directory (mirrors the absolute target path).
    pub path: String,
    /// Display target path with `~` substituted for `home`.
    pub target: String,
    pub is_dir: bool,
    #[ts(type = "number")]
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct BackupSnapshot {
    pub id: String,
    #[ts(type = "number | null")]
    pub timestamp: Option<u64>,
    pub entries: Vec<BackupEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct BackupDiff {
    pub id: String,
    pub target: String,
    pub diff: Option<String>,
}

/// Lists all backup snapshots under `state_dir/backups`, newest first.
pub fn list(state_dir: &Path, home: &Path) -> Result<Vec<BackupSnapshot>> {
    let root = state_dir.join("backups");
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut snapshots = Vec::new();
    for entry in fs::read_dir(&root).with_context(|| format!("backups: read {}", root.display()))? {
        let entry = entry.with_context(|| format!("backups: read entry in {}", root.display()))?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(id) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let mut entries = Vec::new();
        collect_entries(&path, &path, home, &mut entries)?;
        entries.sort_by(|a, b| a.target.cmp(&b.target));
        if entries.is_empty() {
            continue;
        }
        let timestamp = id.parse::<u64>().ok();
        snapshots.push(BackupSnapshot {
            id,
            timestamp,
            entries,
        });
    }
    snapshots.sort_by(|a, b| b.timestamp.cmp(&a.timestamp).then_with(|| b.id.cmp(&a.id)));
    Ok(snapshots)
}

/// Computes a unified diff from the current file on disk to the backed-up copy.
pub fn diff(state_dir: &Path, home: &Path, id: &str, rel_path: &str) -> Result<BackupDiff> {
    let (backup_path, target_path) = resolve_pair(state_dir, id, rel_path)?;
    let target = paths::display(&target_path, home);
    let backup_meta = fs::symlink_metadata(&backup_path)
        .with_context(|| format!("backups: stat {}", backup_path.display()))?;
    if backup_meta.is_dir() || backup_meta.file_type().is_symlink() {
        return Ok(BackupDiff {
            id: id.to_string(),
            target,
            diff: None,
        });
    }
    let backup_text = match fs::read_to_string(&backup_path) {
        Ok(text) => text,
        Err(_) => {
            return Ok(BackupDiff {
                id: id.to_string(),
                target,
                diff: None,
            });
        }
    };
    let current_text = match fs::symlink_metadata(&target_path) {
        Ok(m) if m.is_file() => fs::read_to_string(&target_path).unwrap_or_default(),
        _ => String::new(),
    };
    let unified = TextDiff::from_lines(&current_text, &backup_text)
        .unified_diff()
        .context_radius(3)
        .header("current", &format!("backup/{id}"))
        .to_string();
    Ok(BackupDiff {
        id: id.to_string(),
        target,
        diff: if unified.is_empty() {
            None
        } else {
            Some(unified)
        },
    })
}

/// Restores `rel_path` from snapshot `id` back to its absolute target path.
/// Anything currently at the target is backed up into a new snapshot first, so
/// restoring never silently destroys data. The source snapshot is preserved.
pub fn restore(state_dir: &Path, home: &Path, id: &str, rel_path: &str) -> Result<String> {
    let (backup_path, target_path) = resolve_pair(state_dir, id, rel_path)?;
    if fs::symlink_metadata(&backup_path).is_err() {
        bail!("backups: {} does not exist in snapshot {id}", rel_path);
    }
    // Preserve whatever currently sits at target_path before replacing it.
    if fs::symlink_metadata(&target_path).is_ok() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let save_root = state_dir.join("backups").join(format!("{stamp}-restore"));
        let save_rel = target_path.strip_prefix("/").unwrap_or(&target_path);
        let save_dest = save_root.join(save_rel);
        if let Some(parent) = save_dest.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("backups: create {}", parent.display()))?;
        }
        fs::rename(&target_path, &save_dest).with_context(|| {
            format!(
                "backups: preserve current {} at {}",
                target_path.display(),
                save_dest.display()
            )
        })?;
    }
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("backups: create {}", parent.display()))?;
    }
    copy_entry(&backup_path, &target_path)?;
    Ok(paths::display(&target_path, home))
}

fn resolve_pair(state_dir: &Path, id: &str, rel_path: &str) -> Result<(PathBuf, PathBuf)> {
    if id.is_empty() || id.contains('/') || id.contains('\\') || id == "." || id == ".." {
        bail!("backups: invalid snapshot id {id:?}");
    }
    let rel = Path::new(rel_path);
    if rel.is_absolute()
        || rel.components().any(|c| !matches!(c, Component::Normal(_)))
        || rel_path.is_empty()
    {
        bail!("backups: invalid backup path {rel_path:?}");
    }
    let backup_path = state_dir.join("backups").join(id).join(rel);
    let target_path = Path::new("/").join(rel);
    Ok((backup_path, target_path))
}

fn collect_entries(root: &Path, dir: &Path, home: &Path, out: &mut Vec<BackupEntry>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("backups: read {}", dir.display()))? {
        let entry = entry.with_context(|| format!("backups: read entry in {}", dir.display()))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .with_context(|| format!("backups: stat {}", path.display()))?;
        if meta.is_dir() && !meta.file_type().is_symlink() {
            collect_entries(root, &path, home, out)?;
        } else {
            let rel = path
                .strip_prefix(root)
                .map_err(|_| anyhow!("backups: {} escaped {}", path.display(), root.display()))?;
            let target_abs = Path::new("/").join(rel);
            out.push(BackupEntry {
                path: rel.to_string_lossy().into_owned(),
                target: paths::display(&target_abs, home),
                is_dir: false,
                size: meta.len(),
            });
        }
    }
    Ok(())
}

fn copy_entry(src: &Path, dst: &Path) -> Result<()> {
    let meta =
        fs::symlink_metadata(src).with_context(|| format!("backups: stat {}", src.display()))?;
    if meta.file_type().is_symlink() {
        let target =
            fs::read_link(src).with_context(|| format!("backups: read link {}", src.display()))?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, dst)
            .with_context(|| format!("backups: symlink {}", dst.display()))?;
        #[cfg(not(unix))]
        let _ = (target, dst);
        Ok(())
    } else if meta.is_file() {
        fs::copy(src, dst)
            .with_context(|| format!("backups: copy {} to {}", src.display(), dst.display()))?;
        fs::set_permissions(dst, meta.permissions())
            .with_context(|| format!("backups: set permissions on {}", dst.display()))?;
        Ok(())
    } else {
        bail!("backups: unsupported entry type at {}", src.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_orders_newest_first_and_displays_home_relative_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let state = tmp.path().join("state");
        let home = tmp.path().join("home");
        let rel = home.join(".zshrc");
        let rel_stripped = rel.strip_prefix("/").unwrap();

        let old_file = state.join("backups/1000").join(rel_stripped);
        let new_file = state.join("backups/2000").join(rel_stripped);
        fs::create_dir_all(old_file.parent().unwrap()).unwrap();
        fs::create_dir_all(new_file.parent().unwrap()).unwrap();
        fs::write(&old_file, "old\n").unwrap();
        fs::write(&new_file, "new\n").unwrap();

        let got = list(&state, &home).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].id, "2000");
        assert_eq!(got[0].timestamp, Some(2000));
        assert_eq!(got[0].entries[0].target, "~/.zshrc");
        assert_eq!(got[1].id, "1000");
    }

    #[test]
    fn rejects_path_traversal_and_invalid_ids() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(resolve_pair(tmp.path(), "../evil", "a/b").is_err());
        assert!(resolve_pair(tmp.path(), "1000", "/etc/passwd").is_err());
        assert!(resolve_pair(tmp.path(), "1000", "../escape").is_err());
    }

    #[test]
    fn diff_and_restore_preserve_current_file() {
        let tmp = tempfile::tempdir().unwrap();
        let state = tmp.path().join("state");
        let home = tmp.path().join("home");
        let target = home.join(".zshrc");
        fs::create_dir_all(&home).unwrap();
        fs::write(&target, "current line\n").unwrap();

        let rel = target.strip_prefix("/").unwrap();
        let saved = state.join("backups/1234").join(rel);
        fs::create_dir_all(saved.parent().unwrap()).unwrap();
        fs::write(&saved, "backup line\n").unwrap();

        let rel_str = rel.to_str().unwrap();
        let d = diff(&state, &home, "1234", rel_str).unwrap();
        assert_eq!(d.target, "~/.zshrc");
        let text = d.diff.unwrap();
        assert!(text.contains("-current line"));
        assert!(text.contains("+backup line"));

        let restored = restore(&state, &home, "1234", rel_str).unwrap();
        assert_eq!(restored, "~/.zshrc");
        assert_eq!(fs::read_to_string(&target).unwrap(), "backup line\n");
        // Original snapshot stays intact.
        assert_eq!(fs::read_to_string(&saved).unwrap(), "backup line\n");
        // Previous live file was saved in a restore backup.
        let snapshots = list(&state, &home).unwrap();
        assert!(snapshots.iter().any(|s| s.id.ends_with("-restore")));
    }
}
