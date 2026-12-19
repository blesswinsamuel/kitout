//! Nix: what the system layer (nix-darwin or NixOS) built, nix's own
//! housekeeping, updating the repo's flake inputs, and switching the machine
//! to the system the repo's flake builds.
//!
//! Nix stays outside loadout's package plan: the flake declares the system's
//! packages, not `loadout.yaml`. This module reports what is there, runs the
//! maintenance commands (garbage collection, old generations), updates the
//! flake's lock file and lets nix itself build and switch to the flake's
//! system — always after showing the closure diff that the switch would
//! apply.

use std::path::Path;
use std::time::UNIX_EPOCH;

use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::events::ApplyEvent;
use crate::runner::SystemContext;

/// The system profile nix-darwin builds, and that NixOS uses too.
const SYSTEM_PROFILE: &str = "/nix/var/nix/profiles/system";
/// Where the `system-N-link` generation links live.
const SYSTEM_PROFILES: &str = "/nix/var/nix/profiles";
/// The current system closure; its size is the closest thing to "how big is
/// the system".
const CURRENT_SYSTEM: &str = "/run/current-system";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NixFlavor {
    Darwin,
    Nixos,
    Nix,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NixStatus {
    pub installed: bool,
    pub version: Option<String>,
    pub flavor: NixFlavor,
    pub system: Option<SystemStatus>,
    pub generations: Vec<Generation>,
    pub packages: Vec<ProfilePackage>,
    pub flake: Option<Flake>,
}

/// The running system: its generation, how many exist, and its closure size.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemStatus {
    pub generation: Option<u64>,
    pub count: usize,
    /// e.g. `5.6 GiB`, from `nix path-info -Sh /run/current-system`.
    pub size: Option<String>,
    /// Unix seconds, when the current generation was switched to.
    pub created: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Generation {
    pub number: u64,
    pub date: String,
    pub current: bool,
}

/// A package installed in the user's profile (`nix profile list`), as opposed
/// to the ones the flake puts in the system profile.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilePackage {
    pub name: String,
    pub version: Option<String>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Flake {
    pub path: String,
    pub inputs: Vec<FlakeInput>,
}

/// One locked input of the repo's flake, read from `flake.lock` — no flake
/// evaluation, so it costs nothing and works with nix missing.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlakeInput {
    pub name: String,
    pub source: String,
    /// Unix seconds; the commit's date as the forge reports it.
    pub last_modified: Option<i64>,
    pub rev: Option<String>,
}

/// Housekeeping that only nix can do, run from the Nix page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NixAction {
    CollectGarbage,
    WipeGenerations,
    UpdateFlake,
}

impl NixAction {
    pub fn label(self) -> &'static str {
        match self {
            NixAction::CollectGarbage => "Collect garbage",
            NixAction::WipeGenerations => "Delete old generations",
            NixAction::UpdateFlake => "Update flake inputs",
        }
    }

    pub fn command(self, repo: &Path) -> (String, Vec<String>) {
        match self {
            NixAction::CollectGarbage => ("nix".into(), vec!["store".into(), "gc".into()]),
            NixAction::WipeGenerations => (
                "nix-env".into(),
                vec!["--delete-generations".into(), "old".into()],
            ),
            NixAction::UpdateFlake => (
                "nix".into(),
                vec![
                    "flake".into(),
                    "update".into(),
                    "--flake".into(),
                    repo.display().to_string(),
                ],
            ),
        }
    }
}

