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
mod tests {
    use super::*;
    use crate::runner::Line;
    use crate::runner::fake::Fake;
    use std::path::PathBuf;
    use std::sync::Mutex;

    const OLD: &str = "1111111111111111111111111111111111111111";
    const NEW: &str = "2222222222222222222222222222222222222222";

    fn write_lock(repo: &Path, json: &str) {
        fs::write(repo.join(LOCK_FILE), json).unwrap();
    }

    fn valid_lock() -> String {
        format!(
            r#"{{
  "version": 1,
  "skills": {{
    "demo": {{
      "source": "acme/skills",
      "ref": "main",
      "path": "skills/demo",
      "commit": "{OLD}"
    }}
  }}
}}"#
        )
    }

    fn write_skill(root: &Path, name: &str, extra: &str) {
        fs::create_dir_all(root).unwrap();
        fs::write(
            root.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: Demo\n---\n# Demo\n{extra}"),
        )
        .unwrap();
    }

    fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let target = to.join(entry.file_name());
            if path.is_dir() {
                copy_tree(&path, &target);
            } else {
                fs::copy(&path, &target).unwrap();
            }
        }
    }

    #[test]
    fn parses_and_round_trips_the_lock_file() {
        let tmp = tempfile::tempdir().unwrap();
        write_lock(tmp.path(), &valid_lock());
        let lock = load_lock(tmp.path()).unwrap().unwrap();
        assert_eq!(lock.version, 1);
        let entry = &lock.skills["demo"];
        assert_eq!(entry.source, "acme/skills");
        assert_eq!(entry.reference, "main");
        assert_eq!(entry.path, "skills/demo");
        assert_eq!(entry.commit.as_deref(), Some(OLD));

        save_lock(tmp.path(), &lock).unwrap();
        let text = fs::read_to_string(tmp.path().join(LOCK_FILE)).unwrap();
        assert!(
            text.starts_with("{\n  \"version\": 1,\n  \"skills\": {"),
            "{text}"
        );
        assert!(text.contains("\"source\": \"acme/skills\""), "{text}");
        assert!(text.ends_with('\n'), "{text}");
        assert_eq!(load_lock(tmp.path()).unwrap().unwrap().skills.len(), 1);
    }

    #[test]
    fn missing_lock_is_none_but_check_and_update_need_it() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = Fake::new(&["git"], &[]);
        assert!(load_lock(tmp.path()).unwrap().is_none());
        let err = check(tmp.path(), &fake).unwrap_err();
        assert!(
            err.to_string().contains("kitout.lock does not exist"),
            "{err}"
        );
        let err = update(tmp.path(), "skills", &fake, &[], false).unwrap_err();
        assert!(
            err.to_string().contains("kitout.lock does not exist"),
            "{err}"
        );
    }

    #[test]
    fn rejects_invalid_lock_entries() {
        let cases = [
            (r#"{"version": 2, "skills": {}}"#, "unsupported version"),
            (r#"{"version": 1, "skills": {}, "extra": 1}"#, "extra"),
            (
                r#"{"version": 1, "skills": {"../bad": {"source": "a/b", "ref": "main", "path": ""}}}"#,
                "invalid skill name",
            ),
            (
                r#"{"version": 1, "skills": {"demo": {"source": "https://github.com/a/b", "ref": "main", "path": ""}}}"#,
                "owner/repo",
            ),
            (
                r#"{"version": 1, "skills": {"demo": {"source": "a/b", "ref": "-main", "path": ""}}}"#,
                "branch name",
            ),
            (
                r#"{"version": 1, "skills": {"demo": {"source": "a/b", "ref": "main", "path": "../x"}}}"#,
                "normalized relative path",
            ),
            (
                r#"{"version": 1, "skills": {"demo": {"source": "a/b", "ref": "main", "path": "", "commit": "abc"}}}"#,
                "40-character hex commit",
            ),
            (
                r#"{"version": 1, "skills": {"demo": {"source": "a/b", "ref": "main", "path": "", "exclude": [""]}}}"#,
                "must not be empty",
            ),
            (
                r#"{"version": 1, "skills": {"demo": {"source": "a/b", "ref": "main", "path": "", "wat": 1}}}"#,
                "wat",
            ),
        ];
        for (json, expected) in cases {
            let tmp = tempfile::tempdir().unwrap();
            write_lock(tmp.path(), json);
            let err = format!("{:#}", load_lock(tmp.path()).unwrap_err());
            assert!(err.contains(expected), "{json}: {err}");
        }
    }

    #[test]
    fn remote_head_parses_the_branch_tip_and_rejects_odd_output() {
        let url = clone_url("acme/skills");
        let key = format!("git ls-remote {url} refs/heads/main");
        let fake = Fake::new(
            &["git"],
            &[(
                key.as_str(),
                "2222222222222222222222222222222222222222\trefs/heads/main\n",
            )],
        );
        assert_eq!(remote_head(&fake, "acme/skills", "main").unwrap(), NEW);

        let empty = Fake::new(&["git"], &[(key.as_str(), "")]);
        let err = remote_head(&empty, "acme/skills", "main").unwrap_err();
        assert!(err.to_string().contains("not found"), "{err}");

        let odd = Fake::new(&["git"], &[(key.as_str(), "nope\trefs/heads/main\n")]);
        let err = remote_head(&odd, "acme/skills", "main").unwrap_err();
        assert!(
            format!("{err:#}").contains("unexpected ls-remote"),
            "{err:#}"
        );
    }

    #[test]
    fn check_reports_up_to_date_updates_unpinned_and_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let lock = format!(
            r#"{{
  "version": 1,
  "skills": {{
    "current": {{"source": "acme/a", "ref": "main", "path": "", "commit": "{NEW}"}},
    "behind": {{"source": "acme/b", "ref": "main", "path": "", "commit": "{OLD}"}},
    "fresh": {{"source": "acme/c", "ref": "main", "path": ""}},
    "broken": {{"source": "acme/d", "ref": "main", "path": ""}}
  }}
}}"#
        );
        write_lock(tmp.path(), &lock);
        let fake = Fake::new(
            &["git"],
            &[
                (
                    "git ls-remote https://github.com/acme/a.git refs/heads/main",
                    &format!("{NEW}\trefs/heads/main\n"),
                ),
                (
                    "git ls-remote https://github.com/acme/b.git refs/heads/main",
                    &format!("{NEW}\trefs/heads/main\n"),
                ),
                (
                    "git ls-remote https://github.com/acme/c.git refs/heads/main",
                    &format!("{NEW}\trefs/heads/main\n"),
                ),
            ],
        );
        let statuses = check(tmp.path(), &fake).unwrap();
        let by_name: BTreeMap<_, _> = statuses.iter().map(|s| (s.name.as_str(), s)).collect();
        assert_eq!(by_name["current"].state, SkillCheckState::UpToDate);
        assert_eq!(by_name["behind"].state, SkillCheckState::UpdateAvailable);
        assert_eq!(by_name["behind"].latest.as_deref(), Some(NEW));
        assert_eq!(by_name["fresh"].state, SkillCheckState::Unpinned);
        assert_eq!(by_name["broken"].state, SkillCheckState::Error);
        assert!(by_name["broken"].error.is_some());
    }

    #[test]
    fn install_copies_files_skips_git_and_excludes_and_replaces() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("upstream");
        write_skill(&src, "demo", "");
        fs::create_dir_all(src.join(".git")).unwrap();
        fs::write(src.join(".git/config"), "gitdir").unwrap();
        fs::create_dir_all(src.join(".claude-plugin")).unwrap();
        fs::write(src.join(".claude-plugin/plugin.json"), "{}").unwrap();
        fs::create_dir_all(src.join("scripts")).unwrap();
        fs::write(src.join("scripts/run.sh"), "#!/bin/sh\n").unwrap();

        let dest = tmp.path().join("repo/skills/demo");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("stale.txt"), "old").unwrap();

        install_dir(&src, &dest, "demo", &[".claude-plugin".to_string()]).unwrap();
        assert!(dest.join("SKILL.md").is_file());
        assert!(dest.join("scripts/run.sh").is_file());
        assert!(!dest.join(".git").exists());
        assert!(!dest.join(".claude-plugin").exists());
        assert!(!dest.join("stale.txt").exists());
        assert!(!tmp.path().join("repo/skills/.demo.backup").exists());
    }

    struct GitSim {
        fixture: PathBuf,
        commit: String,
        dirty: bool,
        calls: Mutex<Vec<String>>,
    }

    impl GitSim {
        fn new(fixture: &Path, commit: &str) -> GitSim {
            GitSim {
                fixture: fixture.to_path_buf(),
                commit: commit.to_string(),
                dirty: false,
                calls: Mutex::new(Vec::new()),
            }
        }

        fn dirty(mut self, dirty: bool) -> GitSim {
            self.dirty = dirty;
            self
        }

        fn clone_url_and_branch(&self, args: &[&str]) -> (String, String) {
            let url = args
                .iter()
                .find(|arg| arg.starts_with("https://"))
                .expect("clone url");
            let branch = args
                .windows(2)
                .find_map(|pair| (pair[0] == "--branch").then(|| pair[1].to_string()))
                .expect("branch");
            (url.to_string(), branch)
        }
    }

    impl Executor for GitSim {
        fn available(&self, program: &str) -> bool {
            program == "git"
        }

        fn output(&self, program: &str, args: &[&str]) -> Result<String> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("{program} {}", args.join(" ")));
            if program != "git" {
                bail!("unexpected program {program}");
            }
            match args {
                ["clone", rest @ ..] => {
                    let checkout = PathBuf::from(rest.last().expect("checkout path"));
                    let (_, branch) = self.clone_url_and_branch(args);
                    assert_eq!(branch, "main");
                    copy_tree(&self.fixture, &checkout);
                    Ok(String::new())
                }
                ["-C", _, "rev-parse", "HEAD"] => Ok(format!("{}\n", self.commit)),
                ["-C", _, "status", "--porcelain", "--", _] => Ok(if self.dirty {
                    " M x\n".to_string()
                } else {
                    String::new()
                }),
                other => bail!("unexpected git args {other:?}"),
            }
        }

        fn output_env(
            &self,
            program: &str,
            args: &[&str],
            _env: &[(&str, &str)],
        ) -> Result<String> {
            self.output(program, args)
        }

        fn run(
            &self,
            _program: &str,
            _args: &[&str],
            _on_line: &mut dyn FnMut(Line<'_>),
        ) -> Result<()> {
            bail!("run is not used")
        }
    }

    #[test]
    fn update_copies_upstream_into_the_repo_and_moves_the_pin() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        let lock = valid_lock().replace(
            "\"path\": \"skills/demo\",",
            "\"path\": \"skills/demo\",\n      \"exclude\": [\".claude-plugin\"],",
        );
        write_lock(&repo, &lock);
        let old_dest = repo.join("skills/demo");
        fs::create_dir_all(&old_dest).unwrap();
        fs::write(old_dest.join("old.txt"), "old").unwrap();

        let fixture = tmp.path().join("upstream");
        let skill = fixture.join("skills/demo");
        write_skill(&skill, "demo", "");
        fs::create_dir_all(fixture.join(".git")).unwrap();
        fs::create_dir_all(skill.join(".claude-plugin")).unwrap();
        fs::write(skill.join(".claude-plugin/x"), "x").unwrap();
        fs::write(skill.join("new.txt"), "new").unwrap();

        let exec = GitSim::new(&fixture, NEW);
        let report = update(&repo, "skills", &exec, &[], false).unwrap();
        assert_eq!(report.outcomes.len(), 1);
        let outcome = &report.outcomes[0];
        assert_eq!(outcome.state, SkillUpdateState::Updated);
        assert_eq!(outcome.previous.as_deref(), Some(OLD));
        assert_eq!(outcome.commit.as_deref(), Some(NEW));
        assert!(old_dest.join("new.txt").is_file());
        assert!(old_dest.join("SKILL.md").is_file());
        assert!(!old_dest.join("old.txt").exists());
        assert!(!old_dest.join(".git").exists());
        assert!(!old_dest.join(".claude-plugin").exists());

        let lock = load_lock(&repo).unwrap().unwrap();
        assert_eq!(lock.skills["demo"].commit.as_deref(), Some(NEW));
    }

    #[test]
    fn update_keeps_excludes_from_the_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        let lock = valid_lock().replace(
            "\"path\": \"skills/demo\",",
            "\"path\": \"skills/demo\",\n      \"exclude\": [\"vendor\"],",
        );
        write_lock(&repo, &lock);
        let fixture = tmp.path().join("upstream");
        let skill = fixture.join("skills/demo");
        write_skill(&skill, "demo", "");
        fs::create_dir_all(skill.join("vendor")).unwrap();
        fs::write(skill.join("vendor/x"), "x").unwrap();

        let exec = GitSim::new(&fixture, NEW);
        let report = update(&repo, "skills", &exec, &[], false).unwrap();
        assert_eq!(report.outcomes[0].state, SkillUpdateState::Updated);
        let dest = repo.join("skills/demo");
        assert!(!dest.join("vendor").exists());
        assert!(dest.join("SKILL.md").is_file());
    }

    #[test]
    fn update_reports_up_to_date_without_touching_files() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        write_lock(&repo, &valid_lock());
        let fixture = tmp.path().join("upstream");
        write_skill(&fixture.join("skills/demo"), "demo", "");

        let exec = GitSim::new(&fixture, OLD);
        let report = update(&repo, "skills", &exec, &[], false).unwrap();
        assert_eq!(report.outcomes[0].state, SkillUpdateState::UpToDate);
        assert!(!repo.join("skills/demo").exists());
    }

    #[test]
    fn update_refuses_uncommitted_skill_changes_unless_forced() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        write_lock(&repo, &valid_lock());
        let dest = repo.join("skills/demo");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("local.txt"), "keep").unwrap();
        let fixture = tmp.path().join("upstream");
        let skill = fixture.join("skills/demo");
        write_skill(&skill, "demo", "");
        fs::write(skill.join("new.txt"), "new").unwrap();

        let exec = GitSim::new(&fixture, NEW).dirty(true);
        let report = update(&repo, "skills", &exec, &[], false).unwrap();
        assert_eq!(report.outcomes[0].state, SkillUpdateState::Error);
        assert!(
            report.outcomes[0]
                .error
                .as_deref()
                .unwrap()
                .contains("uncommitted changes")
        );
        assert!(dest.join("local.txt").is_file());
        assert_eq!(
            load_lock(&repo).unwrap().unwrap().skills["demo"]
                .commit
                .as_deref(),
            Some(OLD)
        );

        let exec = GitSim::new(&fixture, NEW).dirty(true);
        let report = update(&repo, "skills", &exec, &[], true).unwrap();
        assert_eq!(report.outcomes[0].state, SkillUpdateState::Updated);
        assert!(dest.join("new.txt").is_file());
        assert!(!dest.join("local.txt").exists());
    }

    #[test]
    fn update_rejects_name_mismatches_and_unknown_skills() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        write_lock(&repo, &valid_lock());
        let fixture = tmp.path().join("upstream");
        write_skill(&fixture.join("skills/demo"), "other", "");

        let exec = GitSim::new(&fixture, NEW);
        let err = update(&repo, "skills", &exec, &["nope".to_string()], false).unwrap_err();
        assert!(err.to_string().contains("not in kitout.lock"), "{err}");

        let report = update(&repo, "skills", &exec, &[], false).unwrap();
        assert_eq!(report.outcomes[0].state, SkillUpdateState::Error);
        assert!(
            report.outcomes[0]
                .error
                .as_deref()
                .unwrap()
                .contains("declares name")
        );
        assert!(!repo.join("skills/demo").exists());
    }

    #[test]
    fn locked_skills_reports_presence_and_dirty_state() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        write_lock(&repo, &valid_lock());
        let exec = GitSim::new(tmp.path(), NEW).dirty(true);
        let missing = locked_skills(&repo, "skills", &exec).unwrap();
        assert_eq!(missing.len(), 1);
        assert!(!missing[0].present);
        assert!(!missing[0].dirty);

        fs::create_dir_all(repo.join("skills/demo")).unwrap();
        let present = locked_skills(&repo, "skills", &exec).unwrap();
        assert!(present[0].present);
        assert!(present[0].dirty);
    }
}
