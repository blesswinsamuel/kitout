//! Packages: Homebrew (taps, formulae, casks, mas) and mise tools.
//!
//! There is no kitout-owned state here: the plan is the desired config
//! compared against the live system (`brew list`, `mise ls`, `mas list`).
//!
//! Prune only considers what the user asked for: `brew list
//! --installed-on-request` minus anything another formula still depends on
//! (`brew leaves`), so dependencies and kitout's own tools are never
//! removed.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::config::{CONFIG_FILE, Config, Mise, Packages};
use crate::events::ApplyEvent;
use crate::files::{Action, ApplyResult, Outcome};
use crate::runner::SystemContext;

mod brew;
mod mise;

use brew::{
    NEVER_PRUNE, brew_actual, brew_outdated, brew_removable, label_mas, mas_actual, mas_outdated,
};
pub use mise::mise_toml;
use mise::{allows, mise_actual, mise_outdated, satisfy};

/// The merged package lists of a host, with the profile that declared each.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Desired {
    pub brew: BrewDesired,
    pub mise: Option<MiseDesired>,
    pub prune: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrewDesired {
    pub taps: Vec<Named>,
    pub formulae: Vec<Named>,
    pub casks: Vec<Named>,
    pub mas: Vec<Named>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Named {
    pub name: String,
    pub profile: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MiseDesired {
    /// The profile that last declared mise.
    pub profile: String,
    /// The profile that last declared each tool.
    pub tool_profiles: BTreeMap<String, String>,
    pub config: Mise,
}

/// Merges one profile's packages into `into`; later profiles win where that
/// makes sense (mise tools, `prune`), and lists are unioned.
pub fn merge(into: &mut Desired, packages: &Packages, profile: &str) {
    let brew = &packages.brew;
    push(&mut into.brew.taps, &brew.taps, profile);
    push(&mut into.brew.formulae, &brew.formulae, profile);
    push(&mut into.brew.casks, &brew.casks, profile);
    push(
        &mut into.brew.mas,
        &brew.mas.iter().map(|m| m.0.clone()).collect::<Vec<_>>(),
        profile,
    );
    if let Some(prune) = packages.prune {
        into.prune = prune;
    }
    if let Some(mise) = &packages.mise {
        let target = into.mise.get_or_insert_with(|| MiseDesired {
            profile: profile.to_string(),
            tool_profiles: BTreeMap::new(),
            config: Mise::default(),
        });
        target.profile = profile.to_string();
        for tool in mise.tools.keys() {
            target
                .tool_profiles
                .insert(tool.clone(), profile.to_string());
        }
        target.config.tools.extend(mise.tools.clone());
        target.config.settings.extend(mise.settings.clone());
        target.config.env.extend(mise.env.clone());
    }
}

fn push(into: &mut Vec<Named>, names: &[String], profile: &str) {
    for name in names {
        if !into.iter().any(|n| &n.name == name) {
            into.push(Named {
                name: name.clone(),
                profile: profile.to_string(),
            });
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum PackageKind {
    Tap,
    Formula,
    Cask,
    Mas,
    Mise,
}

/// The tool that installs a group of kinds; the app groups its tabs this way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum PackageBackend {
    Brew,
    Mas,
    Mise,
}

impl PackageBackend {
    /// What the app calls this backend.
    pub fn label(self) -> &'static str {
        match self {
            PackageBackend::Brew => "Homebrew",
            PackageBackend::Mas => "Mac App Store",
            PackageBackend::Mise => "mise",
        }
    }

    pub fn kinds(self) -> &'static [PackageKind] {
        match self {
            PackageBackend::Brew => &[PackageKind::Tap, PackageKind::Formula, PackageKind::Cask],
            PackageBackend::Mas => &[PackageKind::Mas],
            PackageBackend::Mise => &[PackageKind::Mise],
        }
    }
}

/// How an outdated item can be upgraded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Upgrade {
    /// Run a backend command that upgrades the item in place.
    Run { command: String },
    /// Move the tool's pin in `kitout.yaml` to this version; install it with
    /// the next apply.
    Pin { version: String },
}

/// What a pin bump changed in `kitout.yaml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PinBump {
    pub tool: String,
    pub profile: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PackageItem {
    pub id: String,
    pub kind: PackageKind,
    pub name: String,
    /// A human name to show instead of the identifier, when the system knows
    /// one (App Store apps are listed by numeric id).
    pub display_name: Option<String>,
    /// The requested (mise) or installed version.
    pub version: Option<String>,
    /// A newer version available upstream, when the backend reports one.
    pub latest: Option<String>,
    pub profile: Option<String>,
    pub action: Action,
    pub reason: Option<String>,
    /// How to upgrade it, when it is installed and a newer version exists.
    pub upgrade: Option<Upgrade>,
}

pub(super) fn item(kind: PackageKind, name: &str, profile: Option<&str>) -> PackageItem {
    PackageItem {
        id: format!("{}:{}", kind_name(kind), name),
        kind,
        name: name.to_string(),
        display_name: None,
        version: None,
        latest: None,
        profile: profile.map(str::to_string),
        action: Action::Ok,
        reason: None,
        upgrade: None,
    }
}

fn kind_name(kind: PackageKind) -> &'static str {
    match kind {
        PackageKind::Tap => "tap",
        PackageKind::Formula => "formula",
        PackageKind::Cask => "cask",
        PackageKind::Mas => "mas",
        PackageKind::Mise => "mise",
    }
}

