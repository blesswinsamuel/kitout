//! Nix: what the system layer (nix-darwin or NixOS) built, and nix's own
//! housekeeping.
//!
//! Nix stays outside loadout's package plan: the flake declares the system's
//! packages, not `loadout.yaml`. This module only reports what is there and
//! delegates the maintenance commands (garbage collection, old generations)
//! to nix itself.

use std::path::Path;
use std::time::UNIX_EPOCH;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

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
}

impl NixAction {
    pub fn label(self) -> &'static str {
        match self {
            NixAction::CollectGarbage => "Collect garbage",
            NixAction::WipeGenerations => "Delete old generations",
        }
    }

    pub fn command(self) -> (&'static str, &'static [&'static str]) {
        match self {
            NixAction::CollectGarbage => ("nix", &["store", "gc"]),
            NixAction::WipeGenerations => ("nix-env", &["--delete-generations", "old"]),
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
    on_event: &mut dyn FnMut(ApplyEvent),
) -> Result<()> {
    let (program, args) = action.command();
    if !ctx.exec.available(program) {
        bail!("nix: {program} is not on PATH");
    }
    on_event(ApplyEvent::Stage {
        label: action.label().to_string(),
        total: 1,
    });
    on_event(ApplyEvent::Step {
        index: 1,
        text: format!("{program} {}", args.join(" ")),
        command: true,
    });
    ctx.exec.run(program, args, &mut |line| {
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
        let mut events = 0;
        run(NixAction::CollectGarbage, &ctx, &mut |_| events += 1).unwrap();
        run(NixAction::WipeGenerations, &ctx, &mut |_| events += 1).unwrap();
        assert_eq!(
            fake.calls(),
            ["nix store gc", "nix-env --delete-generations old"]
        );
        assert_eq!(events, 4);
    }

    #[test]
    fn a_missing_nix_is_reported_before_running() {
        let fake = Fake::new(&[], &[]);
        let ctx = SystemContext {
            home: Path::new("/home/u"),
            exec: &fake,
        };
        let err = run(NixAction::CollectGarbage, &ctx, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("not on PATH"), "{err}");
        assert!(fake.calls().is_empty());
    }
}
