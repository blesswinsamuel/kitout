//! Previewing and applying nix-darwin / NixOS flake switches, including
//! closure diff parsing and repo-state verification.

use std::path::Path;

use anyhow::{Context as _, Result, anyhow, bail};
use serde::Serialize;
use sha2::{Digest as _, Sha256};

use crate::events::ApplyEvent;
use crate::runner::SystemContext;

use super::{CURRENT_SYSTEM, NixFlavor, SYSTEM_PROFILE, flavor, generation_number, parse_size};

/// What switching to the repo's flake would change, built before anything
/// touches the running system.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SwitchPlan {
    pub flavor: NixFlavor,
    /// Output name under `darwinConfigurations` / `nixosConfigurations`.
    pub host: String,
    /// `<repo>#<host>`, as passed to the rebuild command.
    pub flake: String,
    /// The store path the running system points at, when it can be read.
    pub current: Option<String>,
    /// The store path the repo's flake built.
    pub target: String,
    /// The repo builds exactly the system that is already running.
    pub up_to_date: bool,
    #[ts(type = "number | null")]
    pub current_generation: Option<u64>,
    #[ts(type = "number | null")]
    pub next_generation: Option<u64>,
    pub size_before: Option<String>,
    pub size_after: Option<String>,
    pub changes: Vec<ClosureChange>,
    pub warnings: Vec<String>,
    /// Identifies the repo state this plan built from. A switch only runs
    /// while it still matches.
    pub fingerprint: String,
    /// The rebuild command a switch runs.
    pub command: String,
}

/// One package or component that differs between the running system and the
/// one the flake builds, from `nix store diff-closures`.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ClosureChange {
    pub name: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub kind: ClosureChangeKind,
    /// Signed size difference, e.g. `+1.2 MiB` or `-40.0 KiB`.
    pub size_delta: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum ClosureChangeKind {
    Added,
    Removed,
    Changed,
}

/// Builds the system the repo's flake describes and compares it with the
/// running one. Changes nothing on the machine.
pub fn plan_switch(
    ctx: &SystemContext,
    repo: &Path,
    host: &str,
    nix_host: Option<&str>,
    on_event: &mut dyn FnMut(ApplyEvent),
) -> Result<SwitchPlan> {
    let current = current_system();
    plan_switch_with(ctx, repo, host, nix_host, current.as_deref(), on_event)
}