/// A newer version upstream: the installed versions and what is available.
#[derive(Debug, Clone)]
pub(super) struct Outdated {
    installed: Option<String>,
    pub(super) latest: String,
}

pub fn plan(desired: &Desired, ctx: &SystemContext) -> Result<Vec<PackageItem>> {
    plan_with(desired, ctx, true)
}

fn plan_with(
    desired: &Desired,
    ctx: &SystemContext,
    check_outdated: bool,
) -> Result<Vec<PackageItem>> {
    let mut items = Vec::new();
    let brew_wanted = !desired.brew.taps.is_empty()
        || !desired.brew.formulae.is_empty()
        || !desired.brew.casks.is_empty();
    let mas_wanted = !desired.brew.mas.is_empty();

    let brew = match (brew_wanted, ctx.exec.available("brew")) {
        (true, true) => Some(brew_actual(ctx)?),
        _ => None,
    };
    let mas_apps = match (mas_wanted, ctx.exec.available("mas")) {
        (true, true) => Some(mas_actual(ctx)?),
        _ => None,
    };
    let mas = mas_apps
        .as_ref()
        .map(|apps| apps.keys().cloned().collect::<BTreeSet<_>>());
    let removable = match (desired.prune, &brew) {
        (true, Some(_)) => Some(brew_removable(ctx)?),
        _ => None,
    };

    let outdated_brew = match (check_outdated, &brew) {
        (true, Some(_)) => brew_outdated(ctx),
        _ => BTreeMap::new(),
    };
    let outdated_mas = match (check_outdated, &mas_apps) {
        (true, Some(_)) => mas_outdated(ctx),
        _ => BTreeMap::new(),
    };
    let missing = "not found on PATH";

    // Taps have no remove: an unused tap is harmless.
    for n in &desired.brew.taps {
        let mut it = item(PackageKind::Tap, &n.name, Some(&n.profile));
        match &brew {
            None => {
                it.action = Action::Blocked;
                it.reason = Some(format!("brew {missing}"));
            }
            Some(actual) if !actual.taps.contains(&n.name) => it.action = Action::Create,
            Some(_) => {}
        }
        items.push(it);
    }

    for (kind, named, have, candidates) in [
        (
            PackageKind::Formula,
            &desired.brew.formulae,
            brew.as_ref().map(|b| &b.formulae),
            removable.as_ref(),
        ),
        (
            PackageKind::Cask,
            &desired.brew.casks,
            brew.as_ref().map(|b| &b.casks),
            brew.as_ref().map(|b| &b.casks),
        ),
        (
            PackageKind::Mas,
            &desired.brew.mas,
            mas.as_ref(),
            mas.as_ref(),
        ),
    ] {
        for n in named {
            let mut it = item(kind, &n.name, Some(&n.profile));
            match have {
                None => {
                    it.action = Action::Blocked;
                    it.reason = Some(format!("{} {missing}", kind_name(kind)));
                }
                Some(have) if !have.contains(&n.name) => it.action = Action::Create,
                Some(_) => {}
            }
            if matches!(kind, PackageKind::Formula | PackageKind::Cask)
                && let Some(old) = outdated_brew.get(&n.name)
            {
                it.version = old.installed.clone();
                it.latest = Some(old.latest.clone());
            }
            label_mas(&mut it, mas_apps.as_ref());
            if kind == PackageKind::Mas
                && let Some(latest) = outdated_mas.get(&n.name)
            {
                it.latest = Some(latest.clone());
            }
            if it.action == Action::Ok && it.latest.is_some() {
                it.upgrade = Some(Upgrade::Run {
                    command: upgrade_command(kind, &n.name)?,
                });
            }
            items.push(it);
        }
        if let Some(candidates) = candidates {
            let wanted: BTreeSet<&str> = named.iter().map(|n| n.name.as_str()).collect();
            for extra in candidates.iter().filter(|name| {
                !wanted.contains(name.as_str()) && !NEVER_PRUNE.contains(&name.as_str())
            }) {
                let mut it = item(kind, extra, None);
                it.action = Action::Remove;
                it.reason = Some("installed but no longer listed".into());
                label_mas(&mut it, mas_apps.as_ref());
                items.push(it);
            }
        }
    }

    if let Some(mise) = &desired.mise {
        if !ctx.exec.available("mise") {
            for tool in mise.config.tools.keys() {
                let mut it = item(PackageKind::Mise, tool, Some(&mise.profile));
                it.action = Action::Blocked;
                it.reason = Some(format!("mise {missing}"));
                items.push(it);
            }
            return Ok(items);
        }
        let installed = mise_actual(ctx)?;
        let outdated = if check_outdated {
            mise_outdated(ctx)
        } else {
            BTreeMap::new()
        };
        for tool in mise.config.tools.keys() {
            let requirement = mise.config.requirement(tool)?;
            let versions = installed.get(tool);
            let profile = mise
                .tool_profiles
                .get(tool)
                .map(String::as_str)
                .unwrap_or(&mise.profile);
            let mut it = item(PackageKind::Mise, tool, Some(profile));
            it.version = Some(requirement.clone());
            match satisfy(&requirement, versions) {
                Some(have) => it.version = Some(have),
                None if versions.is_none() => it.action = Action::Create,
                None => {
                    let have = versions.and_then(|v| v.first()).cloned();
                    it.action = Action::Update;
                    it.reason = Some(format!(
                        "{} → {requirement}",
                        have.as_deref().unwrap_or("not installed")
                    ));
                }
            }
            if let Some(latest) = outdated.get(tool)
                && it.version.as_deref() != Some(latest.as_str())
            {
                it.latest = Some(latest.clone());
            }
            if it.action == Action::Ok
                && let Some(latest) = &it.latest
            {
                it.upgrade = Some(if allows(&requirement, latest) {
                    Upgrade::Run {
                        command: upgrade_command(PackageKind::Mise, tool)?,
                    }
                } else {
                    Upgrade::Pin {
                        version: latest.clone(),
                    }
                });
            }
            items.push(it);
        }
        if desired.prune {
            for (tool, versions) in &installed {
                // Never uninstall the running tool, whatever its backend.
                if mise.config.tools.contains_key(tool)
                    || tool.rsplit([':', '/']).next() == Some("kitout")
                {
                    continue;
                }
                let mut it = item(PackageKind::Mise, tool, None);
                it.version = versions.first().cloned();
                it.action = Action::Remove;
                it.reason = Some("installed but no longer listed".into());
                items.push(it);
            }
        }
    }
    Ok(items)
}

