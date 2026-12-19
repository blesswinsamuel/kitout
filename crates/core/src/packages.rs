//! Packages: Homebrew (taps, formulae, casks, mas) and mise tools.
//!
//! There is no loadout-owned state here: the plan is the desired config
//! compared against the live system (`brew list`, `mise ls`, `mas list`).
//!
//! Prune only considers what the user asked for: `brew list
//! --installed-on-request` minus anything another formula still depends on
//! (`brew leaves`), so dependencies and loadout's own tools are never
//! removed.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, anyhow, bail};
use serde::Serialize;

use crate::config::{Mise, Packages};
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
pub struct MiseDesired {
    /// The profile that last declared mise.
    pub profile: String,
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
            config: Mise::default(),
        });
        target.profile = profile.to_string();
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
            section.push_str(&format!("{} = {}\n", toml_key(key), toml_value(value)?));
        }
        sections.push(section);
    }
    Ok(sections.join("\n"))
}

fn toml_key(key: &str) -> String {
    let bare = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if bare {
        key.to_string()
    } else {
        toml_string(key)
    }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PackageKind {
    Tap,
    Formula,
    Cask,
    Mas,
    Mise,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageItem {
    pub id: String,
    pub kind: PackageKind,
    pub name: String,
    /// The requested (mise) or installed version.
    pub version: Option<String>,
    pub profile: Option<String>,
    pub action: Action,
    pub reason: Option<String>,
}

fn item(kind: PackageKind, name: &str, profile: Option<&str>) -> PackageItem {
    PackageItem {
        id: format!("{}:{}", kind_name(kind), name),
        kind,
        name: name.to_string(),
        version: None,
        profile: profile.map(str::to_string),
        action: Action::Ok,
        reason: None,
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

/// Formulae loadout runs itself; removing them would break the next run.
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

fn mas_actual(ctx: &SystemContext) -> Result<BTreeSet<String>> {
    let out = ctx.exec.output("mas", &["list"])?;
    Ok(out
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_string)
        .collect())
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

/// Short name → every name that refers to the same tool, from `mise
/// registry`. Lets `oh-my-pi` and `github:can1357/oh-my-pi` compare equal.
fn mise_aliases(ctx: &SystemContext) -> Result<BTreeMap<String, BTreeSet<String>>> {
    let out = ctx.exec.output("mise", &["registry"])?;
    let mut aliases: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in out.lines() {
        let mut fields = line.split_whitespace();
        let Some(short) = fields.next() else {
            continue;
        };
        let mut group: BTreeSet<String> = fields.map(str::to_string).collect();
        if group.is_empty() {
            continue;
        }
        group.insert(short.to_string());
        for name in &group {
            aliases
                .entry(name.clone())
                .or_default()
                .extend(group.iter().cloned());
        }
    }
    Ok(aliases)
}

/// One name for a tool, so aliases of the same tool land on the same key.
fn tool_key(aliases: &BTreeMap<String, BTreeSet<String>>, name: &str) -> String {
    aliases
        .get(name)
        .and_then(|group| group.first())
        .cloned()
        .unwrap_or_else(|| name.to_string())
}

pub fn plan(desired: &Desired, ctx: &SystemContext) -> Result<Vec<PackageItem>> {
    let mut items = Vec::new();
    let brew_wanted = !desired.brew.taps.is_empty()
        || !desired.brew.formulae.is_empty()
        || !desired.brew.casks.is_empty();
    let mas_wanted = !desired.brew.mas.is_empty();

    let brew = match (brew_wanted, ctx.exec.available("brew")) {
        (true, true) => Some(brew_actual(ctx)?),
        _ => None,
    };
    let mas = match (mas_wanted, ctx.exec.available("mas")) {
        (true, true) => Some(mas_actual(ctx)?),
        _ => None,
    };
    let removable = match (desired.prune, &brew) {
        (true, Some(_)) => Some(brew_removable(ctx)?),
        _ => None,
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
        let aliases = mise_aliases(ctx)?;
        let installed_versions = |name: &str| {
            let key = tool_key(&aliases, name);
            installed
                .iter()
                .find(|(tool, _)| tool_key(&aliases, tool) == key)
                .map(|(_, versions)| versions)
        };
        for tool in mise.config.tools.keys() {
            let requirement = mise.config.requirement(tool)?;
            let versions = installed_versions(tool);
            let mut it = item(PackageKind::Mise, tool, Some(&mise.profile));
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
            items.push(it);
        }
        if desired.prune {
            let wanted: BTreeSet<String> = mise
                .config
                .tools
                .keys()
                .map(|tool| tool_key(&aliases, tool))
                .collect();
            for (tool, versions) in &installed {
                // Never uninstall the running tool, whatever its backend.
                if wanted.contains(&tool_key(&aliases, tool))
                    || tool.rsplit([':', '/']).next() == Some("loadout")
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

fn command_name(it: &PackageItem) -> String {
    match it.kind {
        PackageKind::Mise => format!("{}@{}", it.name, it.version.as_deref().unwrap_or("latest")),
        _ => it.name.clone(),
    }
}

pub fn apply(desired: &Desired, ctx: &SystemContext) -> Result<Vec<ApplyResult>> {
    let items = plan(desired, ctx)?;
    let mut results = Vec::new();

    let group = |kind: PackageKind, action: Action| -> Vec<(&PackageItem, String)> {
        items
            .iter()
            .filter(|i| i.kind == kind && i.action == action)
            .map(|i| (i, command_name(i)))
            .collect()
    };

    let batches: [(PackageKind, Action, &str, &[&str]); 9] = [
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
    for (kind, action, program, prefix) in batches {
        let group = group(kind, action);
        if group.is_empty() {
            continue;
        }
        let names: Vec<&str> = group.iter().map(|(_, name)| name.as_str()).collect();
        let mut args = prefix.to_vec();
        args.extend(names);
        let outcome = ctx.exec.run(program, &args);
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
    let mise_removes = group(PackageKind::Mise, Action::Remove);
    if !mise_removes.is_empty() {
        let names: Vec<&str> = mise_removes.iter().map(|(_, name)| name.as_str()).collect();
        let mut args = vec!["uninstall"];
        args.extend(names);
        let outcome = ctx.exec.run("mise", &args);
        for (it, _) in mise_removes {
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
        let names: Vec<_> = desired
            .brew
            .formulae
            .iter()
            .map(|n| n.name.as_str())
            .collect();
        assert_eq!(names, ["jq", "rg", "fd"]);
        assert_eq!(desired.brew.formulae[0].profile, "base");
        assert_eq!(desired.brew.casks.len(), 1);
        assert_eq!(desired.mise.unwrap().profile, "work");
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
             \n[env]\nGOBIN = \"$HOME/go/bin\"\n\"_.path\" = [\"$HOME/go/bin\"]\n"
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
                ("mise registry", ""),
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
    fn mise_aliases_are_one_tool() {
        let fake = Fake::new(
            &["mise"],
            &[
                (
                    "mise registry",
                    "oh-my-pi github:can1357/oh-my-pi\nnode core:node\n",
                ),
                (
                    "mise ls --json --installed --global",
                    r#"{"github:can1357/oh-my-pi":[{"version":"18.16.0","installed":true}],
                        "node":[{"version":"26.0.0","installed":true}]}"#,
                ),
            ],
        );
        let mut desired = Desired::default();
        merge(
            &mut desired,
            &packages("prune: true\nmise: { tools: { oh-my-pi: latest, node: latest } }"),
            "p",
        );
        let items = plan(&desired, &ctx(&fake)).unwrap();
        assert!(items.iter().all(|i| i.action == Action::Ok), "{items:?}");
        assert_eq!(
            items
                .iter()
                .find(|i| i.id == "mise:oh-my-pi")
                .unwrap()
                .version
                .as_deref(),
            Some("18.16.0")
        );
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
            .map(|i| i.name.as_str())
            .collect();
        assert_eq!(removed, ["12345"]);

        let report = apply(&desired, &ctx(&fake)).unwrap();
        assert!(
            report
                .iter()
                .any(|r| r.id == "mas:12345" && r.outcome == Outcome::Applied)
        );
        assert!(fake.calls().iter().any(|c| c == "mas uninstall 12345"));
    }

    #[test]
    fn apply_batches_per_kind_in_order() {
        let fake = Fake::new(
            &["brew", "mise"],
            &[
                ("brew tap", ""),
                ("brew list --formula", ""),
                ("brew list --cask", ""),
                ("mise registry", ""),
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
        let report = apply(&desired, &ctx(&fake)).unwrap();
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
}
