//! Nix: what the system layer (nix-darwin or NixOS) built, nix's own
//! housekeeping, updating the repo's flake inputs, and switching the machine
//! to the system the repo's flake builds.
//!
//! Nix stays outside kitout's package plan: the flake declares the system's
//! packages, not `kitout.yaml`. This module reports what is there, runs the
//! maintenance commands (garbage collection, old generations), updates the
//! flake's lock file and lets nix itself build and switch to the flake's
//! system — always after showing the closure diff that the switch would
//! apply.

use std::path::Path;
use std::time::UNIX_EPOCH;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::events::ApplyEvent;
use crate::runner::SystemContext;

mod switch;

pub use switch::{
    ClosureChange, ClosureChangeKind, SwitchPlan, parse_diff_closures, plan_switch, switch_system,
};

/// The system profile nix-darwin builds, and that NixOS uses too.
pub(super) const SYSTEM_PROFILE: &str = "/nix/var/nix/profiles/system";
/// Where the `system-N-link` generation links live.
pub(super) const SYSTEM_PROFILES: &str = "/nix/var/nix/profiles";
/// The current system closure; its size is the closest thing to "how big is
/// the system".
pub(super) const CURRENT_SYSTEM: &str = "/run/current-system";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum NixFlavor {
    Darwin,
    Nixos,
    Nix,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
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
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SystemStatus {
    #[ts(type = "number | null")]
    pub generation: Option<u64>,
    #[ts(type = "number")]
    pub count: usize,
    /// e.g. `5.6 GiB`, from `nix path-info -Sh /run/current-system`.
    pub size: Option<String>,
    /// Unix seconds, when the current generation was switched to.
    #[ts(type = "number | null")]
    pub created: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct Generation {
    #[ts(type = "number")]
    pub number: u64,
    pub date: String,
    pub current: bool,
}

/// A package installed in the user's profile (`nix profile list`), as opposed
/// to the ones the flake puts in the system profile.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ProfilePackage {
    pub name: String,
    pub version: Option<String>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct Flake {
    pub path: String,
    pub inputs: Vec<FlakeInput>,
}

/// One locked input of the repo's flake, read from `flake.lock` — no flake
/// evaluation, so it costs nothing and works with nix missing.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct FlakeInput {
    pub name: String,
    pub source: String,
    /// Unix seconds; the commit's date as the forge reports it.
    #[ts(type = "number | null")]
    pub last_modified: Option<i64>,
    pub rev: Option<String>,
}

/// Housekeeping that only nix can do, run from the Nix page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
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

pub(super) fn flavor(ctx: &SystemContext) -> NixFlavor {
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
pub(super) fn generation_number(name: &str) -> Option<u64> {
    name.strip_prefix("system-")?
        .strip_suffix("-link")?
        .parse()
        .ok()
}

/// The last field of `nix path-info -Sh`, e.g. `5.6 GiB` after the store path.
pub(super) fn parse_size(text: &str) -> Option<String> {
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
mod tests;