fn upgrade_args(kind: PackageKind, name: &str) -> Result<(&'static str, Vec<&str>)> {
    match kind {
        PackageKind::Tap => bail!("packages: taps cannot be upgraded"),
        PackageKind::Formula => Ok(("brew", vec!["upgrade", name])),
        PackageKind::Cask => Ok(("brew", vec!["upgrade", "--cask", name])),
        PackageKind::Mas => Ok(("mas", vec!["upgrade", name])),
        PackageKind::Mise => Ok(("mise", vec!["upgrade", name])),
    }
}

/// The command that upgrades one item in place; for display in the UI.
pub fn upgrade_command(kind: PackageKind, name: &str) -> Result<String> {
    let (program, args) = upgrade_args(kind, name)?;
    Ok(format!("{program} {}", args.join(" ")))
}

/// Runs one item's backend upgrade command, streaming its output.
pub fn upgrade(
    kind: PackageKind,
    name: &str,
    ctx: &SystemContext,
    on_event: &mut dyn FnMut(ApplyEvent),
) -> Result<()> {
    let backend = match kind {
        PackageKind::Tap => bail!("packages: taps cannot be upgraded"),
        PackageKind::Formula | PackageKind::Cask => PackageBackend::Brew,
        PackageKind::Mas => PackageBackend::Mas,
        PackageKind::Mise => PackageBackend::Mise,
    };
    let (program, args) = upgrade_args(kind, name)?;
    if !ctx.exec.available(program) {
        bail!("packages: {program} is not on PATH");
    }
    on_event(ApplyEvent::Stage {
        label: stage_label(Some(backend)).to_string(),
        total: 1,
    });
    on_event(ApplyEvent::Step {
        index: 1,
        text: format!("{program} {}", args.join(" ")),
        command: true,
    });
    ctx.exec.run(program, &args, &mut |line| {
        on_event(ApplyEvent::Output {
            stderr: line.stderr,
            text: line.text.to_string(),
        });
    })
}