/// What switching to the repo's flake would change, built before anything
/// touches the running system.
#[derive(Debug, Clone, Serialize)]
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
    pub current_generation: Option<u64>,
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
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosureChange {
    pub name: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub kind: ClosureChangeKind,
    /// Signed size difference, e.g. `+1.2 MiB` or `-40.0 KiB`.
    pub size_delta: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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

fn plan_switch_with(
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

/// The flake output name: `nix.host` from the host in `loadout.yaml`, else
/// the host name itself.
fn flake_host(host: &str, nix_host: Option<&str>) -> String {
    nix_host
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(host)
        .to_string()
}

fn system_attr(flavor: NixFlavor, host: &str) -> Result<String> {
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
fn switch_command(flavor: NixFlavor, flake: &str) -> (&'static str, Vec<String>) {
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

fn untracked_warning(status: &str) -> Option<String> {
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

/// Reports what nix has on this machine. Every command here is read-only, so
/// this is safe to call whenever the page opens.
pub fn status(ctx: &SystemContext, repo: &Path) -> Result<NixStatus> {
    let installed = ctx.exec.available("nix");
    let version = match installed {
        true => Some(parse_version(&ctx.exec.output("nix", &["--version"])?)),
        false => None,
    };
    Ok(NixStatus {
        installed,
        version,
        flavor: flavor(ctx),
        system: system_status(ctx),
        generations: ctx
            .exec
            .available("nix-env")
            .then(|| ctx.exec.output("nix-env", &["--list-generations"]))
            .transpose()?
            .map(|out| parse_generations(&out))
            .unwrap_or_default(),
        packages: match installed {
            // No profile is a normal state, not an error.
            true => ctx
                .exec
                .output("nix", &["profile", "list", "--json"])
                .map(|out| parse_profile_packages(&out))
                .unwrap_or_default(),
            false => Vec::new(),
        },
        flake: flake(repo),
    })
}

/// Runs one of nix's own maintenance commands, streaming its output.
pub fn run(
    action: NixAction,
    ctx: &SystemContext,
    repo: &Path,
    on_event: &mut dyn FnMut(ApplyEvent),
) -> Result<()> {
    if action == NixAction::UpdateFlake && !repo.join("flake.nix").is_file() {
        bail!("nix: no flake.nix in {}", repo.display());
    }
    let (program, args) = action.command(repo);
    if !ctx.exec.available(&program) {
        bail!("nix: {program} is not on PATH");
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    on_event(ApplyEvent::Stage {
        label: action.label().to_string(),
        total: 1,
    });
    on_event(ApplyEvent::Step {
        index: 1,
        text: format!("{program} {}", args.join(" ")),
        command: true,
    });
    ctx.exec.run(&program, &args, &mut |line| {
        on_event(ApplyEvent::Output {
            stderr: line.stderr,
            text: line.text.to_string(),
        });
    })
}

fn flavor(ctx: &SystemContext) -> NixFlavor {
    if ctx.exec.available("darwin-rebuild") {
        NixFlavor::Darwin
    } else if ctx.exec.available("nixos-rebuild") || Path::new("/etc/NIXOS").exists() {
        NixFlavor::Nixos
    } else {
        NixFlavor::Nix
    }
}

/// `nix (Nix) 2.34.8` → `2.34.8`.
fn parse_version(text: &str) -> String {
    text.split_whitespace()
        .last()
        .unwrap_or_default()
        .to_string()
}

fn system_status(ctx: &SystemContext) -> Option<SystemStatus> {
    let profile = Path::new(SYSTEM_PROFILE);
    let mut status = SystemStatus {
        generation: None,
        count: 0,
        size: None,
        created: None,
    };
    if !profile.exists() {
        return None;
    }
    let profiles = Path::new(SYSTEM_PROFILES);
    if let Ok(entries) = std::fs::read_dir(profiles) {
        status.count = entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| generation_number(&entry.file_name().to_string_lossy()).is_some())
            .count();
    }
    if let Ok(target) = std::fs::read_link(profile) {
        status.generation = target
            .file_name()
            .and_then(|name| generation_number(&name.to_string_lossy()));
        status.created = created_at(profile, &target);
    }
    status.size = ctx
        .exec
        .output("nix", &["path-info", "-Sh", CURRENT_SYSTEM])
        .ok()
        .and_then(|out| parse_size(&out));
    Some(status)
}

/// When the generation was switched to: the mtime of its own link. The link
/// is not resolved on purpose — every `/nix/store` path carries the epoch as
/// its mtime, so following it would report 1970 instead of the switch.
fn created_at(profile: &Path, target: &Path) -> Option<i64> {
    let link = if target.is_absolute() {
        target.to_path_buf()
    } else {
        Path::new(SYSTEM_PROFILES).join(target)
    };
    std::fs::symlink_metadata(&link)
        .or_else(|_| std::fs::symlink_metadata(profile))
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs() as i64)
}

/// `system-44-link` → `44`.
fn generation_number(name: &str) -> Option<u64> {
    name.strip_prefix("system-")?
        .strip_suffix("-link")?
        .parse()
        .ok()
}

/// The last field of `nix path-info -Sh`, e.g. `5.6 GiB` after the store path.
fn parse_size(text: &str) -> Option<String> {
    let line = text.lines().find(|line| !line.trim().is_empty())?;
    let size = match line.rsplit_once('\t') {
        Some((_, size)) => size.trim(),
        None => {
            let mut parts = line.split_whitespace().rev();
            let unit = parts.next()?;
            let value = parts.next()?;
            return Some(format!("{value} {unit}"));
        }
    };
    (!size.is_empty()).then(|| size.to_string())
}

/// `nix-env --list-generations` prints one
/// `  13   2026-09-25 14:00:38   (current)` per line.
fn parse_generations(text: &str) -> Vec<Generation> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let number = parts.next()?.parse().ok()?;
            let date = parts.next()?;
            let time = parts.next()?;
            Some(Generation {
                number,
                date: format!("{date} {time}"),
                current: line.contains("(current)"),
            })
        })
        .collect()
}

/// `nix profile list --json` returns `{ "elements": { name: { active,
/// storePaths, … } } }`.
fn parse_profile_packages(text: &str) -> Vec<ProfilePackage> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(elements) = json.get("elements").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    let mut packages: Vec<ProfilePackage> = elements
        .iter()
        .map(|(name, entry)| ProfilePackage {
            name: name.clone(),
            version: entry
                .get("storePaths")
                .and_then(|v| v.as_array())
                .and_then(|paths| paths.first())
                .and_then(|path| path.as_str())
                .and_then(|path| package_version(name, Path::new(path))),
            active: entry
                .get("active")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
        })
        .collect();
    packages.sort_by(|a, b| a.name.cmp(&b.name));
    packages
}

