//! Shared execution helpers for `apply` and `upgrade` commands.

use std::collections::BTreeMap;
use std::io::IsTerminal as _;
use std::process::ExitCode;

use anyhow::{Result, anyhow, bail};
use kitout_core::packages::{PackageBackend, Upgrade};
use kitout_core::{
    Action, ApplyLayer, ApplyReport, Engine, OperationLock, Outcome, Plan, Resolution,
};

use crate::prompt::{ask_conflict, confirm};
use crate::render::{print_event, print_plan, print_report};

pub(crate) fn upgrade_items(engine: &Engine, ids: &[String], json: bool) -> Result<ExitCode> {
    let plan = engine.plan()?;
    let _lock = OperationLock::acquire(&engine.ctx.state_dir)?;
    let mut results = Vec::new();
    for id in ids {
        let item = plan
            .packages
            .iter()
            .find(|i| &i.id == id)
            .ok_or_else(|| anyhow!("upgrade: {id:?} is not in the plan"))?;
        match &item.upgrade {
            None => bail!("upgrade: {} has no upgrade available", item.id),
            Some(Upgrade::Run { command }) => {
                if json {
                    engine.upgrade(item.kind, &item.name, &mut |_| {})?;
                } else {
                    engine.upgrade(item.kind, &item.name, &mut print_event)?;
                }
                results.push(serde_json::json!({
                    "id": item.id,
                    "action": "run",
                    "command": command,
                }));
            }
            Some(Upgrade::Pin { version }) => {
                let bump = engine.set_mise_pin(&item.name, version)?;
                if !json {
                    println!(
                        "{}: {} → {} in kitout.yaml (profile {})",
                        bump.tool, bump.from, bump.to, bump.profile
                    );
                    println!("Run `kitout apply --package mise` to install it.");
                }
                results.push(serde_json::json!({
                    "id": item.id,
                    "action": "pin",
                    "profile": bump.profile,
                    "from": bump.from,
                    "to": bump.to,
                }));
            }
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&results)?);
    }
    Ok(ExitCode::SUCCESS)
}

/// Everything the repo describes (or just the selected `layers`).
pub(crate) fn apply_all(
    engine: &Engine,
    overwrite: bool,
    yes: bool,
    json: bool,
    layers: &[ApplyLayer],
) -> Result<ExitCode> {
    let include = |layer: ApplyLayer| layers.is_empty() || layers.contains(&layer);
    let full = engine.plan()?;
    let plan = Plan {
        items: if include(ApplyLayer::Files) {
            full.items
        } else {
            Vec::new()
        },
        packages: if include(ApplyLayer::Packages) {
            full.packages
        } else {
            Vec::new()
        },
        macos: if include(ApplyLayer::Macos) {
            full.macos
        } else {
            Vec::new()
        },
    };
    if !plan.has_changes() {
        println!("Nothing to do.");
        return Ok(ExitCode::SUCCESS);
    }
    print_plan(&plan, false, false);
    let interactive = std::io::stdin().is_terminal() && !json;
    let mut res = BTreeMap::new();
    for item in plan.items.iter().filter(|i| i.action == Action::Conflict) {
        let r = if overwrite {
            Resolution::Overwrite
        } else if interactive {
            ask_conflict(item)?
        } else {
            Resolution::Skip
        };
        res.insert(item.id.clone(), r);
    }
    let is_change = |a: Action| matches!(a, Action::Create | Action::Update | Action::Remove);
    let changes = plan
        .items
        .iter()
        .filter(|i| match i.action {
            Action::Conflict => res.get(&i.id) != Some(&Resolution::Skip),
            a => is_change(a),
        })
        .count()
        + plan.packages.iter().filter(|i| is_change(i.action)).count()
        + plan.macos.iter().filter(|i| is_change(i.action)).count();
    if changes == 0 {
        println!("Nothing to apply.");
        return Ok(ExitCode::SUCCESS);
    }
    if !yes {
        if !interactive {
            bail!("refusing to apply without confirmation; pass --yes");
        }
        if !confirm(&format!("Apply {changes} change(s)?"))? {
            return Ok(ExitCode::FAILURE);
        }
    }
    let _lock = OperationLock::acquire(&engine.ctx.state_dir)?;
    finish(&engine.apply_layers_with(&res, layers, &mut |_| {})?, json)
}

/// One backend's packages; files and macOS settings are left alone.
pub(crate) fn apply_packages(
    engine: &Engine,
    backend: PackageBackend,
    yes: bool,
    json: bool,
) -> Result<ExitCode> {
    let kinds = backend.kinds();
    let plan = engine.plan()?;
    let plan = Plan {
        items: Vec::new(),
        packages: plan
            .packages
            .into_iter()
            .filter(|i| kinds.contains(&i.kind))
            .collect(),
        macos: Vec::new(),
    };
    let is_change = |a: Action| matches!(a, Action::Create | Action::Update | Action::Remove);
    let changes = plan.packages.iter().filter(|i| is_change(i.action)).count();
    if changes == 0 {
        println!("Nothing to apply.");
        return Ok(ExitCode::SUCCESS);
    }
    print_plan(&plan, false, false);
    let interactive = std::io::stdin().is_terminal() && !json;
    if !yes {
        if !interactive {
            bail!("refusing to apply without confirmation; pass --yes");
        }
        if !confirm(&format!("Apply {changes} change(s)?"))? {
            return Ok(ExitCode::FAILURE);
        }
    }
    let _lock = OperationLock::acquire(&engine.ctx.state_dir)?;
    finish(&engine.apply_packages(Some(backend))?, json)
}

pub(crate) fn finish(report: &ApplyReport, json: bool) -> Result<ExitCode> {
    if json {
        println!("{}", serde_json::to_string_pretty(report)?);
    } else {
        print_report(report);
    }
    Ok(if report.count(Outcome::Failed) > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