/// Sets one tool's version requirement in `profile`'s `packages.mise.tools` in
/// `kitout.yaml`, keeping comments and formatting everywhere else.
pub fn set_mise_requirement(
    repo: &Path,
    profile: &str,
    tool: &str,
    version: &str,
) -> Result<PinBump> {
    let version = version.trim();
    if version.is_empty() || version.chars().any(char::is_whitespace) {
        bail!("packages: invalid mise version {version:?}");
    }
    let path = repo.join(CONFIG_FILE);
    let text =
        fs::read_to_string(&path).with_context(|| format!("config: read {}", path.display()))?;
    let config =
        Config::parse(&text).with_context(|| format!("config: parse {}", path.display()))?;
    let from = config
        .profiles
        .get(profile)
        .ok_or_else(|| anyhow!("packages: profile {profile:?} is not defined"))?
        .packages
        .mise
        .as_ref()
        .ok_or_else(|| anyhow!("packages: profile {profile:?} declares no mise tools"))?
        .requirement(tool)?;

    let doc: yaml_edit::YamlFile = text
        .parse()
        .map_err(|e| anyhow!("config: parse {}: {e}", path.display()))?;
    let profile_map = doc
        .document()
        .and_then(|d| d.as_mapping())
        .and_then(|root| root.get_mapping("profiles"))
        .and_then(|profiles| profiles.get_mapping(profile))
        .ok_or_else(|| {
            anyhow!(
                "config: {} has no profiles.{profile} mapping",
                path.display()
            )
        })?;
    let tools = profile_map
        .get_mapping("packages")
        .and_then(|packages| packages.get_mapping("mise"))
        .and_then(|mise| mise.get_mapping("tools"))
        .ok_or_else(|| {
            anyhow!(
                "config: {profile:?} has no packages.mise.tools mapping in {}",
                path.display()
            )
        })?;
    let value = yaml_edit::YamlValue::scalar(version);
    match tools.get_mapping(tool) {
        Some(entry) => entry.set("version", value),
        None if tools.get(tool).is_some() => tools.set(tool, value),
        None => bail!("packages: profile {profile:?} does not declare mise tool {tool:?}"),
    }
    let updated = doc.to_string();
    let parsed = Config::parse(&updated).context("config: edited kitout.yaml does not parse")?;
    let now = parsed
        .profiles
        .get(profile)
        .and_then(|p| p.packages.mise.as_ref())
        .ok_or_else(|| anyhow!("config: edited kitout.yaml lost profile {profile:?}"))?
        .requirement(tool)?;
    if now != version {
        bail!("config: edited kitout.yaml set {tool} to {now:?}, expected {version:?}");
    }
    let tmp = path.with_extension("yaml.kitout-tmp");
    fs::write(&tmp, updated).with_context(|| format!("config: write {}", tmp.display()))?;
    fs::rename(&tmp, &path).with_context(|| format!("config: write {}", path.display()))?;
    Ok(PinBump {
        tool: tool.to_string(),
        profile: profile.to_string(),
        from,
        to: version.to_string(),
    })
}

fn command_name(it: &PackageItem) -> String {
    match it.kind {
        PackageKind::Mise => format!("{}@{}", it.name, it.version.as_deref().unwrap_or("latest")),
        _ => it.name.clone(),
    }
}

