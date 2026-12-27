//! Git in the repo: cloning it, reading whether it is in sync with its
//! remote and clean, and committing the edits kitout itself makes. All of it
//! goes through `git`, so credentials, hooks and commit signing behave as
//! they do in a terminal.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, anyhow, bail};
use serde::Serialize;

use crate::config::Config;
use crate::runner::Executor;

/// Clones `url` into `dest` and checks that the result holds a
/// `kitout.yaml`. Returns the canonical repo path.
pub fn clone(url: &str, dest: &Path) -> Result<PathBuf> {
    if dest.exists() {
        bail!("repo: {} already exists", dest.display());
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("repo: create {}", parent.display()))?;
    }
    let out = Command::new("git")
        .args(["clone", "--", url])
        .arg(dest)
        .output()
        .context("repo: run git clone")?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        bail!("repo: git clone {url}: {}", stderr.trim());
    }
    let dest =
        std::fs::canonicalize(dest).with_context(|| format!("repo: resolve {}", dest.display()))?;
    Config::load(&dest)?;
    Ok(dest)
}

/// What happened to a path in the working tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    TypeChanged,
    Untracked,
    Conflicted,
}

/// One uncommitted path in the repo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RepoChange {
    /// Path relative to the repo.
    pub path: String,
    pub kind: ChangeKind,
    /// The index differs from HEAD.
    pub staged: bool,
    /// The working tree differs from the index.
    pub unstaged: bool,
}

/// The repo's git state. Read-only and local: ahead and behind compare with
/// the remote-tracking ref left by the last fetch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RepoStatus {
    /// Whether the repo directory is the root of a git work tree.
    pub is_git: bool,
    /// Current branch, or `None` when HEAD is detached.
    pub branch: Option<String>,
    pub detached: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub changes: Vec<RepoChange>,
}

/// One commit from `git log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RepoCommit {
    pub hash: String,
    pub subject: String,
    pub author: String,
    /// ISO-8601 strict author timestamp.
    pub date: String,
}

/// Reads the repo's git state without contacting a remote. A folder that is
/// not its own git work tree gives `is_git: false`.
pub fn status(repo: &Path, exec: &dyn Executor) -> Result<RepoStatus> {
    if !is_work_tree(repo, exec) {
        return Ok(RepoStatus::default());
    }
    let repo_arg = path_arg(repo)?;
    let out = exec
        .output(
            "git",
            &["-C", repo_arg, "status", "--porcelain=v2", "--branch", "-z"],
        )
        .with_context(|| format!("repo: git status in {}", repo.display()))?;
    Ok(parse_status(&out))
}

/// Returns up to `limit` most recent commits on HEAD. Returns an empty list
/// when the folder is not its own git repository or has no commits yet.
pub fn log(repo: &Path, exec: &dyn Executor, limit: usize) -> Result<Vec<RepoCommit>> {
    if limit == 0 || !is_work_tree(repo, exec) {
        return Ok(Vec::new());
    }
    let repo_arg = path_arg(repo)?;
    let count = limit.to_string();
    let out = exec.output(
        "git",
        &[
            "-C",
            repo_arg,
            "log",
            "-n",
            &count,
            "--format=%h%x1f%s%x1f%an%x1f%aI",
        ],
    );
    match out {
        Ok(text) => Ok(parse_log(&text)),
        Err(_) => Ok(Vec::new()),
    }
}

/// Runs `git fetch` in `repo`. Only called when the user explicitly asks.
pub fn fetch(repo: &Path, exec: &dyn Executor) -> Result<String> {
    run_sync(repo, exec, &["fetch"], "git fetch")
}

/// Runs `git pull --ff-only` in `repo`. Refuses non-fast-forward merges.
pub fn pull_ff(repo: &Path, exec: &dyn Executor) -> Result<String> {
    run_sync(repo, exec, &["pull", "--ff-only"], "git pull --ff-only")
}

/// Runs `git push` in `repo`. Only called when the user explicitly asks.
pub fn push(repo: &Path, exec: &dyn Executor) -> Result<String> {
    run_sync(repo, exec, &["push"], "git push")
}

fn run_sync(repo: &Path, exec: &dyn Executor, sub: &[&str], label: &str) -> Result<String> {
    if !is_work_tree(repo, exec) {
        bail!("repo: {} is not a git repository", repo.display());
    }
    let repo_arg = path_arg(repo)?;
    let mut args = vec!["-C", repo_arg];
    args.extend_from_slice(sub);
    exec.output("git", &args)
        .with_context(|| format!("repo: {label} in {}", repo.display()))
}