/// `/nix/store/<hash>-cloudflared-2026.9.1` → `2026.9.1`.
fn package_version(name: &str, store_path: &Path) -> Option<String> {
    let file = store_path.file_name()?.to_string_lossy();
    let (_, basename) = file.split_once('-')?;
    basename
        .strip_prefix(name)?
        .strip_prefix('-')
        .map(str::to_string)
}

/// The repo's `flake.lock`, if it has one.
pub fn flake(repo: &Path) -> Option<Flake> {
    let path = repo.join("flake.lock");
    let text = std::fs::read_to_string(&path).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let mut inputs: Vec<FlakeInput> = json
        .get("nodes")?
        .as_object()?
        .iter()
        .filter_map(|(name, node)| {
            let locked = node.get("locked")?;
            Some(FlakeInput {
                name: name.clone(),
                source: source_of(locked),
                last_modified: locked.get("lastModified").and_then(|v| v.as_i64()),
                rev: locked
                    .get("rev")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
            })
        })
        .collect();
    inputs.sort_by(|a, b| a.name.cmp(&b.name));
    Some(Flake {
        path: path.display().to_string(),
        inputs,
    })
}

fn source_of(locked: &serde_json::Value) -> String {
    if let Some(url) = locked.get("url").and_then(|v| v.as_str()) {
        return url.to_string();
    }
    let field = |key: &str| locked.get(key).and_then(|v| v.as_str());
    match (field("type"), field("owner"), field("repo")) {
        (Some(kind), Some(owner), Some(repo)) => format!("{kind}:{owner}/{repo}"),
        (Some(kind), _, Some(repo)) => format!("{kind}:{repo}"),
        (Some(kind), _, _) => kind.to_string(),
        _ => "-".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::fake::Fake;

    #[test]
    fn version_and_generations_are_parsed() {
        assert_eq!(parse_version("nix (Nix) 2.34.8\n"), "2.34.8");
        let generations = parse_generations(
            "   12   2026-09-20 10:00:00\n\
             \x20  13   2026-09-25 14:00:38   (current)\n",
        );
        assert_eq!(generations.len(), 2);
        assert_eq!(generations[1].number, 13);
        assert_eq!(generations[1].date, "2026-09-25 14:00:38");
        assert!(generations[1].current);
        assert!(!generations[0].current);
    }

    #[test]
    fn profile_packages_take_their_version_from_the_store_path() {
        let packages = parse_profile_packages(
            r#"{"elements":{"mutagen":{"active":true,"storePaths":["/nix/store/824ssfapy7c7hv3h2pqg6ssq6sa50qys-mutagen-0.18.1"]},"cloudflared":{"active":false,"storePaths":["/nix/store/x9ajk7bckp8g2wjw6xw61hprp521bckg-cloudflared-2026.9.1"]}}}"#,
        );
        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0].name, "cloudflared");
        assert_eq!(packages[0].version.as_deref(), Some("2026.9.1"));
        assert!(!packages[0].active);
        assert_eq!(packages[1].version.as_deref(), Some("0.18.1"));
    }

    #[test]
    fn profile_packages_tolerate_a_profile_with_no_elements() {
        assert!(parse_profile_packages("{\"elements\":{}}").is_empty());
        assert!(parse_profile_packages("not json").is_empty());
    }

    #[test]
    fn generation_links_are_recognised() {
        assert_eq!(generation_number("system-44-link"), Some(44));
        assert_eq!(generation_number("system-link"), None);
        assert_eq!(generation_number("per-user"), None);
    }

    #[test]
    fn the_closure_size_is_the_last_field() {
        assert_eq!(
            parse_size("/nix/store/abc-darwin-system\t5.6 GiB\n").as_deref(),
            Some("5.6 GiB")
        );
    }

    #[test]
    fn a_flake_lock_yields_its_inputs() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("flake.lock"),
            r#"{"nodes":{"root":{"inputs":{}},"nixpkgs":{"locked":{"lastModified":1792737899,"rev":"abc123","owner":"NixOS","repo":"nixpkgs","type":"github"}},"some":{"locked":{"url":"path:/nix/store/x","type":"path"}}}}"#,
        )
        .unwrap();
        let flake = flake(dir.path()).unwrap();
        assert_eq!(flake.inputs.len(), 2);
        assert_eq!(flake.inputs[0].name, "nixpkgs");
        assert_eq!(flake.inputs[0].source, "github:NixOS/nixpkgs");
        assert_eq!(flake.inputs[0].rev.as_deref(), Some("abc123"));
        assert_eq!(flake.inputs[1].source, "path:/nix/store/x");
    }

    #[test]
    fn a_repo_without_a_flake_has_no_flake() {
        let dir = tempfile::tempdir().unwrap();
        assert!(flake(dir.path()).is_none());
    }

    #[test]
    fn status_reads_the_version_and_flavor_without_touching_the_system() {
        let fake = Fake::new(
            &["nix", "nix-env", "darwin-rebuild"],
            &[
                ("nix --version", "nix (Nix) 2.34.8\n"),
                (
                    "nix-env --list-generations",
                    "  13  2026-09-25 14:00:38  (current)\n",
                ),
                ("nix profile list --json", "{\"elements\":{}}"),
                (
                    "nix path-info -Sh /run/current-system",
                    "/nix/store/x\t5.6 GiB\n",
                ),
            ],
        );
        let ctx = SystemContext {
            home: Path::new("/home/u"),
            exec: &fake,
        };
        let repo = tempfile::tempdir().unwrap();
        let status = status(&ctx, repo.path()).unwrap();
        assert!(status.installed);
        assert_eq!(status.version.as_deref(), Some("2.34.8"));
        assert_eq!(status.flavor, NixFlavor::Darwin);
        assert_eq!(status.generations.len(), 1);
    }

    #[test]
    fn status_on_a_machine_without_nix_runs_nothing() {
        let fake = Fake::new(&[], &[]);
        let ctx = SystemContext {
            home: Path::new("/home/u"),
            exec: &fake,
        };
        let repo = tempfile::tempdir().unwrap();
        let status = status(&ctx, repo.path()).unwrap();
        assert!(!status.installed);
        assert!(status.version.is_none());
        assert!(status.packages.is_empty());
        assert!(status.generations.is_empty());
    }

    #[test]
    fn maintenance_commands_stream_through_the_executor() {
        let fake = Fake::new(&["nix", "nix-env"], &[]);
        let ctx = SystemContext {
            home: Path::new("/home/u"),
            exec: &fake,
        };
        let repo = tempfile::tempdir().unwrap();
        std::fs::write(repo.path().join("flake.nix"), "{ }\n").unwrap();
        let mut events = 0;
        run(NixAction::CollectGarbage, &ctx, repo.path(), &mut |_| {
            events += 1
        })
        .unwrap();
        run(NixAction::WipeGenerations, &ctx, repo.path(), &mut |_| {
            events += 1
        })
        .unwrap();
        run(NixAction::UpdateFlake, &ctx, repo.path(), &mut |_| {
            events += 1
        })
        .unwrap();
        assert_eq!(
            fake.calls(),
            vec![
                "nix store gc".to_string(),
                "nix-env --delete-generations old".to_string(),
                format!("nix flake update --flake {}", repo.path().display()),
            ]
        );
        assert_eq!(events, 6);
    }

    #[test]
    fn updating_the_flake_needs_a_flake() {
        let fake = Fake::new(&["nix"], &[]);
        let ctx = SystemContext {
            home: Path::new("/home/u"),
            exec: &fake,
        };
        let repo = tempfile::tempdir().unwrap();
        let err = run(NixAction::UpdateFlake, &ctx, repo.path(), &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("no flake.nix"), "{err}");
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn a_missing_nix_is_reported_before_running() {
        let fake = Fake::new(&[], &[]);
        let ctx = SystemContext {
            home: Path::new("/home/u"),
            exec: &fake,
        };
        let repo = tempfile::tempdir().unwrap();
        let err = run(NixAction::CollectGarbage, &ctx, repo.path(), &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("not on PATH"), "{err}");
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn closure_diffs_are_parsed_without_colours() {
        let changes = parse_diff_closures(
            "\x1b[32;1madded: ∅ → 1.2.3, 4.6 MiB\x1b[0m\n\
             removed: 1.0 → ∅, -2.8 MiB\n\
             upgraded: 5.2p15 → 5.2p32, +20.1 KiB\n\
             rebuilt: 1.0 (same version), 1.0\n\
             brotli: 125.2 KiB\n\
             brotli2: -125.2 KiB\n\
             eps: ∅ → ε, 28.8 KiB\n\
             warning: Git tree '/x' is dirty\n\
             not a diff line\n",
        );
        assert_eq!(
            changes,
            vec![
                ClosureChange {
                    name: "added".into(),
                    from: None,
                    to: Some("1.2.3".into()),
                    kind: ClosureChangeKind::Added,
                    size_delta: Some("+4.6 MiB".into()),
                },
                ClosureChange {
                    name: "removed".into(),
                    from: Some("1.0".into()),
                    to: None,
                    kind: ClosureChangeKind::Removed,
                    size_delta: Some("-2.8 MiB".into()),
                },
                ClosureChange {
                    name: "upgraded".into(),
                    from: Some("5.2p15".into()),
                    to: Some("5.2p32".into()),
                    kind: ClosureChangeKind::Changed,
                    size_delta: Some("+20.1 KiB".into()),
                },
                ClosureChange {
                    name: "brotli".into(),
                    from: None,
                    to: None,
                    kind: ClosureChangeKind::Changed,
                    size_delta: Some("+125.2 KiB".into()),
                },
                ClosureChange {
                    name: "brotli2".into(),
                    from: None,
                    to: None,
                    kind: ClosureChangeKind::Changed,
                    size_delta: Some("-125.2 KiB".into()),
                },
                ClosureChange {
                    name: "eps".into(),
                    from: None,
                    to: Some("ε".into()),
                    kind: ClosureChangeKind::Added,
                    size_delta: Some("+28.8 KiB".into()),
                },
            ]
        );
    }

    #[test]
    fn untracked_files_get_a_warning() {
        assert_eq!(untracked_warning(" M flake.nix\n"), None);
        let one = untracked_warning("?? nix/new.nix\n").unwrap();
        assert!(one.contains("1 untracked file"), "{one}");
        assert!(one.contains("git add"), "{one}");
        let two = untracked_warning("?? a\n?? b\n").unwrap();
        assert!(two.contains("2 untracked files"), "{two}");
        assert!(two.contains("are ignored"), "{two}");
    }

    #[test]
    fn the_flake_output_names_follow_the_flavor() {
        assert_eq!(
            system_attr(NixFlavor::Darwin, "mac").unwrap(),
            "darwinConfigurations.mac.system"
        );
        assert_eq!(
            system_attr(NixFlavor::Nixos, "box").unwrap(),
            "nixosConfigurations.box.config.system.build.toplevel"
        );
        assert!(system_attr(NixFlavor::Nix, "mac").is_err());
        assert_eq!(flake_host("host", None), "host");
        assert_eq!(flake_host("host", Some(" macbook ")), "macbook");
        assert_eq!(flake_host("host", Some("  ")), "host");
        let (program, args) = switch_command(NixFlavor::Darwin, "/r#mac");
        assert_eq!(program, "sudo");
        assert_eq!(args, ["darwin-rebuild", "switch", "--flake", "/r#mac"]);
        let (program, args) = switch_command(NixFlavor::Nixos, "/r#box");
        assert_eq!(program, "sudo");
        assert_eq!(args, ["nixos-rebuild", "switch", "--flake", "/r#box"]);
    }

    fn switch_fixture(lines: &[&str]) -> (tempfile::TempDir, Fake, String, String) {
        let repo = tempfile::tempdir().unwrap();
        std::fs::write(repo.path().join("flake.nix"), "{ }\n").unwrap();
        let target = "/nix/store/new-system".to_string();
        let current = "/nix/store/old-system".to_string();
        let target_ref = format!("{}#darwinConfigurations.mac.system", repo.path().display());
        let mut fake = Fake::new(
            &["nix", "darwin-rebuild"],
            &[
                (
                    &format!("nix path-info -Sh {current}"),
                    "/nix/store/old\t5.6 GiB\n",
                ),
                (
                    &format!("nix path-info -Sh {target}"),
                    "/nix/store/new\t6.1 GiB\n",
                ),
            ],
        )
        .with_lines(
            "nix",
            &["build", "--no-link", "--print-out-paths", &target_ref],
            &[&target],
        );
        if !lines.is_empty() {
            fake = fake.with_lines("nix", &["store", "diff-closures", &current, &target], lines);
        }
        (repo, fake, current, target)
    }

    #[test]
    fn a_switch_plan_builds_and_diffs_against_the_running_system() {
        let (repo, fake, current, target) = switch_fixture(&[
            "hello: ∅ → 2.12.1, 1.5 MiB",
            "bash: 5.2p15 → 5.2p32, +20.1 KiB",
        ]);
        let ctx = SystemContext {
            home: Path::new("/home/u"),
            exec: &fake,
        };
        let mut events = Vec::new();
        let plan = plan_switch_with(
            &ctx,
            repo.path(),
            "laptop",
            Some("mac"),
            Some(&current),
            &mut |event| events.push(event),
        )
        .unwrap();
        assert_eq!(plan.flavor, NixFlavor::Darwin);
        assert_eq!(plan.host, "mac");
        assert_eq!(plan.flake, format!("{}#mac", repo.path().display()));
        assert_eq!(
            plan.command,
            format!(
                "sudo darwin-rebuild switch --flake {}#mac",
                repo.path().display()
            )
        );
        assert_eq!(plan.target, target);
        assert!(!plan.up_to_date);
        assert_eq!(plan.size_before.as_deref(), Some("5.6 GiB"));
        assert_eq!(plan.size_after.as_deref(), Some("6.1 GiB"));
        assert_eq!(plan.changes.len(), 2);
        assert_eq!(plan.changes[0].kind, ClosureChangeKind::Added);
        assert_eq!(plan.changes[1].kind, ClosureChangeKind::Changed);
        assert_eq!(plan.fingerprint.len(), 64);
        assert!(events.iter().any(|e| matches!(e, ApplyEvent::Stage { .. })));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ApplyEvent::Output { .. }))
        );

        // The fingerprint follows the flake's contents.
        std::fs::write(repo.path().join("flake.nix"), "{ description = \"x\"; }\n").unwrap();
        let again = plan_switch_with(
            &ctx,
            repo.path(),
            "laptop",
            Some("mac"),
            Some(&current),
            &mut |_| {},
        )
        .unwrap();
        assert_ne!(again.fingerprint, plan.fingerprint);
    }

    #[test]
    fn a_plan_that_matches_the_running_system_is_up_to_date() {
        let repo = tempfile::tempdir().unwrap();
        std::fs::write(repo.path().join("flake.nix"), "{ }\n").unwrap();
        let target = "/nix/store/same-system";
        let target_ref = format!(
            "{}#darwinConfigurations.laptop.system",
            repo.path().display()
        );
        let fake = Fake::new(
            &["nix", "darwin-rebuild"],
            &[(
                &format!("nix path-info -Sh {target}"),
                "/nix/store/x\t5 GiB\n",
            )],
        )
        .with_lines(
            "nix",
            &["build", "--no-link", "--print-out-paths", &target_ref],
            &[target],
        );
        let ctx = SystemContext {
            home: Path::new("/home/u"),
            exec: &fake,
        };
        let plan =
            plan_switch_with(&ctx, repo.path(), "laptop", None, Some(target), &mut |_| {}).unwrap();
        assert!(plan.up_to_date);
        assert!(plan.changes.is_empty());
        assert!(
            !fake
                .calls()
                .iter()
                .any(|call| call.contains("diff-closures"))
        );
    }

    #[test]
    fn a_switch_runs_the_rebuild_only_for_the_previewed_repo_state() {
        let (repo, fake, current, _) = switch_fixture(&["hello: ∅ → 2.12.1, 1.5 MiB"]);
        let ctx = SystemContext {
            home: Path::new("/home/u"),
            exec: &fake,
        };
        let plan = plan_switch_with(
            &ctx,
            repo.path(),
            "laptop",
            Some("mac"),
            Some(&current),
            &mut |_| {},
        )
        .unwrap();

        let err = switch_system(
            &ctx,
            repo.path(),
            "laptop",
            Some("mac"),
            "stale",
            &mut |_| {},
        )
        .unwrap_err();
        assert!(err.to_string().contains("repo changed"), "{err}");
        assert!(
            !fake
                .calls()
                .iter()
                .any(|call| call.starts_with("sudo darwin-rebuild"))
        );

        switch_system(
            &ctx,
            repo.path(),
            "laptop",
            Some("mac"),
            &plan.fingerprint,
            &mut |_| {},
        )
        .unwrap();
        let want = format!(
            "sudo darwin-rebuild switch --flake {}#mac",
            repo.path().display()
        );
        assert!(fake.calls().contains(&want), "{:?}", fake.calls());
    }

    #[test]
    fn a_machine_without_a_system_profile_cannot_plan_a_switch() {
        let repo = tempfile::tempdir().unwrap();
        std::fs::write(repo.path().join("flake.nix"), "{ }\n").unwrap();
        let fake = Fake::new(&["nix"], &[]);
        let ctx = SystemContext {
            home: Path::new("/home/u"),
            exec: &fake,
        };
        let err =
            plan_switch_with(&ctx, repo.path(), "laptop", None, None, &mut |_| {}).unwrap_err();
        assert!(err.to_string().starts_with("nix:"), "{err}");
        assert!(fake.calls().is_empty(), "{:?}", fake.calls());
    }
}