pub(super) fn plan_switch_with(
    ctx: &SystemContext,
    repo: &Path,
    host: &str,
    nix_host: Option<&str>,
    current: Option<&str>,
    on_event: &mut dyn FnMut(ApplyEvent),
) -> Result<SwitchPlan> {
    if !ctx.exec.available("nix") {
        bail!("nix: nix is not on PATH");
    }
    let flavor = switch_flavor(ctx)?;
    if !repo.join("flake.nix").is_file() {
        bail!("nix: no flake.nix in {}", repo.display());
    }
    let attr = flake_host(host, nix_host);
    let system_attr = system_attr(flavor, &attr)?;
    let flake = format!("{}#{}", repo.display(), attr);
    let target_ref = format!("{}#{}", repo.display(), system_attr);

    on_event(ApplyEvent::Stage {
        label: "Build system".to_string(),
        total: 2,
    });
    on_event(ApplyEvent::Step {
        index: 1,
        text: format!("nix build --no-link --print-out-paths {target_ref}"),
        command: true,
    });
    let mut paths = Vec::new();
    ctx.exec
        .run(
            "nix",
            &["build", "--no-link", "--print-out-paths", &target_ref],
            &mut |line| {
                if !line.stderr && !line.text.trim().is_empty() {
                    paths.push(line.text.trim().to_string());
                }
                on_event(ApplyEvent::Output {
                    stderr: line.stderr,
                    text: line.text.to_string(),
                });
            },
        )
        .with_context(|| format!("nix: build {target_ref}"))?;
    let target = paths
        .last()
        .cloned()
        .ok_or_else(|| anyhow!("nix: build printed no system path"))?;
    let up_to_date = current == Some(target.as_str());

    let mut changes = Vec::new();
    if up_to_date {
        on_event(ApplyEvent::Step {
            index: 2,
            text: "the repo builds the system that is already running".to_string(),
            command: false,
        });
    } else {
        let compare = current.unwrap_or(CURRENT_SYSTEM);
        on_event(ApplyEvent::Step {
            index: 2,
            text: format!("nix store diff-closures {compare} {target}"),
            command: true,
        });
        let mut output = String::new();
        ctx.exec
            .run(
                "nix",
                &["store", "diff-closures", compare, &target],
                &mut |line| {
                    let text = strip_ansi(line.text);
                    output.push_str(&text);
                    output.push('\n');
                    on_event(ApplyEvent::Output {
                        stderr: line.stderr,
                        text,
                    });
                },
            )
            .with_context(|| format!("nix: diff closures of {target}"))?;
        changes = parse_diff_closures(&output);
    }

    let size_of = |path: &str| {
        ctx.exec
            .output("nix", &["path-info", "-Sh", path])
            .ok()
            .and_then(|out| parse_size(&out))
    };
    let (fingerprint, warnings) = repo_state(ctx, repo, &attr, flavor)?;
    let current_generation = current_generation();
    let size_after = size_of(&target);
    let (program, args) = switch_command(flavor, &flake);

    Ok(SwitchPlan {
        flavor,
        host: attr,
        flake,
        current: current.map(str::to_string),
        target,
        up_to_date,
        current_generation,
        next_generation: current_generation.map(|n| n + 1),
        size_before: current.and_then(size_of),
        size_after,
        changes,
        warnings,
        fingerprint,
        command: format!("{program} {}", args.join(" ")),
    })
}

/// Switches the machine to the repo's flake, streaming the rebuild output.
/// Refuses when the repo changed after the preview the fingerprint came from.
pub fn switch_system(
    ctx: &SystemContext,
    repo: &Path,
    host: &str,
    nix_host: Option<&str>,
    fingerprint: &str,
    on_event: &mut dyn FnMut(ApplyEvent),
) -> Result<()> {
    if !ctx.exec.available("nix") {
        bail!("nix: nix is not on PATH");
    }
    let flavor = switch_flavor(ctx)?;
    if !repo.join("flake.nix").is_file() {
        bail!("nix: no flake.nix in {}", repo.display());
    }
    let attr = flake_host(host, nix_host);
    system_attr(flavor, &attr)?;
    let (current, _) = repo_state(ctx, repo, &attr, flavor)?;
    if current != fingerprint {
        bail!("nix: the repo changed since the preview; preview the switch again");
    }
    let flake = format!("{}#{}", repo.display(), attr);
    let (program, args) = switch_command(flavor, &flake);
    on_event(ApplyEvent::Stage {
        label: "Switch system".to_string(),
        total: 1,
    });
    on_event(ApplyEvent::Step {
        index: 1,
        text: format!("{program} {}", args.join(" ")),
        command: true,
    });
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    ctx.exec
        .run(program, &refs, &mut |line| {
            on_event(ApplyEvent::Output {
                stderr: line.stderr,
                text: line.text.to_string(),
            });
        })
        .with_context(|| format!("nix: {program} switch"))
}

/// The running system's store path, through `/run/current-system`.
fn current_system() -> Option<String> {
    std::fs::canonicalize(CURRENT_SYSTEM)
        .ok()
        .map(|p| p.display().to_string())
}

/// The active system generation number, from the profile symlink.
fn current_generation() -> Option<u64> {
    let target = std::fs::read_link(SYSTEM_PROFILE).ok()?;
    generation_number(&target.file_name()?.to_string_lossy())
}

