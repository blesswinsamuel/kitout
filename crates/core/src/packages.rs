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

/// Renders `packages.mise` as a mise `config.toml`.
pub fn mise_toml(mise: &Mise) -> Result<String> {
    let mut sections = Vec::new();
    for (name, map) in [
        ("tools", &mise.tools),
        ("settings", &mise.settings),
        ("env", &mise.env),
    ] {
        if map.is_empty() {
            continue;
        }
        let mut section = format!("[{name}]\n");
        for (key, value) in map {
            if name == "tools" {
                // Validates the requirement, not just the transcription.
                mise.requirement(key)?;
            }
            // `[env]` keys like `_.path` are mise directives; quoting one
            // would turn it into a literal (invalid) variable name.
            let key = if name == "env" {
                toml_env_key(key)
            } else {
                toml_key(key)
            };
            section.push_str(&format!("{key} = {}\n", toml_value(value)?));
        }
        sections.push(section);
    }
    Ok(sections.join("\n"))
}

fn toml_key(key: &str) -> String {
    if is_bare_key(key) {
        key.to_string()
    } else {
        toml_string(key)
    }
}

/// A dotted key (`_.path`, `_.python.venv`) is a table path in TOML, so each
/// segment has to be bare to render without quotes.
fn toml_env_key(key: &str) -> String {
    let dotted = key.split('.').count() > 1 && key.split('.').all(is_bare_key);
    if dotted {
        key.to_string()
    } else {
        toml_key(key)
    }
}

fn is_bare_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn toml_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn toml_value(value: &serde_yaml_ng::Value) -> Result<String> {
    use serde_yaml_ng::Value;
    Ok(match value {
        Value::Null => bail!("packages: null is not a valid mise value"),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => toml_string(s),
        Value::Sequence(items) => {
            let items: Result<Vec<_>> = items.iter().map(toml_value).collect();
            format!("[{}]", items?.join(", "))
        }
        Value::Mapping(map) => {
            let mut parts = Vec::new();
            for (k, v) in map {
                let k = k
                    .as_str()
                    .ok_or_else(|| anyhow!("packages: mise table keys must be strings"))?;
                parts.push(format!("{} = {}", toml_key(k), toml_value(v)?));
            }
            format!("{{ {} }}", parts.join(", "))
        }
        Value::Tagged(tagged) => toml_value(&tagged.value)?,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackageKind {
    Tap,
    Formula,
    Cask,
    Mas,
    Mise,
}

/// The tool that installs a group of kinds; the app groups its tabs this way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Upgrade {
    /// Run a backend command that upgrades the item in place.
    Run { command: String },
    /// Move the tool's pin in `kitout.yaml` to this version; install it with
    /// the next apply.
    Pin { version: String },
}

/// What a pin bump changed in `kitout.yaml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PinBump {
    pub tool: String,
    pub profile: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize)]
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

