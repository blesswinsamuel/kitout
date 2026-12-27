//! Skills pinned to upstream git repositories in `kitout.lock`.
//!
//! Local skill directories live in the repo's skills source. Entries in
//! `kitout.lock` name an upstream GitHub repository, branch and subpath,
//! and pin the commit those files were copied from. Checking asks git for
//! the branch head; updating copies the skill from upstream and moves the
//! pin. Local skills without a lock entry are left alone.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::runner::Executor;

pub const LOCK_FILE: &str = "kitout.lock";

const GIT_ENV: &[(&str, &str)] = &[("GIT_TERMINAL_PROMPT", "0")];

/// What `kitout.lock` holds: the version and each pinned skill.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SkillsLock {
    pub version: u32,
    pub skills: BTreeMap<String, SkillPin>,
}

/// One skill vendored from an upstream git repository.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SkillPin {
    /// GitHub `owner/repo`.
    pub source: String,
    /// Branch to follow.
    #[serde(rename = "ref")]
    pub reference: String,
    /// Path inside the upstream repository; empty means its root.
    #[serde(default)]
    pub path: String,
    /// Commit the vendored copy came from; absent before the first update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// Paths inside the skill directory to leave out, relative to the skill root.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<String>,
}

/// A pinned skill as seen in the repo, before asking upstream anything.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LockedSkill {
    pub name: String,
    pub source: String,
    #[serde(rename = "ref")]
    pub reference: String,
    pub path: String,
    pub commit: Option<String>,
    pub exclude: Vec<String>,
    /// Whether the skill directory exists in the repo's skills source.
    pub present: bool,
    /// Whether the skill directory has uncommitted changes in git.
    pub dirty: bool,
}

/// Result of checking one pinned skill against upstream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "kebab-case")]
pub enum SkillCheckState {
    UpToDate,
    UpdateAvailable,
    Unpinned,
    Error,
}

/// One pinned skill's upstream status.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SkillUpdateStatus {
    pub name: String,
    pub source: String,
    #[serde(rename = "ref")]
    pub reference: String,
    pub path: String,
    pub pinned: Option<String>,
    pub latest: Option<String>,
    pub state: SkillCheckState,
    pub error: Option<String>,
}

/// What happened to one skill during an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "kebab-case")]
pub enum SkillUpdateState {
    Updated,
    UpToDate,
    Error,
}

/// The result for one skill in an update.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SkillUpdateOutcome {
    pub name: String,
    pub previous: Option<String>,
    pub commit: Option<String>,
    pub state: SkillUpdateState,
    pub error: Option<String>,
}

/// What an update did across the selected skills.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SkillUpdateReport {
    pub outcomes: Vec<SkillUpdateOutcome>,
}

/// Reads and validates `kitout.lock`. Returns `None` when the repo has no
/// lock file.
pub fn load_lock(repo: &Path) -> Result<Option<SkillsLock>> {
    let path = repo.join(LOCK_FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("skills: read {}", path.display())),
    };
    let lock: SkillsLock =
        serde_json::from_str(&text).with_context(|| format!("skills: parse {}", path.display()))?;
    validate_lock(&lock).with_context(|| format!("skills: {}", path.display()))?;
    Ok(Some(lock))
}

fn save_lock(repo: &Path, lock: &SkillsLock) -> Result<()> {
    let path = repo.join(LOCK_FILE);
    let mut text = serde_json::to_string_pretty(lock).context("skills: encode kitout.lock")?;
    text.push('\n');
    let tmp = repo.join(format!("{LOCK_FILE}.tmp"));
    fs::write(&tmp, text).with_context(|| format!("skills: write {}", tmp.display()))?;
    fs::rename(&tmp, &path).with_context(|| format!("skills: write {}", path.display()))
}

fn required_lock(repo: &Path) -> Result<SkillsLock> {
    load_lock(repo)?.ok_or_else(|| {
        anyhow!(
            "skills: {} does not exist; add pinned skills to it first",
            repo.join(LOCK_FILE).display()
        )
    })
}

fn validate_lock(lock: &SkillsLock) -> Result<()> {
    if lock.version != 1 {
        bail!("unsupported version {}", lock.version);
    }
    for (name, entry) in &lock.skills {
        validate_skill_name(name)?;
        let at = format!("skills.{name}");
        validate_source(&entry.source)
            .with_context(|| format!("{at}.source {:?}", entry.source))?;
        validate_ref(&entry.reference).with_context(|| format!("{at}.ref"))?;
        validate_rel(&entry.path, true).with_context(|| format!("{at}.path"))?;
        if let Some(commit) = &entry.commit {
            validate_commit(commit).with_context(|| format!("{at}.commit"))?;
        }
        for exclude in &entry.exclude {
            validate_rel(exclude, false).with_context(|| format!("{at}.exclude"))?;
        }
    }
    Ok(())
}