fn switch_flavor(ctx: &SystemContext) -> Result<NixFlavor> {
    match flavor(ctx) {
        NixFlavor::Darwin if ctx.exec.available("darwin-rebuild") => Ok(NixFlavor::Darwin),
        NixFlavor::Nixos if ctx.exec.available("nixos-rebuild") => Ok(NixFlavor::Nixos),
        NixFlavor::Darwin => bail!("nix: darwin-rebuild is not on PATH"),
        NixFlavor::Nixos => bail!("nix: nixos-rebuild is not on PATH"),
        NixFlavor::Nix => bail!(
            "nix: no system configuration to switch; this machine is not running nix-darwin or NixOS"
        ),
    }
}

/// The flake output name: `nix.host` from the host in `kitout.yaml`, else
/// the host name itself.
pub(super) fn flake_host(host: &str, nix_host: Option<&str>) -> String {
    nix_host
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(host)
        .to_string()
}

pub(super) fn system_attr(flavor: NixFlavor, host: &str) -> Result<String> {
    match flavor {
        NixFlavor::Darwin => Ok(format!("darwinConfigurations.{host}.system")),
        NixFlavor::Nixos => Ok(format!(
            "nixosConfigurations.{host}.config.system.build.toplevel"
        )),
        NixFlavor::Nix => bail!("nix: no system configuration for plain nix"),
    }
}

/// System activation needs root; `darwin-rebuild` refuses to run otherwise,
/// and sudo's password prompt is handled by the runner on a pty.
pub(super) fn switch_command(flavor: NixFlavor, flake: &str) -> (&'static str, Vec<String>) {
    let rebuild = match flavor {
        NixFlavor::Nixos => "nixos-rebuild",
        _ => "darwin-rebuild",
    };
    (
        "sudo",
        vec![
            rebuild.to_string(),
            "switch".to_string(),
            "--flake".to_string(),
            flake.to_string(),
        ],
    )
}

/// Hashes what nix will actually see in the repo, so a preview cannot be
/// applied to a different flake. For a git repo that is HEAD plus the working
/// tree's tracked changes; untracked files are invisible to nix flakes.
fn repo_state(
    ctx: &SystemContext,
    repo: &Path,
    attr: &str,
    flavor: NixFlavor,
) -> Result<(String, Vec<String>)> {
    let mut hasher = Sha256::new();
    hasher.update(format!("{}:{attr}\n", flavor_name(flavor)));
    let repo_str = repo.display().to_string();
    let mut warnings = Vec::new();

    match ctx
        .exec
        .output("git", &["-C", &repo_str, "rev-parse", "HEAD"])
    {
        Ok(head) => {
            hasher.update(head.trim().as_bytes());
            hasher.update(b"\n");
            let diff = ctx
                .exec
                .output("git", &["-C", &repo_str, "diff", "HEAD", "--binary"])
                .unwrap_or_default();
            hasher.update(diff.as_bytes());
            if !diff.trim().is_empty() {
                warnings.push("Uncommitted changes in the repo will be switched.".to_string());
            }
            let status = ctx
                .exec
                .output(
                    "git",
                    &[
                        "-C",
                        &repo_str,
                        "status",
                        "--porcelain",
                        "--untracked-files=all",
                    ],
                )
                .unwrap_or_default();
            if let Some(warning) = untracked_warning(&status) {
                warnings.push(warning);
            }
        }
        Err(_) => {
            hash_tree(repo, repo, &mut hasher)?;
            warnings.push(
                "The repo is not a git repository; nix copies the whole flake directory."
                    .to_string(),
            );
        }
    }

    let hex: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok((hex, warnings))
}

fn flavor_name(flavor: NixFlavor) -> &'static str {
    match flavor {
        NixFlavor::Darwin => "darwin",
        NixFlavor::Nixos => "nixos",
        NixFlavor::Nix => "nix",
    }
}