fn parse_log(out: &str) -> Vec<RepoCommit> {
    out.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, '\x1f');
            let hash = parts.next()?.trim();
            let subject = parts.next()?.trim();
            let author = parts.next()?.trim();
            let date = parts.next()?.trim();
            if hash.is_empty() {
                return None;
            }
            Some(RepoCommit {
                hash: hash.to_string(),
                subject: subject.to_string(),
                author: author.to_string(),
                date: date.to_string(),
            })
        })
        .collect()
}

/// Whether `relative` (a path inside the repo) has no uncommitted changes.
/// A folder that is not its own git work tree counts as dirty, so kitout
/// never commits into a repository it does not own.
pub fn is_clean(repo: &Path, exec: &dyn Executor, relative: &Path) -> bool {
    if !is_work_tree(repo, exec) {
        return false;
    }
    let (Ok(repo_arg), Ok(relative_arg)) = (path_arg(repo), path_arg(relative)) else {
        return false;
    };
    match exec.output(
        "git",
        &["-C", repo_arg, "status", "--porcelain", "--", relative_arg],
    ) {
        Ok(out) => out.trim().is_empty(),
        Err(_) => false,
    }
}

/// Commits `paths` (relative to the repo) as one commit with `message`,
/// staging only those paths and leaving anything else staged for the next
/// commit. Callers pass paths that were clean before kitout changed them, so
/// the user's own edits are never included. Returns the short hash, or `None`
/// when the folder is not its own git repo or none of the paths changed.
pub fn commit_paths(
    repo: &Path,
    exec: &dyn Executor,
    paths: &[&Path],
    message: &str,
) -> Result<Option<String>> {
    if paths.is_empty() || !is_work_tree(repo, exec) {
        return Ok(None);
    }
    let repo_arg = path_arg(repo)?;
    let paths: Vec<&str> = paths
        .iter()
        .map(|path| path_arg(path))
        .collect::<Result<_>>()?;

    let mut status = vec!["-C", repo_arg, "status", "--porcelain", "--"];
    status.extend(&paths);
    let out = exec
        .output("git", &status)
        .with_context(|| format!("repo: git status in {}", repo.display()))?;
    if out.trim().is_empty() {
        return Ok(None);
    }

    let mut add = vec!["-C", repo_arg, "add", "-A", "--"];
    add.extend(&paths);
    exec.output("git", &add)
        .with_context(|| format!("repo: git add {message:?}"))?;

    let mut commit = vec!["-C", repo_arg, "commit", "-m", message, "--"];
    commit.extend(&paths);
    exec.output("git", &commit)
        .with_context(|| format!("repo: git commit {message:?}"))?;

    let hash = exec
        .output("git", &["-C", repo_arg, "rev-parse", "--short", "HEAD"])
        .unwrap_or_default();
    Ok(Some(hash.trim().to_string()))
}

/// Whether the repo directory is the root of its own git work tree. A folder
/// inside someone else's repository is not.
fn is_work_tree(repo: &Path, exec: &dyn Executor) -> bool {
    let Ok(repo_arg) = path_arg(repo) else {
        return false;
    };
    let Ok(out) = exec.output("git", &["-C", repo_arg, "rev-parse", "--show-toplevel"]) else {
        return false;
    };
    let top = Path::new(out.trim());
    match (std::fs::canonicalize(top), std::fs::canonicalize(repo)) {
        (Ok(top), Ok(repo)) => top == repo,
        _ => top == repo,
    }
}

fn path_arg(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| anyhow!("repo: path {} is not valid UTF-8", path.display()))
}