fn validate_skill_name(name: &str) -> Result<()> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        bail!("skills: empty skill name");
    };
    if !first.is_ascii_alphanumeric()
        || !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        bail!("skills: invalid skill name {name:?}");
    }
    Ok(())
}

fn validate_source(source: &str) -> Result<()> {
    let mut parts = source.split('/');
    let (Some(owner), Some(repo), None) = (parts.next(), parts.next(), parts.next()) else {
        bail!("must be a GitHub owner/repo");
    };
    let valid = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    if !valid(owner) || !valid(repo) {
        bail!("must be a GitHub owner/repo");
    }
    Ok(())
}

fn validate_ref(reference: &str) -> Result<()> {
    if reference.is_empty()
        || reference.starts_with('-')
        || reference.chars().any(char::is_whitespace)
    {
        bail!("must be a branch name, got {reference:?}");
    }
    Ok(())
}

fn validate_rel(value: &str, allow_empty: bool) -> Result<()> {
    if value.is_empty() {
        if allow_empty {
            return Ok(());
        }
        bail!("must not be empty");
    }
    if value.starts_with('/') || value.contains('\\') {
        bail!("{value:?} must be a relative path");
    }
    if value
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        bail!("{value:?} must be a normalized relative path");
    }
    Ok(())
}

fn validate_commit(commit: &str) -> Result<()> {
    if commit.len() != 40 || !commit.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')) {
        bail!("must be a 40-character hex commit, got {commit:?}");
    }
    Ok(())
}

fn clone_url(source: &str) -> String {
    format!("https://github.com/{source}.git")
}

fn remote_head(exec: &dyn Executor, source: &str, reference: &str) -> Result<String> {
    let url = clone_url(source);
    let refspec = format!("refs/heads/{reference}");
    let out = exec
        .output_env("git", &["ls-remote", &url, &refspec], GIT_ENV)
        .with_context(|| format!("skills: ls-remote {url}"))?;
    let lines: Vec<&str> = out.lines().filter(|line| !line.trim().is_empty()).collect();
    if lines.len() != 1 {
        bail!("skills: {source}: branch {reference:?} not found");
    }
    let commit = lines[0].split_whitespace().next().unwrap_or_default();
    validate_commit(commit).with_context(|| {
        format!(
            "skills: {source}: unexpected ls-remote output {:?}",
            lines[0]
        )
    })?;
    Ok(commit.to_string())
}

fn path_arg(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| anyhow!("skills: path {} is not valid UTF-8", path.display()))
}

fn is_dirty(exec: &dyn Executor, repo: &Path, relative: &Path) -> Result<bool> {
    let out = exec
        .output(
            "git",
            &[
                "-C",
                path_arg(repo)?,
                "status",
                "--porcelain",
                "--",
                path_arg(relative)?,
            ],
        )
        .with_context(|| format!("skills: git status {}", relative.display()))?;
    Ok(!out.trim().is_empty())
}

/// Pinned skills with their local state, without contacting upstream.
pub fn locked_skills(repo: &Path, source: &str, exec: &dyn Executor) -> Result<Vec<LockedSkill>> {
    let Some(lock) = load_lock(repo)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (name, entry) in lock.skills {
        let relative = Path::new(source).join(&name);
        let present = repo.join(&relative).is_dir();
        let dirty = if present {
            is_dirty(exec, repo, &relative)?
        } else {
            false
        };
        out.push(LockedSkill {
            name,
            source: entry.source,
            reference: entry.reference,
            path: entry.path,
            commit: entry.commit,
            exclude: entry.exclude,
            present,
            dirty,
        });
    }
    Ok(out)
}

/// Checks each pinned skill's branch head upstream. Errors on one skill are
/// reported in its status instead of failing the whole check.
pub fn check(repo: &Path, exec: &dyn Executor) -> Result<Vec<SkillUpdateStatus>> {
    let lock = required_lock(repo)?;
    let mut out = Vec::new();
    for (name, entry) in &lock.skills {
        let pinned = entry.commit.clone();
        match remote_head(exec, &entry.source, &entry.reference) {
            Ok(latest) => {
                let state = match &pinned {
                    None => SkillCheckState::Unpinned,
                    Some(commit) if *commit == latest => SkillCheckState::UpToDate,
                    Some(_) => SkillCheckState::UpdateAvailable,
                };
                out.push(SkillUpdateStatus {
                    name: name.clone(),
                    source: entry.source.clone(),
                    reference: entry.reference.clone(),
                    path: entry.path.clone(),
                    pinned,
                    latest: Some(latest),
                    state,
                    error: None,
                });
            }
            Err(e) => out.push(SkillUpdateStatus {
                name: name.clone(),
                source: entry.source.clone(),
                reference: entry.reference.clone(),
                path: entry.path.clone(),
                pinned,
                latest: None,
                state: SkillCheckState::Error,
                error: Some(format!("{e:#}")),
            }),
        }
    }
    Ok(out)
}