/// Hashes every file under `dir` except VCS and build output directories.
fn hash_tree(root: &Path, dir: &Path, hasher: &mut Sha256) -> Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .with_context(|| format!("nix: read {}", dir.display()))?
        .filter_map(|entry| entry.ok())
        .collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        if matches!(name.to_str(), Some(".git" | "target" | "node_modules")) {
            continue;
        }
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            hash_tree(root, &path, hasher)?;
        } else if kind.is_file() {
            let relative = path.strip_prefix(root).unwrap_or(&path);
            hasher.update(relative.display().to_string().as_bytes());
            hasher.update(b"\0");
            let bytes =
                std::fs::read(&path).with_context(|| format!("nix: read {}", path.display()))?;
            hasher.update(&bytes);
            hasher.update(b"\0");
        }
    }
    Ok(())
}

pub(super) fn untracked_warning(status: &str) -> Option<String> {
    let count = status
        .lines()
        .filter(|line| line.starts_with("?? "))
        .count();
    (count > 0).then(|| {
        let (file, verb, pronoun) = if count == 1 {
            ("file", "is", "it")
        } else {
            ("files", "are", "them")
        };
        format!(
            "{count} untracked {file} in the repo {verb} ignored by nix flakes; `git add` {pronoun} to include {pronoun}."
        )
    })
}

/// Parses `nix store diff-closures` output, ignoring ANSI colours. Lines look
/// like `bash: 5.2 → 5.3, 2.8 MiB`, `foo: ∅ → 1.0, +1.2 MiB`,
/// `bar: 1.0 → ∅, -1.2 MiB`, or `brotli: 125.2 KiB` when only the size moved.
pub fn parse_diff_closures(text: &str) -> Vec<ClosureChange> {
    let text = strip_ansi(text);
    let mut changes = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        let Some((name, rest)) = line.split_once(": ") else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let (versions, delta) = split_delta(rest.trim());
        let mut size_delta = delta.map(normalize_delta);
        let (from, to, kind) = if let Some((from, to)) = versions.split_once(" → ") {
            let from = version_or_none(from);
            let to = version_or_none(to);
            let kind = match (&from, &to) {
                (None, Some(_)) => ClosureChangeKind::Added,
                (Some(_), None) => ClosureChangeKind::Removed,
                _ => ClosureChangeKind::Changed,
            };
            (from, to, kind)
        } else if is_size(versions) {
            // Same version, different store path: only the size changed.
            size_delta.get_or_insert_with(|| normalize_delta(versions));
            (None, None, ClosureChangeKind::Changed)
        } else {
            continue;
        };
        changes.push(ClosureChange {
            name: name.to_string(),
            from,
            to,
            kind,
            size_delta,
        });
    }
    changes
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.next() == Some('[') {
                for ch in chars.by_ref() {
                    if ch.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn split_delta(rest: &str) -> (&str, Option<&str>) {
    if let Some((before, after)) = rest.rsplit_once(", ")
        && is_size(after)
    {
        return (before.trim(), Some(after.trim()));
    }
    (rest, None)
}

fn version_or_none(version: &str) -> Option<String> {
    let version = version.trim();
    (!version.is_empty() && version != "∅").then(|| version.to_string())
}

fn normalize_delta(delta: &str) -> String {
    let delta = delta.trim();
    if delta.starts_with(['+', '-']) {
        delta.to_string()
    } else {
        format!("+{delta}")
    }
}

fn is_size(text: &str) -> bool {
    let text = text.trim();
    let Some((number, unit)) = text.rsplit_once(' ') else {
        return false;
    };
    let number = number.strip_prefix(['+', '-']).unwrap_or(number);
    let numeric = !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit() || c == '.')
        && number.parse::<f64>().is_ok();
    numeric
        && matches!(
            unit,
            "B" | "kB" | "KB" | "KiB" | "MB" | "MiB" | "GB" | "GiB" | "TB" | "TiB" | "PiB" | "EiB"
        )
}