/// Parses `git status --porcelain=v2 --branch -z`.
fn parse_status(out: &str) -> RepoStatus {
    let mut status = RepoStatus {
        is_git: true,
        ..RepoStatus::default()
    };
    let mut records = out.split('\0').filter(|record| !record.is_empty());
    while let Some(record) = records.next() {
        if let Some(header) = record.strip_prefix("# ") {
            match header.split_once(' ') {
                Some(("branch.head", "(detached)")) => status.detached = true,
                Some(("branch.head", head)) => status.branch = Some(head.to_string()),
                Some(("branch.upstream", upstream)) => {
                    status.upstream = Some(upstream.to_string());
                }
                Some(("branch.ab", counts)) => {
                    for part in counts.split_whitespace() {
                        if let Some(n) = part.strip_prefix('+') {
                            status.ahead = n.parse().unwrap_or(0);
                        } else if let Some(n) = part.strip_prefix('-') {
                            status.behind = n.parse().unwrap_or(0);
                        }
                    }
                }
                _ => {}
            }
        } else if let Some(path) = record.strip_prefix("? ") {
            status.changes.push(RepoChange {
                path: path.to_string(),
                kind: ChangeKind::Untracked,
                staged: false,
                unstaged: true,
            });
        } else if let Some(rest) = record.strip_prefix("u ") {
            // `u XY sub m1 m2 m3 mW h1 h2 h3 path`
            if let Some((_, path)) = entry_fields(rest, 9) {
                status.changes.push(RepoChange {
                    path: path.to_string(),
                    kind: ChangeKind::Conflicted,
                    staged: false,
                    unstaged: true,
                });
            }
        } else if let Some(rest) = record.strip_prefix("1 ") {
            // `1 XY sub mH mI mW hH hI path`
            if let Some((xy, path)) = entry_fields(rest, 7) {
                status.changes.push(change_of(xy, path));
            }
        } else if let Some(rest) = record.strip_prefix("2 ") {
            // `2 XY sub mH mI mW hH hI Xscore path`, then the original path as
            // its own NUL-terminated record.
            let _original = records.next();
            if let Some((xy, path)) = entry_fields(rest, 8) {
                status.changes.push(change_of(xy, path));
            }
        }
        // `! path` (ignored) and unknown records are not shown.
    }
    status
}

/// Splits an entry's `XY` status from its trailing path, skipping the fixed
/// fields in between. Paths may contain spaces, so only spaces count.
fn entry_fields(record: &str, skip: usize) -> Option<(&str, &str)> {
    let mut parts = record.splitn(skip + 1, ' ');
    let xy = parts.next()?;
    for _ in 1..skip {
        parts.next()?;
    }
    Some((xy, parts.next()?))
}

fn change_of(xy: &str, path: &str) -> RepoChange {
    let mut codes = xy.chars();
    let index = codes.next().unwrap_or('.');
    let worktree = codes.next().unwrap_or('.');
    let staged = index != '.';
    let unstaged = worktree != '.';
    let code = if staged { index } else { worktree };
    RepoChange {
        path: path.to_string(),
        kind: kind_of(code),
        staged,
        unstaged,
    }
}

