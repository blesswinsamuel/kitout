//! Machine and repo health checks (`kitout doctor`).
//! All checks run locally via `Context` and `Executor` — no network calls.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;

use crate::runner::Executor;
use crate::{Action, Engine, paths};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum CheckLevel {
    Ok,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DoctorCheck {
    pub category: String,
    pub name: String,
    pub level: CheckLevel,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    pub checks: Vec<DoctorCheck>,
    #[ts(type = "number")]
    pub ok_count: usize,
    #[ts(type = "number")]
    pub warn_count: usize,
    #[ts(type = "number")]
    pub error_count: usize,
}

impl DoctorReport {
    fn from_checks(checks: Vec<DoctorCheck>) -> DoctorReport {
        let ok_count = checks.iter().filter(|c| c.level == CheckLevel::Ok).count();
        let warn_count = checks
            .iter()
            .filter(|c| c.level == CheckLevel::Warn)
            .count();
        let error_count = checks
            .iter()
            .filter(|c| c.level == CheckLevel::Error)
            .count();
        DoctorReport {
            checks,
            ok_count,
            warn_count,
            error_count,
        }
    }
}

pub fn run(engine: &Engine, exec: &dyn Executor) -> Result<DoctorReport> {
    let mut checks = Vec::new();
    let resolved = engine.resolve()?;

    // 1. Core & profile-relevant CLI prerequisites.
    check_tool(
        &mut checks,
        exec,
        "git",
        true,
        "needed for repo sync and commits",
    );

    let needs_mise = resolved.packages.mise.is_some();
    check_tool(
        &mut checks,
        exec,
        "mise",
        needs_mise,
        "manages packages.mise tools",
    );

    let brew = &resolved.packages.brew;
    let needs_brew = !brew.taps.is_empty() || !brew.formulae.is_empty() || !brew.casks.is_empty();
    check_tool(
        &mut checks,
        exec,
        "brew",
        needs_brew,
        "manages packages.brew formulae and casks",
    );

    let needs_mas = !brew.mas.is_empty();
    check_tool(
        &mut checks,
        exec,
        "mas",
        needs_mas,
        "manages Mac App Store apps",
    );

    let needs_dock = resolved.macos.dock.is_some();
    let needs_default_apps = !resolved.macos.default_apps.is_empty();
    if needs_dock {
        check_tool(
            &mut checks,
            exec,
            "dockutil",
            true,
            "manages macos.dock entries",
        );
    }
    if needs_default_apps {
        check_tool(
            &mut checks,
            exec,
            "utiluti",
            true,
            "manages macos.defaultApps",
        );
    }

    // 2. Secret references (never exposes values).
    if let Ok(secret_refs) = engine.secrets() {
        let uses_op = secret_refs
            .iter()
            .any(|s| s.backend == Some(crate::SecretScheme::Op));
        if uses_op {
            check_tool(
                &mut checks,
                exec,
                "op",
                true,
                "resolves op:// 1Password secret refs",
            );
        }
        let unresolved = secret_refs.iter().filter(|s| !s.resolved).count();
        if secret_refs.is_empty() {
            checks.push(DoctorCheck {
                category: "secrets".into(),
                name: "Secret references".into(),
                level: CheckLevel::Ok,
                message: "None configured for this host.".into(),
            });
        } else if unresolved == 0 {
            checks.push(DoctorCheck {
                category: "secrets".into(),
                name: "Secret references".into(),
                level: CheckLevel::Ok,
                message: format!("All {} reference(s) resolve.", secret_refs.len()),
            });
        } else {
            checks.push(DoctorCheck {
                category: "secrets".into(),
                name: "Secret references".into(),
                level: CheckLevel::Warn,
                message: format!(
                    "{unresolved} of {} reference(s) do not resolve; dependent files stay blocked.",
                    secret_refs.len()
                ),
            });
        }
    }

    // 3. Git repository health.
    if let Ok(status) = engine.repo_status() {
        if !status.is_git {
            checks.push(DoctorCheck {
                category: "repo".into(),
                name: "Git repository".into(),
                level: CheckLevel::Warn,
                message: "Repo folder is not its own git repository.".into(),
            });
        } else if !status.changes.is_empty() {
            checks.push(DoctorCheck {
                category: "repo".into(),
                name: "Working tree".into(),
                level: CheckLevel::Warn,
                message: format!("{} uncommitted path(s).", status.changes.len()),
            });
        } else if status.behind > 0 {
            checks.push(DoctorCheck {
                category: "repo".into(),
                name: "Remote sync".into(),
                level: CheckLevel::Warn,
                message: format!("{} commit(s) behind upstream.", status.behind),
            });
        } else {
            checks.push(DoctorCheck {
                category: "repo".into(),
                name: "Git repository".into(),
                level: CheckLevel::Ok,
                message: format!(
                    "Clean on {}.",
                    if status.detached {
                        "detached HEAD"
                    } else {
                        status.branch.as_deref().unwrap_or("HEAD")
                    }
                ),
            });
        }
    }

    // 4. Broken symlinks at managed targets.
    let mut broken = Vec::new();
    for file in &resolved.files {
        if let Ok(meta) = fs::symlink_metadata(&file.path)
            && meta.file_type().is_symlink()
            && !file.path.exists()
        {
            broken.push(paths::display(&file.path, &engine.ctx.home));
        }
    }
    if broken.is_empty() {
        checks.push(DoctorCheck {
            category: "files".into(),
            name: "Managed symlinks".into(),
            level: CheckLevel::Ok,
            message: "No broken symlinks at managed targets.".into(),
        });
    } else {
        checks.push(DoctorCheck {
            category: "files".into(),
            name: "Managed symlinks".into(),
            level: CheckLevel::Error,
            message: format!("Broken symlink(s): {}", broken.join(", ")),
        });
    }

    // 5. Orphaned files under `<repo>/files/`.
    let orphans = find_orphaned_files(&engine.ctx.repo, &resolved.files);
    if orphans.is_empty() {
        checks.push(DoctorCheck {
            category: "repo".into(),
            name: "Orphaned files".into(),
            level: CheckLevel::Ok,
            message: "All files under files/ are referenced (or directory is absent).".into(),
        });
    } else {
        let preview = if orphans.len() > 5 {
            format!("{} (+{} more)", orphans[..5].join(", "), orphans.len() - 5)
        } else {
            orphans.join(", ")
        };
        checks.push(DoctorCheck {
            category: "repo".into(),
            name: "Orphaned files".into(),
            level: CheckLevel::Warn,
            message: format!(
                "{} unreferenced file(s) in files/: {preview}",
                orphans.len()
            ),
        });
    }

    // 6. Plan summary (conflicts / blocked).
    if let Ok(plan) = engine.plan() {
        let conflicts = plan
            .items
            .iter()
            .filter(|i| i.action == Action::Conflict)
            .count();
        let blocked = plan
            .items
            .iter()
            .filter(|i| i.action == Action::Blocked)
            .count()
            + plan
                .packages
                .iter()
                .filter(|p| p.action == Action::Blocked)
                .count()
            + plan
                .macos
                .iter()
                .filter(|m| m.action == Action::Blocked)
                .count();
        if conflicts > 0 {
            checks.push(DoctorCheck {
                category: "plan".into(),
                name: "Conflicts".into(),
                level: CheckLevel::Warn,
                message: format!("{conflicts} file conflict(s) need a decision in Changes."),
            });
        }
        if blocked > 0 {
            checks.push(DoctorCheck {
                category: "plan".into(),
                name: "Blocked items".into(),
                level: CheckLevel::Warn,
                message: format!("{blocked} item(s) are currently blocked."),
            });
        }
        if conflicts == 0 && blocked == 0 {
            checks.push(DoctorCheck {
                category: "plan".into(),
                name: "Plan health".into(),
                level: CheckLevel::Ok,
                message: "No conflicts or blocked items.".into(),
            });
        }
    }

    Ok(DoctorReport::from_checks(checks))
}

fn check_tool(
    checks: &mut Vec<DoctorCheck>,
    exec: &dyn Executor,
    name: &str,
    needed: bool,
    purpose: &str,
) {
    if exec.available(name) {
        checks.push(DoctorCheck {
            category: "tools".into(),
            name: name.to_string(),
            level: CheckLevel::Ok,
            message: format!("Available ({purpose})."),
        });
    } else if needed {
        checks.push(DoctorCheck {
            category: "tools".into(),
            name: name.to_string(),
            level: CheckLevel::Error,
            message: format!("Missing — {purpose}."),
        });
    }
}

fn find_orphaned_files(repo: &Path, files: &[crate::resolve::ResolvedFile]) -> Vec<String> {
    let root = repo.join("files");
    if !root.is_dir() {
        return Vec::new();
    }
    let referenced: BTreeSet<PathBuf> = files
        .iter()
        .filter_map(|f| f.source_path.as_ref())
        .filter_map(|p| fs::canonicalize(p).ok().or_else(|| Some(p.clone())))
        .collect();
    let mut orphans = Vec::new();
    walk_files(&root, &root, &referenced, &mut orphans);
    orphans.sort();
    orphans
}

fn walk_files(root: &Path, dir: &Path, referenced: &BTreeSet<PathBuf>, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() && !meta.file_type().is_symlink() {
            walk_files(root, &path, referenced, out);
            continue;
        }
        let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if !referenced.contains(&canon)
            && !referenced.contains(&path)
            && let Ok(rel) = path.strip_prefix(root)
        {
            out.push(format!("files/{}", rel.display()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Context;
    use crate::runner::{Executor, Line};
    use std::sync::Arc;

    struct FakeExec {
        tools: Vec<&'static str>,
    }

    impl Executor for FakeExec {
        fn available(&self, program: &str) -> bool {
            self.tools.contains(&program)
        }
        fn output(&self, _program: &str, _args: &[&str]) -> Result<String> {
            anyhow::bail!("unused in doctor test")
        }
        fn output_env(
            &self,
            _program: &str,
            _args: &[&str],
            _env: &[(&str, &str)],
        ) -> Result<String> {
            anyhow::bail!("unused in doctor test")
        }
        fn run(
            &self,
            _program: &str,
            _args: &[&str],
            _on_line: &mut dyn FnMut(Line<'_>),
        ) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn reports_missing_required_tools_orphans_and_broken_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let home = tmp.path().join("home");
        let state = tmp.path().join("state");
        fs::create_dir_all(repo.join("files")).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::write(repo.join("files/zshrc"), "echo hi\n").unwrap();
        fs::write(repo.join("files/unused.conf"), "orphan\n").unwrap();
        fs::write(
            repo.join("kitout.yaml"),
            "version: 1\nhosts:\n  mac:\n    profiles: [base]\nprofiles:\n  base:\n    files:\n      ~/.zshrc: files/zshrc\n    packages:\n      mise:\n        node: lts\n",
        )
        .unwrap();

        #[cfg(unix)]
        std::os::unix::fs::symlink(tmp.path().join("does-not-exist"), home.join(".zshrc")).unwrap();

        let ctx = Context {
            repo,
            host: "mac".into(),
            home,
            state_dir: state,
        };
        let exec = Arc::new(FakeExec { tools: vec!["git"] });
        let engine = Engine::with_executor(ctx, exec.clone()).unwrap();
        let report = run(&engine, exec.as_ref()).unwrap();

        assert!(
            report
                .checks
                .iter()
                .any(|c| c.name == "mise" && c.level == CheckLevel::Error),
            "{:?}",
            report.checks
        );
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.name == "Orphaned files" && c.message.contains("files/unused.conf")),
            "{:?}",
            report.checks
        );
        #[cfg(unix)]
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.name == "Managed symlinks" && c.level == CheckLevel::Error),
            "{:?}",
            report.checks
        );
    }
}