/// Copies selected pinned skills from upstream into the repo's skills
/// source and moves their pins in `kitout.lock`. Refuses to replace a skill
/// directory with uncommitted changes unless `force` is set.
pub fn update(
    repo: &Path,
    source: &str,
    exec: &dyn Executor,
    names: &[String],
    force: bool,
) -> Result<SkillUpdateReport> {
    let mut lock = required_lock(repo)?;
    let selected: BTreeSet<String> = if names.is_empty() {
        lock.skills.keys().cloned().collect()
    } else {
        let unknown: Vec<&str> = names
            .iter()
            .filter(|name| !lock.skills.contains_key(*name))
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            bail!("skills: not in {LOCK_FILE}: {}", unknown.join(", "));
        }
        names.iter().cloned().collect()
    };

    let mut outcomes = Vec::new();
    for name in selected {
        match update_one(repo, source, exec, &mut lock, &name, force) {
            Ok(outcome) => outcomes.push(outcome),
            Err(e) => {
                let previous = lock
                    .skills
                    .get(&name)
                    .and_then(|entry| entry.commit.clone());
                outcomes.push(SkillUpdateOutcome {
                    name,
                    commit: previous.clone(),
                    previous,
                    state: SkillUpdateState::Error,
                    error: Some(format!("{e:#}")),
                });
            }
        }
    }
    Ok(SkillUpdateReport { outcomes })
}

fn update_one(
    repo: &Path,
    source: &str,
    exec: &dyn Executor,
    lock: &mut SkillsLock,
    name: &str,
    force: bool,
) -> Result<SkillUpdateOutcome> {
    let entry = lock
        .skills
        .get(name)
        .ok_or_else(|| anyhow!("skills: {name:?} is not in {LOCK_FILE}"))?
        .clone();
    let previous = entry.commit.clone();

    let temp = tempfile::tempdir().context("skills: create temporary directory")?;
    let checkout = temp.path().join("repo");
    let url = clone_url(&entry.source);
    let checkout_arg = path_arg(&checkout)?;
    exec.output_env(
        "git",
        &[
            "clone",
            "--quiet",
            "--depth",
            "1",
            "--branch",
            &entry.reference,
            "--filter=blob:none",
            &url,
            checkout_arg,
        ],
        GIT_ENV,
    )
    .with_context(|| format!("skills: clone {url} at {:?}", entry.reference))?;
    let commit = exec
        .output("git", &["-C", checkout_arg, "rev-parse", "HEAD"])
        .with_context(|| format!("skills: {name}: read cloned commit"))?
        .trim()
        .to_string();
    validate_commit(&commit).with_context(|| format!("skills: {name}: cloned commit"))?;

    if previous.as_deref() == Some(commit.as_str()) {
        return Ok(SkillUpdateOutcome {
            name: name.to_string(),
            previous,
            commit: Some(commit),
            state: SkillUpdateState::UpToDate,
            error: None,
        });
    }

    let relative = Path::new(source).join(name);
    let dest = repo.join(&relative);
    if !force && dest.exists() && is_dirty(exec, repo, &relative)? {
        bail!(
            "skills: {name}: {} has uncommitted changes; commit or discard them first (or pass --force)",
            relative.display()
        );
    }

    let src_root = if entry.path.is_empty() {
        checkout
    } else {
        checkout.join(&entry.path)
    };
    let skill_md = src_root.join("SKILL.md");
    if !skill_md.is_file() {
        let at = if entry.path.is_empty() {
            "<root>".to_string()
        } else {
            entry.path.clone()
        };
        bail!(
            "skills: {name}: {}@{:?} has no SKILL.md at {at}",
            entry.source,
            entry.reference
        );
    }
    let actual = read_skill_name(&skill_md)?;
    if actual != name {
        bail!("skills: {name}: upstream SKILL.md declares name {actual:?}");
    }

    install_dir(&src_root, &dest, name, &entry.exclude)?;

    let entry = lock
        .skills
        .get_mut(name)
        .ok_or_else(|| anyhow!("skills: {name:?} vanished from {LOCK_FILE}"))?;
    entry.commit = Some(commit.clone());
    save_lock(repo, lock)?;

    Ok(SkillUpdateOutcome {
        name: name.to_string(),
        previous,
        commit: Some(commit),
        state: SkillUpdateState::Updated,
        error: None,
    })
}