fn kind_of(code: char) -> ChangeKind {
    match code {
        'A' | 'C' => ChangeKind::Added,
        'D' => ChangeKind::Deleted,
        'R' => ChangeKind::Renamed,
        'T' => ChangeKind::TypeChanged,
        'U' => ChangeKind::Conflicted,
        _ => ChangeKind::Modified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{Executor, Line};
    use std::sync::Mutex;

    #[test]
    fn clone_refuses_existing_dest() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("dotfiles");
        std::fs::create_dir(&dest).unwrap();
        let err = clone("https://example.com/x.git", &dest).unwrap_err();
        assert!(err.to_string().contains("already exists"), "{err}");
    }

    const SAMPLE: &str = concat!(
        "# branch.oid 52aa6b6\0",
        "# branch.head main\0",
        "# branch.upstream origin/main\0",
        "# branch.ab +2 -1\0",
        "1 .M N... 100644 100644 100644 aaa aaa kitout.yaml\0",
        "1 M. N... 100644 100644 100644 aaa aaa staged file.txt\0",
        "1 MM N... 100644 100644 100644 aaa aaa both.txt\0",
        "1 D. N... 100644 000000 000000 aaa 000 removed.txt\0",
        "2 R. N... 100644 100644 100644 aaa aaa R100 files/new.txt\0files/old.txt\0",
        "u UU N... 100644 100644 100644 100644 aaa aaa aaa conflict.txt\0",
        "? notes.txt\0",
    );

    #[test]
    fn parses_branch_sync_and_changes() {
        let status = parse_status(SAMPLE);
        assert!(status.is_git);
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert!(!status.detached);
        assert_eq!(status.upstream.as_deref(), Some("origin/main"));
        assert_eq!((status.ahead, status.behind), (2, 1));
        let changes: Vec<_> = status
            .changes
            .iter()
            .map(|c| (c.path.as_str(), c.kind, c.staged, c.unstaged))
            .collect();
        assert_eq!(
            changes,
            vec![
                ("kitout.yaml", ChangeKind::Modified, false, true),
                ("staged file.txt", ChangeKind::Modified, true, false),
                ("both.txt", ChangeKind::Modified, true, true),
                ("removed.txt", ChangeKind::Deleted, true, false),
                ("files/new.txt", ChangeKind::Renamed, true, false),
                ("conflict.txt", ChangeKind::Conflicted, false, true),
                ("notes.txt", ChangeKind::Untracked, false, true),
            ]
        );
    }

    #[test]
    fn parses_detached_head_without_upstream() {
        let status = parse_status("# branch.oid abc\0# branch.head (detached)\0");
        assert!(status.is_git);
        assert!(status.detached);
        assert_eq!(status.branch, None);
        assert_eq!(status.upstream, None);
        assert_eq!((status.ahead, status.behind), (0, 0));
        assert!(status.changes.is_empty());
    }

    #[test]
    fn a_folder_that_is_not_a_git_repo_has_no_status() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = Fake::new(&[]);
        fake.missing(&format!(
            "git -C {} rev-parse --show-toplevel",
            tmp.path().display()
        ));
        let got = status(tmp.path(), &fake).unwrap();
        assert!(!got.is_git);
        assert!(got.changes.is_empty());
        let path = Path::new("kitout.yaml");
        assert!(!is_clean(tmp.path(), &fake, path));
        assert_eq!(
            commit_paths(tmp.path(), &fake, &[path], "msg").unwrap(),
            None
        );
        // Every check stopped at `rev-parse`; nothing was added or committed.
        assert!(
            fake.calls().iter().all(|call| call.contains("rev-parse")),
            "{:?}",
            fake.calls()
        );
    }

    #[test]
    fn a_folder_inside_another_repo_is_not_its_own() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("dotfiles");
        std::fs::create_dir(&repo).unwrap();
        let fake = Fake::new(&[(
            &format!("git -C {} rev-parse --show-toplevel", repo.display()),
            &tmp.path().display().to_string(),
        )]);
        assert!(!status(&repo, &fake).unwrap().is_git);
    }

    #[test]
    fn reads_status_from_git() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path();
        let fake = Fake::new(&[
            (
                &format!("git -C {} rev-parse --show-toplevel", repo.display()),
                &repo.display().to_string(),
            ),
            (
                &format!(
                    "git -C {} status --porcelain=v2 --branch -z",
                    repo.display()
                ),
                SAMPLE,
            ),
        ]);
        let got = status(repo, &fake).unwrap();
        assert_eq!(got, parse_status(SAMPLE));
    }

    #[test]
    fn is_clean_reads_status_for_one_path() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path();
        let top = format!("git -C {} rev-parse --show-toplevel", repo.display());
        let clean = Fake::new(&[(&top, &repo.display().to_string())]);
        clean.add(
            &format!(
                "git -C {} status --porcelain -- kitout.yaml",
                repo.display()
            ),
            "",
        );
        assert!(is_clean(repo, &clean, Path::new("kitout.yaml")));

        let dirty = Fake::new(&[(&top, &repo.display().to_string())]);
        dirty.add(
            &format!(
                "git -C {} status --porcelain -- kitout.yaml",
                repo.display()
            ),
            " M kitout.yaml",
        );
        assert!(!is_clean(repo, &dirty, Path::new("kitout.yaml")));
    }

    #[test]
    fn commit_paths_stages_and_commits_only_those_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path();
        let at = repo.display();
        let fake = Fake::new(&[(
            &format!("git -C {at} rev-parse --show-toplevel"),
            &at.to_string(),
        )]);
        fake.add(
            &format!("git -C {at} status --porcelain -- kitout.yaml"),
            " M kitout.yaml",
        );
        fake.add(&format!("git -C {at} add -A -- kitout.yaml"), "");
        fake.add(
            &format!("git -C {at} commit -m chore(kitout): update agents -- kitout.yaml"),
            "",
        );
        fake.add(&format!("git -C {at} rev-parse --short HEAD"), "abc1234\n");
        let hash = commit_paths(
            repo,
            &fake,
            &[Path::new("kitout.yaml")],
            "chore(kitout): update agents",
        )
        .unwrap();
        assert_eq!(hash.as_deref(), Some("abc1234"));
        assert_eq!(
            fake.calls(),
            vec![
                format!("git -C {at} rev-parse --show-toplevel"),
                format!("git -C {at} status --porcelain -- kitout.yaml"),
                format!("git -C {at} add -A -- kitout.yaml"),
                format!("git -C {at} commit -m chore(kitout): update agents -- kitout.yaml"),
                format!("git -C {at} rev-parse --short HEAD"),
            ]
        );
    }

    #[test]
    fn commit_paths_skips_when_nothing_changed() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path();
        let at = repo.display();
        let fake = Fake::new(&[(
            &format!("git -C {at} rev-parse --show-toplevel"),
            &at.to_string(),
        )]);
        fake.add(
            &format!("git -C {at} status --porcelain -- kitout.yaml"),
            "",
        );
        let hash = commit_paths(repo, &fake, &[Path::new("kitout.yaml")], "msg").unwrap();
        assert_eq!(hash, None);
        assert_eq!(
            fake.calls(),
            vec![
                format!("git -C {at} rev-parse --show-toplevel"),
                format!("git -C {at} status --porcelain -- kitout.yaml"),
            ]
        );
    }

    #[test]
    fn parses_git_log_entries() {
        let sample = "a1b2c3d\x1ffeat: add tmux\x1fAlice\x1f2026-12-20T10:00:00+00:00\n\
                      d4e5f6a\x1fchore: bump mise\x1fBob\x1f2026-12-19T08:30:00Z\n";
        let commits = parse_log(sample);
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].hash, "a1b2c3d");
        assert_eq!(commits[0].subject, "feat: add tmux");
        assert_eq!(commits[0].author, "Alice");
        assert_eq!(commits[1].hash, "d4e5f6a");
    }

    #[test]
    fn sync_commands_require_a_git_repo_and_call_git() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path();
        let at = repo.display();
        let fake = Fake::new(&[
            (
                &format!("git -C {at} rev-parse --show-toplevel"),
                &at.to_string(),
            ),
            (&format!("git -C {at} fetch"), ""),
            (
                &format!("git -C {at} pull --ff-only"),
                "Already up to date.",
            ),
            (&format!("git -C {at} push"), "Everything up-to-date"),
        ]);
        assert!(fetch(repo, &fake).is_ok());
        assert_eq!(pull_ff(repo, &fake).unwrap(), "Already up to date.");
        assert_eq!(push(repo, &fake).unwrap(), "Everything up-to-date");
    }

    /// Canned `git` replies, recording every call.
    struct Fake {
        calls: Mutex<Vec<String>>,
        outputs: Mutex<Vec<(String, Result<String>)>>,
    }

    impl Fake {
        fn new(outputs: &[(&str, &str)]) -> Fake {
            let fake = Fake {
                calls: Mutex::new(Vec::new()),
                outputs: Mutex::new(Vec::new()),
            };
            for (key, value) in outputs {
                fake.outputs
                    .lock()
                    .unwrap()
                    .push((key.to_string(), Ok(value.to_string())));
            }
            fake
        }

        fn add(&self, key: &str, value: &str) {
            self.outputs
                .lock()
                .unwrap()
                .push((key.to_string(), Ok(value.to_string())));
        }

        fn missing(&self, key: &str) {
            self.outputs
                .lock()
                .unwrap()
                .push((key.to_string(), Err(anyhow!("not a git repository"))));
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Executor for Fake {
        fn available(&self, _program: &str) -> bool {
            true
        }

        fn output(&self, program: &str, args: &[&str]) -> Result<String> {
            let key = format!("{program} {}", args.join(" "));
            self.calls.lock().unwrap().push(key.clone());
            let outputs = self.outputs.lock().unwrap();
            match outputs.iter().find(|(k, _)| *k == key) {
                Some((_, Ok(value))) => Ok(value.clone()),
                Some((_, Err(e))) => Err(anyhow!("{e}")),
                None => Err(anyhow!("no canned output for {key:?}")),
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
            program: &str,
            args: &[&str],
            _on_line: &mut dyn FnMut(Line<'_>),
        ) -> Result<()> {
            let key = format!("{program} {}", args.join(" "));
            self.calls.lock().unwrap().push(key);
            Ok(())
        }
    }
}
