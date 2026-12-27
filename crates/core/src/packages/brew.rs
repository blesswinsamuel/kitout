//! Homebrew (taps, formulae, casks) and Mac App Store (`mas`) queries.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;

use crate::runner::SystemContext;

use super::{Outdated, PackageItem, PackageKind};

pub(super) struct BrewActual {
    pub(super) taps: BTreeSet<String>,
    pub(super) formulae: BTreeSet<String>,
    pub(super) casks: BTreeSet<String>,
}

fn lines(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

pub(super) fn brew_actual(ctx: &SystemContext) -> Result<BrewActual> {
    Ok(BrewActual {
        taps: lines(&ctx.exec.output("brew", &["tap"])?),
        formulae: lines(&ctx.exec.output("brew", &["list", "--formula"])?),
        casks: lines(&ctx.exec.output("brew", &["list", "--cask"])?),
    })
}

/// Formulae kitout runs itself; removing them would break the next run.
pub(super) const NEVER_PRUNE: &[&str] = &["mise", "mas", "dockutil", "utiluti", "op", "git"];

/// Formulae prune may remove: installed on request, minus anything another
/// installed formula depends on (brew refuses to uninstall those).
pub(super) fn brew_removable(ctx: &SystemContext) -> Result<BTreeSet<String>> {
    let requested = lines(
        &ctx.exec
            .output("brew", &["list", "--installed-on-request"])?,
    );
    let leaves = lines(&ctx.exec.output("brew", &["leaves"])?);
    Ok(requested.intersection(&leaves).cloned().collect())
}

/// An installed App Store app, keyed by its numeric id.
#[derive(Debug, Clone)]
pub(super) struct MasApp {
    pub(super) name: String,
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

pub(super) fn mas_actual(ctx: &SystemContext) -> Result<BTreeMap<String, MasApp>> {
    let out = ctx.exec.output("mas", &["list"])?;
    Ok(out.lines().filter_map(parse_mas_line).collect())
}

/// `mas outdated --json` prints one JSON object per outdated app, with its id
/// and the version available in the store. Older `mas` builds lack the flag;
/// failures leave the info unknown rather than failing the plan.
pub(super) fn mas_outdated(ctx: &SystemContext) -> BTreeMap<String, String> {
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
pub(super) fn label_mas(it: &mut PackageItem, apps: Option<&BTreeMap<String, MasApp>>) {
    if it.kind != PackageKind::Mas {
        return;
    }
    if let Some(app) = apps.and_then(|apps| apps.get(&it.name)) {
        it.display_name = Some(app.name.clone());
        it.version = app.version.clone();
    }
}

/// `brew outdated --json=v2`, keyed by formula/cask name. Failures (for
/// example no network) leave the outdated info unknown rather than failing
/// the plan.
pub(super) fn brew_outdated(ctx: &SystemContext) -> BTreeMap<String, Outdated> {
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