fn read_skill_name(skill_md: &Path) -> Result<String> {
    let text = fs::read_to_string(skill_md)
        .with_context(|| format!("skills: read {}", skill_md.display()))?;
    let rest = text
        .strip_prefix("---")
        .ok_or_else(|| anyhow!("skills: {} has no frontmatter", skill_md.display()))?;
    let end = rest
        .find("\n---")
        .ok_or_else(|| anyhow!("skills: {} has no closing frontmatter", skill_md.display()))?;
    let frontmatter = rest[..end].trim_start_matches(['\r', '\n']);
    #[derive(Deserialize)]
    struct Frontmatter {
        name: Option<String>,
    }
    let parsed: Frontmatter = serde_yaml_ng::from_str(frontmatter)
        .with_context(|| format!("skills: parse frontmatter of {}", skill_md.display()))?;
    parsed
        .name
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| anyhow!("skills: {} has no name in frontmatter", skill_md.display()))
}

fn install_dir(src_root: &Path, dest: &Path, name: &str, excludes: &[String]) -> Result<()> {
    let parent = dest
        .parent()
        .ok_or_else(|| anyhow!("skills: {} has no parent directory", dest.display()))?;
    fs::create_dir_all(parent).with_context(|| format!("skills: create {}", parent.display()))?;
    let staging = tempfile::Builder::new()
        .prefix(&format!(".{name}.staging-"))
        .tempdir_in(parent)
        .with_context(|| format!("skills: create staging in {}", parent.display()))?;
    copy_dir(src_root, src_root, staging.path(), excludes)?;
    replace_dir(staging.path(), dest, name)
}

fn copy_dir(root: &Path, from: &Path, to: &Path, excludes: &[String]) -> Result<()> {
    fs::create_dir_all(to).with_context(|| format!("skills: create {}", to.display()))?;
    for entry in fs::read_dir(from).with_context(|| format!("skills: read {}", from.display()))? {
        let entry = entry.with_context(|| format!("skills: read {}", from.display()))?;
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .with_context(|| format!("skills: resolve {}", path.display()))?;
        let relative = relative.to_string_lossy().replace('\\', "/");
        if relative == ".git" {
            continue;
        }
        if excludes
            .iter()
            .any(|exclude| relative == *exclude || relative.starts_with(&format!("{exclude}/")))
        {
            continue;
        }
        let target = to.join(entry.file_name());
        let kind = entry
            .file_type()
            .with_context(|| format!("skills: stat {}", path.display()))?;
        if kind.is_symlink() {
            let link = fs::read_link(&path)
                .with_context(|| format!("skills: read link {}", path.display()))?;
            std::os::unix::fs::symlink(&link, &target)
                .with_context(|| format!("skills: link {}", target.display()))?;
        } else if kind.is_dir() {
            copy_dir(root, &path, &target, excludes)?;
        } else if kind.is_file() {
            fs::copy(&path, &target).with_context(|| {
                format!("skills: copy {} to {}", path.display(), target.display())
            })?;
        } else {
            bail!(
                "skills: {} is not a file, directory or symlink",
                path.display()
            );
        }
    }
    Ok(())
}

fn replace_dir(staging: &Path, dest: &Path, name: &str) -> Result<()> {
    let parent = dest
        .parent()
        .ok_or_else(|| anyhow!("skills: {} has no parent directory", dest.display()))?;
    let backup = parent.join(format!(".{name}.backup"));
    match fs::symlink_metadata(dest) {
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {
            remove_path(&backup)?;
            fs::rename(dest, &backup)
                .with_context(|| format!("skills: back up {}", dest.display()))?;
        }
        Ok(_) => bail!(
            "skills: {name}: {} exists and is not a directory",
            dest.display()
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| format!("skills: stat {}", dest.display())),
    }
    if let Err(e) = fs::rename(staging, dest) {
        if backup.exists() {
            let _ = fs::rename(&backup, dest);
        }
        return Err(e).with_context(|| format!("skills: install into {}", dest.display()));
    }
    if backup.exists() {
        remove_path(&backup)?;
    }
    Ok(())
}

fn remove_path(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => Err(e),
    }
    .with_context(|| format!("skills: remove {}", path.display()))
}

#[cfg(test)]
mod tests;