/// What the user sees this backend called.
fn stage_label(backend: Option<PackageBackend>) -> &'static str {
    match backend {
        Some(PackageBackend::Brew) => "Homebrew",
        Some(PackageBackend::Mas) => "Mac App Store",
        Some(PackageBackend::Mise) => "mise",
        None => "Packages",
    }
}

/// Applies package changes, or only those of `backend` when one is given.
/// Recomputes the plan, like every apply.
pub fn apply(
    desired: &Desired,
    ctx: &SystemContext,
    backend: Option<PackageBackend>,
    on_event: &mut dyn FnMut(ApplyEvent),
) -> Result<Vec<ApplyResult>> {
    let mut items = plan_with(desired, ctx, false)?;
    if let Some(kinds) = backend.map(PackageBackend::kinds) {
        items.retain(|i| kinds.contains(&i.kind));
    }
    let mut results = Vec::new();

    let group = |kind: PackageKind, action: Action| -> Vec<(&PackageItem, String)> {
        items
            .iter()
            .filter(|i| i.kind == kind && i.action == action)
            .map(|i| (i, command_name(i)))
            .collect()
    };

    let batches: [(PackageKind, Action, &str, &[&str]); 10] = [
        // Prune before installing: the same tool can be listed under a
        // different name than it was installed with, and uninstalling after
        // the install would remove what was just put in place.
        (PackageKind::Mise, Action::Remove, "mise", &["uninstall"]),
        (PackageKind::Tap, Action::Create, "brew", &["tap"]),
        (PackageKind::Formula, Action::Create, "brew", &["install"]),
        (
            PackageKind::Cask,
            Action::Create,
            "brew",
            &["install", "--cask"],
        ),
        (PackageKind::Mas, Action::Create, "mas", &["install"]),
        (PackageKind::Mise, Action::Create, "mise", &["install"]),
        (PackageKind::Mise, Action::Update, "mise", &["install"]),
        (PackageKind::Formula, Action::Remove, "brew", &["uninstall"]),
        (
            PackageKind::Cask,
            Action::Remove,
            "brew",
            &["uninstall", "--cask"],
        ),
        (PackageKind::Mas, Action::Remove, "mas", &["uninstall"]),
    ];
    let mut done: BTreeSet<String> = BTreeSet::new();
    let total = batches
        .iter()
        .filter(|(kind, action, ..)| items.iter().any(|i| i.kind == *kind && i.action == *action))
        .count();
    on_event(ApplyEvent::Stage {
        label: stage_label(backend).to_string(),
        total,
    });
    let mut index = 0;
    for (kind, action, program, prefix) in batches {
        let group = group(kind, action);
        if group.is_empty() {
            continue;
        }
        let names: Vec<&str> = group.iter().map(|(_, name)| name.as_str()).collect();
        let mut args = prefix.to_vec();
        args.extend(names);
        index += 1;
        on_event(ApplyEvent::Step {
            index,
            text: format!("{program} {}", args.join(" ")),
            command: true,
        });
        let outcome = ctx.exec.run(program, &args, &mut |line| {
            on_event(ApplyEvent::Output {
                stderr: line.stderr,
                text: line.text.to_string(),
            });
        });
        for (it, _) in group {
            done.insert(it.id.clone());
            match &outcome {
                Ok(()) => results.push(ApplyResult {
                    id: it.id.clone(),
                    target: it.name.clone(),
                    outcome: Outcome::Applied,
                    message: None,
                }),
                Err(e) => results.push(failed(it, e)),
            }
        }
    }

    for it in &items {
        if done.contains(&it.id) {
            continue;
        }
        results.push(ApplyResult {
            id: it.id.clone(),
            target: it.name.clone(),
            outcome: match it.action {
                Action::Ok => Outcome::Unchanged,
                _ => Outcome::Skipped,
            },
            message: it.reason.clone(),
        });
    }
    Ok(results)
}

fn failed(it: &PackageItem, e: &anyhow::Error) -> ApplyResult {
    ApplyResult {
        id: it.id.clone(),
        target: it.name.clone(),
        outcome: Outcome::Failed,
        message: Some(format!("{e:#}")),
    }
}

#[cfg(test)]
mod tests;