fn item(kind: PackageKind, name: &str, profile: Option<&str>) -> PackageItem {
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

struct BrewActual {
    taps: BTreeSet<String>,
    formulae: BTreeSet<String>,
    casks: BTreeSet<String>,
}

fn lines(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

fn brew_actual(ctx: &SystemContext) -> Result<BrewActual> {
    Ok(BrewActual {
        taps: lines(&ctx.exec.output("brew", &["tap"])?),
        formulae: lines(&ctx.exec.output("brew", &["list", "--formula"])?),
        casks: lines(&ctx.exec.output("brew", &["list", "--cask"])?),
    })
}

/// Formulae kitout runs itself; removing them would break the next run.
const NEVER_PRUNE: &[&str] = &["mise", "mas", "dockutil", "utiluti", "op", "git"];

/// Formulae prune may remove: installed on request, minus anything another
/// installed formula depends on (brew refuses to uninstall those).
fn brew_removable(ctx: &SystemContext) -> Result<BTreeSet<String>> {
    let requested = lines(
        &ctx.exec
            .output("brew", &["list", "--installed-on-request"])?,
    );
    let leaves = lines(&ctx.exec.output("brew", &["leaves"])?);
    Ok(requested.intersection(&leaves).cloned().collect())
}

/// An installed App Store app, keyed by its numeric id.
#[derive(Debug, Clone)]
struct MasApp {
    name: String,
    version: Option<String>,
}

/// `mas list` prints one `497799835 Xcode (15.0)` per line.
fn parse_mas_line(line: &str) -> Option<(String, MasApp)> {
    let (id, rest) = line.trim().split_once(char::is_whitespace)?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let (name, version) = match rest
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
    {
        Some((name, version)) => (name, Some(version.to_string())),
        None => (rest, None),
    };
    Some((
        id.to_string(),
        MasApp {
            name: name.to_string(),
            version,
        },
    ))
}

fn mas_actual(ctx: &SystemContext) -> Result<BTreeMap<String, MasApp>> {
    let out = ctx.exec.output("mas", &["list"])?;
    Ok(out.lines().filter_map(parse_mas_line).collect())
}

/// `mas outdated --json` prints one JSON object per outdated app, with its id
/// and the version available in the store. Older `mas` builds lack the flag;
/// failures leave the info unknown rather than failing the plan.
fn mas_outdated(ctx: &SystemContext) -> BTreeMap<String, String> {
    let Ok(out) = ctx.exec.output("mas", &["outdated", "--json"]) else {
        return BTreeMap::new();
    };
    let mut map = BTreeMap::new();
    for line in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let Ok(entry) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let id = match entry.get("adamID") {
            Some(serde_json::Value::String(s)) => Some(s.clone()),
            Some(serde_json::Value::Number(n)) => Some(n.to_string()),
            _ => None,
        };
        let latest = entry.get("newVersion").and_then(|v| v.as_str());
        if let (Some(id), Some(latest)) = (id, latest) {
            map.insert(id, latest.to_string());
        }
    }
    map
}

/// App Store items are ids; add the app's name and installed version.
fn label_mas(it: &mut PackageItem, apps: Option<&BTreeMap<String, MasApp>>) {
    if it.kind != PackageKind::Mas {
        return;
    }
    if let Some(app) = apps.and_then(|apps| apps.get(&it.name)) {
        it.display_name = Some(app.name.clone());
        it.version = app.version.clone();
    }
}

/// Tool → installed versions, from the global mise config only.
fn mise_actual(ctx: &SystemContext) -> Result<BTreeMap<String, Vec<String>>> {
    let out = ctx
        .exec
        .output("mise", &["ls", "--json", "--installed", "--global"])?;
    let json: serde_json::Value =
        serde_json::from_str(&out).map_err(|e| anyhow!("packages: parse mise ls: {e}"))?;
    let mut out = BTreeMap::new();
    let Some(map) = json.as_object() else {
        return Ok(out);
    };
    for (tool, entries) in map {
        let mut versions = Vec::new();
        for entry in entries.as_array().into_iter().flatten() {
            let installed = entry.get("installed").and_then(|v| v.as_bool()) == Some(true);
            if let (true, Some(version)) =
                (installed, entry.get("version").and_then(|v| v.as_str()))
            {
                versions.push(version.to_string());
            }
        }
        if !versions.is_empty() {
            out.insert(tool.clone(), versions);
        }
    }
    Ok(out)
}

/// A newer version upstream: the installed versions and what is available.
#[derive(Debug, Clone)]
struct Outdated {
    installed: Option<String>,
    latest: String,
}

/// `brew outdated --json=v2`, keyed by formula/cask name. Failures (for
/// example no network) leave the outdated info unknown rather than failing
/// the plan.
fn brew_outdated(ctx: &SystemContext) -> BTreeMap<String, Outdated> {
    let Ok(out) = ctx.exec.output("brew", &["outdated", "--json=v2"]) else {
        return BTreeMap::new();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&out) else {
        return BTreeMap::new();
    };
    let mut map = BTreeMap::new();
    for key in ["formulae", "casks"] {
        for entry in json[key].as_array().into_iter().flatten() {
            let Some(name) = entry.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            let Some(latest) = entry.get("current_version").and_then(|v| v.as_str()) else {
                continue;
            };
            let installed: Vec<&str> = entry
                .get("installed_versions")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
                .collect();
            map.insert(
                name.to_string(),
                Outdated {
                    installed: (!installed.is_empty()).then(|| installed.join(", ")),
                    latest: latest.to_string(),
                },
            );
        }
    }
    map
}

/// `mise outdated --json --bump`: tool → newest version available upstream.
fn mise_outdated(ctx: &SystemContext) -> BTreeMap<String, String> {
    let Ok(out) = ctx.exec.output("mise", &["outdated", "--json", "--bump"]) else {
        return BTreeMap::new();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&out) else {
        return BTreeMap::new();
    };
    let mut map = BTreeMap::new();
    for (tool, entry) in json.as_object().into_iter().flatten() {
        let current = entry.get("current").and_then(|v| v.as_str());
        let latest = entry.get("latest").and_then(|v| v.as_str());
        if let (Some(current), Some(latest)) = (current, latest)
            && current != latest
        {
            map.insert(tool.clone(), latest.to_string());
        }
    }
    map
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

/// The installed version that satisfies `requirement`, if any.
fn satisfy(requirement: &str, versions: Option<&Vec<String>>) -> Option<String> {
    let versions = versions?;
    if requirement == "latest" {
        return versions.first().cloned();
    }
    versions
        .iter()
        .find(|v| v.as_str() == requirement || v.starts_with(&format!("{requirement}.")))
        .cloned()
}

/// Whether `requirement` admits `version` without being edited: aliases like
/// `latest` do, and so do pins that equal it or name a prefix (`20` admits
/// `20.11.1`). A version outside the pin's range needs a repo edit.
fn allows(requirement: &str, version: &str) -> bool {
    if !requirement.starts_with(|c: char| c.is_ascii_digit()) {
        return true;
    }
    version == requirement || version.starts_with(&format!("{requirement}."))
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
mod tests {
    use super::*;
    use crate::runner::SystemContext;
    use crate::runner::fake::Fake;
    use std::path::Path;

    fn ctx<'a>(fake: &'a Fake) -> SystemContext<'a> {
        SystemContext {
            home: Path::new("/home/u"),
            exec: fake,
        }
    }

    fn packages(yaml: &str) -> Packages {
        let p: Packages = serde_yaml_ng::from_str(yaml).unwrap();
        p
    }

    #[test]
    fn merge_unions_lists_and_layers_mise() {
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages("brew: { formulae: [jq, jq, rg], casks: [zen] }"),
            "base",
        );
        merge(
            &mut desired,
            &packages("brew: { formulae: [rg, fd] }\nmise: { tools: { bun: latest } }"),
            "work",
        );
        merge(
            &mut desired,
            &packages("mise: { tools: { node: '20' } }"),
            "extra",
        );
        let names: Vec<_> = desired
            .brew
            .formulae
            .iter()
            .map(|n| n.name.as_str())
            .collect();
        assert_eq!(names, ["jq", "rg", "fd"]);
        assert_eq!(desired.brew.formulae[0].profile, "base");
        assert_eq!(desired.brew.casks.len(), 1);
        let mise = desired.mise.unwrap();
        assert_eq!(mise.profile, "extra");
        assert_eq!(mise.tool_profiles["bun"], "work");
        assert_eq!(mise.tool_profiles["node"], "extra");
    }

    #[test]
    fn mise_toml_quotes_keys_and_keeps_inline_tables() {
        let mise: Mise = serde_yaml_ng::from_str(
            "tools:\n  bun: latest\n  \"github:x/y\": latest\n  opencode: { version: latest, allow_builds: [\"@opencode/cli\"] }\nsettings:\n  use_versions_host: true\nenv:\n  \"_.path\": [\"$HOME/go/bin\"]\n  GOBIN: $HOME/go/bin\n",
        )
        .unwrap();
        let text = mise_toml(&mise).unwrap();
        assert_eq!(
            text,
            "[tools]\n\
             bun = \"latest\"\n\
             \"github:x/y\" = \"latest\"\n\
             opencode = { version = \"latest\", allow_builds = [\"@opencode/cli\"] }\n\
             \n[settings]\nuse_versions_host = true\n\
             \n[env]\nGOBIN = \"$HOME/go/bin\"\n_.path = [\"$HOME/go/bin\"]\n"
        );
    }

    #[test]
    fn plan_reports_missing_present_and_blocked() {
        let fake = Fake::new(
            &["brew", "mas", "mise"],
            &[
                ("brew tap", "homebrew/services\n"),
                ("brew list --formula", "jq\n"),
                ("brew list --cask", ""),
                ("mas list", "497799835 Xcode (15.0)\n"),
                (
                    "mise ls --json --installed --global",
                    r#"{"bun":[{"version":"1.1.0","installed":true}],"rust":[{"version":"1.80.0","installed":true}]}"#,
                ),
            ],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages(
                "brew: { taps: [homebrew/cask], formulae: [jq, rg], casks: [zen], mas: [497799835, 12345] }\n\
                 mise: { tools: { bun: latest, rust: '1.83' } }",
            ),
            "p",
        );
        let items = plan(&desired, &ctx(&fake)).unwrap();
        let action = |id: &str| items.iter().find(|i| i.id == id).unwrap().action;
        assert_eq!(action("tap:homebrew/cask"), Action::Create);
        assert_eq!(action("formula:jq"), Action::Ok);
        assert_eq!(action("formula:rg"), Action::Create);
        assert_eq!(action("cask:zen"), Action::Create);
        assert_eq!(action("mas:497799835"), Action::Ok);
        assert_eq!(action("mas:12345"), Action::Create);
        assert_eq!(action("mise:bun"), Action::Ok);
        assert_eq!(action("mise:rust"), Action::Update);
    }

    #[test]
    fn missing_binaries_block_instead_of_failing() {
        let fake = Fake::new(&[], &[]);
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages("brew: { formulae: [jq] }\nmise: { tools: { bun: latest } }"),
            "p",
        );
        let items = plan(&desired, &ctx(&fake)).unwrap();
        assert!(
            items.iter().all(|i| i.action == Action::Blocked),
            "{items:?}"
        );
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn prune_removes_what_is_no_longer_listed() {
        let fake = Fake::new(
            &["brew"],
            &[
                ("brew tap", ""),
                ("brew list --formula", "jq\nrg\nfd\n"),
                ("brew list --cask", ""),
                ("brew list --installed-on-request", "jq\nrg\nfd\n"),
                ("brew leaves", "jq\nrg\nfd\n"),
            ],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages("prune: true\nbrew: { formulae: [jq] }"),
            "p",
        );
        let items = plan(&desired, &ctx(&fake)).unwrap();
        let removed: Vec<_> = items
            .iter()
            .filter(|i| i.action == Action::Remove)
            .map(|i| i.name.as_str())
            .collect();
        assert_eq!(removed, ["fd", "rg"]);
    }

    #[test]
    fn prune_skips_dependencies_and_required_tools() {
        let fake = Fake::new(
            &["brew"],
            &[
                ("brew tap", ""),
                // `fd` and `libpng` are installed but as dependencies.
                ("brew list --formula", "jq\nrg\nfd\nlibpng\nmise\n"),
                ("brew list --cask", ""),
                ("brew list --installed-on-request", "jq\nrg\nfd\nmise\n"),
                ("brew leaves", "jq\nrg\nmise\n"),
            ],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages("prune: true\nbrew: { formulae: [jq] }"),
            "p",
        );
        let items = plan(&desired, &ctx(&fake)).unwrap();
        let removed: Vec<_> = items
            .iter()
            .filter(|i| i.action == Action::Remove)
            .map(|i| i.name.as_str())
            .collect();
        assert_eq!(removed, ["rg"]);
    }

    #[test]
    fn mas_items_carry_app_name_and_version() {
        let fake = Fake::new(
            &["mas"],
            &[(
                "mas list",
                "497799835 Xcode (15.0)\n\
                 1320661439 Microsoft Remote Desktop (10.9.6)\n\
                 12345 NoVersion\n",
            )],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages("brew: { mas: [497799835, 1320661439, 999] }"),
            "p",
        );
        let items = plan(&desired, &ctx(&fake)).unwrap();
        let find = |id: &str| items.iter().find(|i| i.id == id).unwrap();
        assert_eq!(find("mas:497799835").display_name.as_deref(), Some("Xcode"));
        assert_eq!(find("mas:497799835").version.as_deref(), Some("15.0"));
        assert_eq!(
            find("mas:1320661439").display_name.as_deref(),
            Some("Microsoft Remote Desktop")
        );
        assert_eq!(find("mas:12345").display_name.as_deref(), Some("NoVersion"));
        assert_eq!(find("mas:12345").version, None);
        // Declared but not installed: `mas list` has no name to offer.
        assert_eq!(find("mas:999").display_name, None);
    }

    #[test]
    fn prune_uninstalls_mas_apps() {
        let fake = Fake::new(
            &["mas"],
            &[("mas list", "497799835 Xcode (15.0)\n12345 Old (1.0)\n")],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages("prune: true\nbrew: { mas: [497799835] }"),
            "p",
        );
        let items = plan(&desired, &ctx(&fake)).unwrap();
        let removed: Vec<_> = items
            .iter()
            .filter(|i| i.action == Action::Remove)
            .collect();
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].name, "12345");
        assert_eq!(removed[0].display_name.as_deref(), Some("Old"));
        assert_eq!(removed[0].version.as_deref(), Some("1.0"));

        let report = apply(&desired, &ctx(&fake), None, &mut |_| {}).unwrap();
        assert!(
            report
                .iter()
                .any(|r| r.id == "mas:12345" && r.outcome == Outcome::Applied)
        );
        assert!(fake.calls().iter().any(|c| c == "mas uninstall 12345"));
    }

    #[test]
    fn mise_prune_runs_before_install() {
        let fake = Fake::new(
            &["mise"],
            &[(
                "mise ls --json --installed --global",
                r#"{"github:can1357/oh-my-pi":[{"version":"18.16.0","installed":true}]}"#,
            )],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages("prune: true\nmise: { tools: { oh-my-pi: latest } }"),
            "p",
        );
        apply(&desired, &ctx(&fake), None, &mut |_| {}).unwrap();
        let calls = fake.calls();
        let remove = calls
            .iter()
            .position(|c| c == "mise uninstall github:can1357/oh-my-pi@18.16.0")
            .expect("remove");
        let install = calls
            .iter()
            .position(|c| c == "mise install oh-my-pi@latest")
            .expect("install");
        assert!(remove < install, "{calls:?}");
    }

    #[test]
    fn apply_scopes_to_one_backend() {
        let fake = Fake::new(
            &["brew", "mas", "mise"],
            &[
                ("brew tap", ""),
                ("brew list --formula", ""),
                ("brew list --cask", ""),
                ("mas list", ""),
                ("mise ls --json --installed --global", "{}"),
            ],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages(
                "brew: { formulae: [jq], mas: [497799835] }\n\
                 mise: { tools: { bun: latest } }",
            ),
            "p",
        );
        let report = apply(
            &desired,
            &ctx(&fake),
            Some(PackageBackend::Mas),
            &mut |_| {},
        )
        .unwrap();
        let ids: Vec<_> = report.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["mas:497799835"]);
        assert_eq!(report[0].outcome, Outcome::Applied);
        let calls = fake.calls();
        assert!(calls.iter().any(|c| c == "mas install 497799835"));
        assert!(
            !calls
                .iter()
                .any(|c| c.starts_with("brew install") || c.starts_with("mise install")),
            "{calls:?}"
        );
    }

    #[test]
    fn apply_batches_per_kind_in_order() {
        let fake = Fake::new(
            &["brew", "mise"],
            &[
                ("brew tap", ""),
                ("brew list --formula", ""),
                ("brew list --cask", ""),
                ("mise ls --json --installed --global", "{}"),
            ],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages(
                "brew: { taps: [homebrew/services], formulae: [jq, rg], casks: [zen] }\n\
                 mise: { tools: { bun: latest } }",
            ),
            "p",
        );
        let report = apply(&desired, &ctx(&fake), None, &mut |_| {}).unwrap();
        assert_eq!(
            report
                .iter()
                .filter(|r| r.outcome == Outcome::Applied)
                .count(),
            5
        );
        let calls = fake.calls();
        let runs: Vec<_> = calls
            .iter()
            .filter(|c| {
                c.starts_with("brew tap ")
                    || c.starts_with("brew install")
                    || c.starts_with("mise install")
            })
            .cloned()
            .collect();
        assert_eq!(
            runs,
            [
                "brew tap homebrew/services",
                "brew install jq rg",
                "brew install --cask zen",
                "mise install bun@latest",
            ]
        );
    }

    #[test]
    fn brew_items_report_newer_versions() {
        let fake = Fake::new(
            &["brew"],
            &[
                ("brew tap", ""),
                ("brew list --formula", "jq\nrg\n"),
                ("brew list --cask", "zen\n"),
                (
                    "brew outdated --json=v2",
                    r#"{
                        "formulae": [{"name": "jq", "installed_versions": ["1.7"], "current_version": "1.7.1"}],
                        "casks": [{"name": "zen", "installed_versions": ["1.0"], "current_version": "1.1"}]
                    }"#,
                ),
            ],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages("brew: { formulae: [jq, rg], casks: [zen] }"),
            "p",
        );
        let items = plan(&desired, &ctx(&fake)).unwrap();
        let find = |id: &str| items.iter().find(|i| i.id == id).unwrap();
        assert_eq!(find("formula:jq").version.as_deref(), Some("1.7"));
        assert_eq!(find("formula:jq").latest.as_deref(), Some("1.7.1"));
        assert_eq!(find("formula:jq").action, Action::Ok);
        assert_eq!(find("formula:rg").latest, None);
        assert_eq!(find("cask:zen").version.as_deref(), Some("1.0"));
        assert_eq!(find("cask:zen").latest.as_deref(), Some("1.1"));
    }

    #[test]
    fn mise_items_report_newer_versions() {
        let fake = Fake::new(
            &["mise"],
            &[
                (
                    "mise ls --json --installed --global",
                    r#"{"bun":[{"version":"1.1.0","installed":true}],"air":[{"version":"1.67.4","installed":true}]}"#,
                ),
                (
                    "mise outdated --json --bump",
                    r#"{
                        "bun": {"current": "1.1.0", "latest": "1.2.0"},
                        "air": {"current": "1.67.4", "latest": "1.67.4"}
                    }"#,
                ),
            ],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages("mise: { tools: { bun: latest, air: latest } }"),
            "p",
        );
        let items = plan(&desired, &ctx(&fake)).unwrap();
        let find = |id: &str| items.iter().find(|i| i.id == id).unwrap();
        assert_eq!(find("mise:bun").version.as_deref(), Some("1.1.0"));
        assert_eq!(find("mise:bun").latest.as_deref(), Some("1.2.0"));
        assert_eq!(find("mise:air").latest, None);
    }

    #[test]
    fn apply_reports_each_step_and_its_command() {
        let fake = Fake::new(
            &["brew", "mise"],
            &[
                ("brew tap", ""),
                ("brew list --formula", ""),
                ("brew list --cask", ""),
                ("mise ls --json --installed --global", "{}"),
            ],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages("brew: { formulae: [jq, rg] }\nmise: { tools: { bun: latest } }"),
            "p",
        );
        let mut steps = Vec::new();
        let mut total = 0;
        let mut label = String::new();
        let mut commands = Vec::new();
        apply(&desired, &ctx(&fake), None, &mut |event| match event {
            ApplyEvent::Stage {
                label: stage,
                total: n,
            } => {
                label = stage;
                total = n;
            }
            ApplyEvent::Step {
                index,
                text,
                command: _,
            } => {
                steps.push(index);
                commands.push(text);
            }
            ApplyEvent::Output { .. } => {}
        })
        .unwrap();
        assert_eq!(label, "Packages");
        assert_eq!(total, 2);
        assert_eq!(steps, [1, 2]);
        assert_eq!(commands, ["brew install jq rg", "mise install bun@latest"]);
    }

    #[test]
    fn mas_items_report_newer_versions_with_upgrade_command() {
        let fake = Fake::new(
            &["mas"],
            &[
                (
                    "mas list",
                    "497799835 Xcode (15.0)\n1320661439 Microsoft Remote Desktop (10.9.6)\n",
                ),
                (
                    "mas outdated --json",
                    "{\"adamID\":497799835,\"name\":\"Xcode\",\"version\":\"15.0\",\"newVersion\":\"15.4\"}\n\
                     {\"adamID\":\"1320661439\",\"name\":\"Microsoft Remote Desktop\",\"version\":\"10.9.6\",\"newVersion\":\"10.9.7\"}\n",
                ),
            ],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages("brew: { mas: [497799835, 1320661439, 999] }"),
            "p",
        );
        let items = plan(&desired, &ctx(&fake)).unwrap();
        let find = |id: &str| items.iter().find(|i| i.id == id).unwrap();
        assert_eq!(find("mas:497799835").latest.as_deref(), Some("15.4"));
        assert_eq!(
            find("mas:497799835").upgrade,
            Some(Upgrade::Run {
                command: "mas upgrade 497799835".into()
            })
        );
        assert_eq!(find("mas:1320661439").latest.as_deref(), Some("10.9.7"));
        assert_eq!(find("mas:999").latest, None);
        assert_eq!(find("mas:999").upgrade, None);
    }

    #[test]
    fn upgrade_hints_follow_the_backend_and_mise_pin() {
        let fake = Fake::new(
            &["brew", "mise"],
            &[
                ("brew tap", ""),
                ("brew list --formula", "jq\nrg\n"),
                ("brew list --cask", "zen\n"),
                (
                    "brew outdated --json=v2",
                    r#"{
                        "formulae": [{"name": "jq", "installed_versions": ["1.7"], "current_version": "1.7.1"}],
                        "casks": [{"name": "zen", "installed_versions": ["1.0"], "current_version": "1.1"}]
                    }"#,
                ),
                (
                    "mise ls --json --installed --global",
                    r#"{
                        "bun": [{"version": "1.1.0", "installed": true}],
                        "node": [{"version": "20.1.0", "installed": true}],
                        "go": [{"version": "1.22.1", "installed": true}]
                    }"#,
                ),
                (
                    "mise outdated --json --bump",
                    r#"{
                        "bun": {"current": "1.1.0", "latest": "1.2.0"},
                        "node": {"current": "20.1.0", "latest": "24.1.0"},
                        "go": {"current": "1.22.1", "latest": "1.22.9"}
                    }"#,
                ),
            ],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages(
                "brew: { formulae: [jq, rg], casks: [zen] }\n\
                 mise: { tools: { bun: latest, node: '20', go: '1.22' } }",
            ),
            "p",
        );
        let items = plan(&desired, &ctx(&fake)).unwrap();
        let find = |id: &str| items.iter().find(|i| i.id == id).unwrap();
        assert_eq!(
            find("formula:jq").upgrade,
            Some(Upgrade::Run {
                command: "brew upgrade jq".into()
            })
        );
        assert_eq!(find("formula:rg").upgrade, None);
        assert_eq!(
            find("cask:zen").upgrade,
            Some(Upgrade::Run {
                command: "brew upgrade --cask zen".into()
            })
        );
        assert_eq!(
            find("mise:bun").upgrade,
            Some(Upgrade::Run {
                command: "mise upgrade bun".into()
            })
        );
        assert_eq!(
            find("mise:go").upgrade,
            Some(Upgrade::Run {
                command: "mise upgrade go".into()
            })
        );
        assert_eq!(
            find("mise:node").upgrade,
            Some(Upgrade::Pin {
                version: "24.1.0".into()
            })
        );
        assert_eq!(
            serde_json::to_value(find("mise:node").upgrade.as_ref().unwrap()).unwrap(),
            serde_json::json!({ "kind": "pin", "version": "24.1.0" })
        );
        assert_eq!(
            serde_json::to_value(find("formula:jq").upgrade.as_ref().unwrap()).unwrap(),
            serde_json::json!({ "kind": "run", "command": "brew upgrade jq" })
        );
    }

    #[test]
    fn upgrade_runs_the_backends_own_command() {
        let fake = Fake::new(&["brew", "mas", "mise"], &[]).with_lines(
            "brew",
            &["upgrade", "jq"],
            &["upgraded"],
        );
        let mut events = Vec::new();
        packages_upgrade(&fake, PackageKind::Formula, "jq", &mut events);
        packages_upgrade(&fake, PackageKind::Cask, "zen", &mut events);
        packages_upgrade(&fake, PackageKind::Mas, "497799835", &mut events);
        packages_upgrade(&fake, PackageKind::Mise, "node", &mut events);
        assert_eq!(
            fake.calls(),
            [
                "brew upgrade jq",
                "brew upgrade --cask zen",
                "mas upgrade 497799835",
                "mise upgrade node"
            ]
        );
        assert!(matches!(
            &events[0],
            ApplyEvent::Stage { label, total: 1 } if label == "Homebrew"
        ));
        assert!(matches!(
            &events[1],
            ApplyEvent::Step { index: 1, text, command: true } if text == "brew upgrade jq"
        ));
        assert!(matches!(
            &events[2],
            ApplyEvent::Output { stderr: false, text } if text == "upgraded"
        ));

        let fake = Fake::new(&[], &[]);
        let err = upgrade(PackageKind::Formula, "jq", &ctx(&fake), &mut |_| {}).unwrap_err();
        assert!(format!("{err:#}").contains("not on PATH"));
        assert!(upgrade(PackageKind::Tap, "homebrew/cask", &ctx(&fake), &mut |_| {}).is_err());
    }

    fn packages_upgrade(fake: &Fake, kind: PackageKind, name: &str, events: &mut Vec<ApplyEvent>) {
        upgrade(kind, name, &ctx(fake), &mut |e| events.push(e)).unwrap();
    }

    #[test]
    fn set_mise_requirement_keeps_comments_and_other_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let text = "# top\n\
                    version: 1\n\
                    hosts: { h: { profiles: [base, work] } }\n\
                    profiles:\n\
                    \x20 base:\n\
                    \x20   packages:\n\
                    \x20     mise:\n\
                    \x20       # tools comment\n\
                    \x20       tools:\n\
                    \x20         bun: latest # keep me\n\
                    \x20         opencode: { version: latest, allow_builds: [\"@opencode/cli\"] }\n\
                    \x20 work:\n\
                    \x20   packages:\n\
                    \x20     mise:\n\
                    \x20       tools:\n\
                    \x20         node: \"20\"\n";
        fs::write(tmp.path().join(CONFIG_FILE), text).unwrap();

        let bump = set_mise_requirement(tmp.path(), "work", "node", "24.1.0").unwrap();
        assert_eq!(
            bump,
            PinBump {
                tool: "node".into(),
                profile: "work".into(),
                from: "20".into(),
                to: "24.1.0".into(),
            }
        );
        let saved = fs::read_to_string(tmp.path().join(CONFIG_FILE)).unwrap();
        assert!(saved.contains("# top"), "{saved}");
        assert!(saved.contains("# tools comment"), "{saved}");
        assert!(saved.contains("# keep me"), "{saved}");
        let config = Config::load(tmp.path()).unwrap();
        assert_eq!(
            config.profiles["work"]
                .packages
                .mise
                .as_ref()
                .unwrap()
                .requirement("node")
                .unwrap(),
            "24.1.0"
        );

        set_mise_requirement(tmp.path(), "base", "opencode", "1.2.3").unwrap();
        let saved = fs::read_to_string(tmp.path().join(CONFIG_FILE)).unwrap();
        assert!(saved.contains("allow_builds"), "{saved}");
        assert!(saved.contains("bun: latest"), "{saved}");
        let config = Config::load(tmp.path()).unwrap();
        let tools = &config.profiles["base"]
            .packages
            .mise
            .as_ref()
            .unwrap()
            .tools;
        assert_eq!(
            config.profiles["base"]
                .packages
                .mise
                .as_ref()
                .unwrap()
                .requirement("opencode")
                .unwrap(),
            "1.2.3"
        );
        assert_eq!(
            tools["opencode"]["allow_builds"][0].as_str(),
            Some("@opencode/cli")
        );

        assert!(set_mise_requirement(tmp.path(), "work", "python", "3.12").is_err());
        assert!(set_mise_requirement(tmp.path(), "work", "node", " ").is_err());
        assert!(set_mise_requirement(tmp.path(), "work", "node", "1 2").is_err());
        // Failed edits leave the file as it was.
        assert_eq!(
            fs::read_to_string(tmp.path().join(CONFIG_FILE)).unwrap(),
            saved
        );
    }
}
