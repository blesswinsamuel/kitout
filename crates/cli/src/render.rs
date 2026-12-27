//! Terminal formatting and report printers for the `kitout` CLI.

use std::io::IsTerminal as _;

use kitout_core::config::Mode;
use kitout_core::macos::MacosKind;
use kitout_core::mcp_registry;
use kitout_core::models::{Catalog, CatalogProvider};
use kitout_core::nix::{ClosureChangeKind, NixFlavor, NixStatus, SwitchPlan};
use kitout_core::packages::PackageKind;
use kitout_core::secrets::{SecretRef, SecretScheme, SecretUseKind};
use kitout_core::skills::{SkillCheckState, SkillUpdateState};
use kitout_core::{Action, ApplyEvent, ApplyReport, Outcome, Plan};

pub(crate) fn print_mcp_servers(
    servers: &std::collections::BTreeMap<String, kitout_core::config::McpServer>,
) {
    if servers.is_empty() {
        println!("mcp: none");
        return;
    }
    println!("mcp:");
    for (name, server) in servers {
        let target = match (&server.url, &server.command) {
            (Some(url), _) => url.clone(),
            (None, Some(command)) => {
                let mut parts = vec![command.clone()];
                parts.extend(server.args.iter().cloned());
                parts.join(" ")
            }
            (None, None) => "-".to_string(),
        };
        println!("  {name:<16} {target}");
    }
}

pub(crate) fn print_mcp_search(results: &mcp_registry::SearchResults) {
    if results.servers.is_empty() {
        println!("mcp: nothing in the registry matches {:?}", results.query);
        return;
    }
    for server in &results.servers {
        let title = server
            .title
            .as_deref()
            .filter(|title| *title != server.name)
            .map(|title| format!("  ({title})"))
            .unwrap_or_default();
        let version = if server.version.is_empty() {
            String::new()
        } else {
            format!("  v{}", server.version)
        };
        println!("{}{title}{version}", server.name);
        if let Some(description) = &server.description {
            println!("  {description}");
        }
        match &server.suggestion {
            Some(suggestion) => {
                let target = match (&suggestion.server.url, &suggestion.server.command) {
                    (Some(url), _) => url.clone(),
                    (None, Some(command)) => {
                        let mut parts = vec![command.clone()];
                        parts.extend(suggestion.server.args.iter().cloned());
                        parts.join(" ")
                    }
                    (None, None) => "-".to_string(),
                };
                println!("  add as {:<16} {target}", suggestion.name);
                for (key, value) in suggestion
                    .server
                    .env
                    .iter()
                    .chain(suggestion.server.headers.iter())
                {
                    println!("    {key}={value}");
                }
            }
            None => println!("  no runnable package or remote"),
        }
    }
}

pub(crate) fn print_models_providers(catalog: &Catalog) {
    for provider in &catalog.providers {
        let api = provider.api.map(|api| api.as_str()).unwrap_or("-");
        let url = provider.base_url.as_deref().unwrap_or("-");
        println!(
            "{:<24} {:<16} {:>4}  {:<40} {}",
            provider.id,
            api,
            provider.models.len(),
            url,
            provider.name
        );
    }
}

pub(crate) fn print_models_provider(provider: &CatalogProvider) {
    println!("{}  {}", provider.id, provider.name);
    println!(
        "  api:     {}",
        provider.api.map(|api| api.as_str()).unwrap_or("-")
    );
    println!("  baseUrl: {}", provider.base_url.as_deref().unwrap_or("-"));
    if let Some(doc) = &provider.doc {
        println!("  doc:     {doc}");
    }
    if let Some(env) = provider.env.first() {
        println!("  apiKey:  dotenv://~/.env#{env}");
    }
    if provider.models.is_empty() {
        println!("  models:  none");
    } else {
        println!("  models:");
        for model in &provider.models {
            if model.name == model.id {
                println!("    {}", model.id);
            } else {
                println!("    {:<36} {}", model.id, model.name);
            }
        }
    }
}

fn short_commit(commit: &str) -> &str {
    &commit[..commit.len().min(7)]
}

pub(crate) fn print_skill_statuses(statuses: &[kitout_core::skills::SkillUpdateStatus]) {
    if statuses.is_empty() {
        println!("No pinned skills in kitout.lock.");
        return;
    }
    for status in statuses {
        let label = match status.state {
            SkillCheckState::UpToDate => "up to date",
            SkillCheckState::UpdateAvailable => "update available",
            SkillCheckState::Unpinned => "unpinned",
            SkillCheckState::Error => "error",
        };
        let at = if status.path.is_empty() {
            String::new()
        } else {
            format!(" · {}", status.path)
        };
        println!(
            "{:<30} {:<17} {}@{}{at}",
            status.name, label, status.source, status.reference
        );
        if status.state == SkillCheckState::UpdateAvailable {
            let pinned = status.pinned.as_deref().map(short_commit).unwrap_or("?");
            let latest = status.latest.as_deref().map(short_commit).unwrap_or("?");
            println!("  {pinned} -> {latest}");
        }
        if let Some(error) = &status.error {
            println!("  {error}");
        }
    }
}

pub(crate) fn print_skill_report(report: &kitout_core::skills::SkillUpdateReport) {
    for outcome in &report.outcomes {
        match outcome.state {
            SkillUpdateState::Updated => {
                let previous = outcome
                    .previous
                    .as_deref()
                    .map(short_commit)
                    .unwrap_or("unpinned");
                let commit = outcome.commit.as_deref().map(short_commit).unwrap_or("?");
                println!("{:<30} updated {previous} -> {commit}", outcome.name);
            }
            SkillUpdateState::UpToDate => {
                let commit = outcome.commit.as_deref().map(short_commit).unwrap_or("?");
                println!("{:<30} up to date {commit}", outcome.name);
            }
            SkillUpdateState::Error => {
                let error = outcome.error.as_deref().unwrap_or("failed");
                println!("{:<30} error: {error}", outcome.name);
            }
        }
    }
}

fn secret_backend_label(scheme: Option<SecretScheme>) -> &'static str {
    match scheme {
        Some(SecretScheme::Dotenv) => "dotenv",
        Some(SecretScheme::Keychain) => "keychain",
        Some(SecretScheme::Op) => "op",
        None => "unknown",
    }
}

pub(crate) fn print_secrets(refs: &[SecretRef]) {
    if refs.is_empty() {
        println!("No secret references in this host's config or templates.");
        return;
    }
    for secret in refs {
        let status = if secret.resolved {
            paint("32", "ok")
        } else {
            paint("31", "unresolved")
        };
        println!(
            "{status} {} ({})",
            secret.reference,
            secret_backend_label(secret.backend)
        );
        for entry in &secret.uses {
            let kind = match entry.kind {
                SecretUseKind::Provider => "provider",
                SecretUseKind::Mcp => "mcp",
                SecretUseKind::Template => "template",
            };
            let field = entry
                .field
                .as_deref()
                .map(|field| format!(" · {field}"))
                .unwrap_or_default();
            println!("  used by {kind} {}{field}", entry.name);
        }
        if let Some(error) = &secret.error {
            println!("  {}", paint("31", error));
        }
    }
}

pub(crate) fn print_agents(info: &kitout_core::agents::AgentsInfo) {
    println!("host: {}", info.host);
    if info.active_harnesses.is_empty() {
        println!("harnesses: none");
    } else {
        println!("harnesses:");
        for harness in &info.active_harnesses {
            println!("  {:<16} {}", harness.id, harness.skills_dir);
            for (provider_id, configured) in &harness.providers {
                let model = configured.model.as_deref().unwrap_or("-");
                let marker = if harness.default.as_deref() == Some(provider_id.as_str()) {
                    "*"
                } else {
                    " "
                };
                let mut extras = Vec::new();
                if !configured.slots.is_empty() {
                    let slots = configured
                        .slots
                        .iter()
                        .map(|(slot, model)| format!("{slot}={model}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    extras.push(format!("slots: {slots}"));
                }
                if !configured.agents.is_empty() {
                    let agents = configured
                        .agents
                        .iter()
                        .map(|(agent, model)| format!("{agent}={model}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    extras.push(format!("agents: {agents}"));
                }
                if !configured.fallbacks.is_empty() {
                    extras.push(format!("fallbacks: {}", configured.fallbacks.join(", ")));
                }
                let extras = if extras.is_empty() {
                    String::new()
                } else {
                    format!("  {}", extras.join("  "))
                };
                println!("    {marker} {provider_id}  model: {model}{extras}");
            }
            for entry in &harness.entries {
                let state = match entry.state {
                    kitout_core::agents::HarnessEntryState::Managed => "managed",
                    kitout_core::agents::HarnessEntryState::Conflict => "conflict",
                    kitout_core::agents::HarnessEntryState::Unmanaged => "unmanaged",
                };
                println!("    {state:<9} {:<30} {}", entry.name, entry.kind);
            }
        }
    }
    print_mcp_servers(&info.mcp);
    if info.providers.is_empty() {
        println!("providers: none");
    } else {
        println!("providers:");
        for (id, provider) in &info.providers {
            let name = provider.name.as_deref().unwrap_or(id);
            let key = if provider.api_key.is_some() {
                " (api key)"
            } else {
                ""
            };
            println!(
                "  {:<16} {:<18} {} {name}{key}",
                id,
                provider.api.as_str(),
                provider.base_url
            );
        }
    }
    println!("source: {}", info.source);
    if let Some(blocked) = &info.blocked {
        println!("blocked: {blocked}");
    }
    if info.skills.is_empty() {
        println!("skills: none");
    } else {
        println!("skills:");
        for skill in &info.skills {
            match &skill.description {
                Some(description) => println!("  {:<30} {description}", skill.name),
                None => println!("  {}", skill.name),
            }
        }
    }
    if !info.skill_sources.is_empty() {
        println!("pinned skills:");
        for skill in &info.skill_sources {
            let commit = skill
                .commit
                .as_deref()
                .map(short_commit)
                .unwrap_or("unpinned");
            let at = if skill.path.is_empty() {
                String::new()
            } else {
                format!(" · {}", skill.path)
            };
            let mut flags = Vec::new();
            if !skill.present {
                flags.push("not in repo");
            }
            if skill.dirty {
                flags.push("uncommitted");
            }
            let flags = if flags.is_empty() {
                String::new()
            } else {
                format!(" [{}]", flags.join(", "))
            };
            println!(
                "  {:<30} {}@{}{at} {commit}{flags}",
                skill.name, skill.source, skill.reference
            );
        }
    }
}

fn color() -> bool {
    std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none()
}

pub(crate) fn paint(code: &str, s: &str) -> String {
    if color() {
        format!("\x1b[{code}m{s}\x1b[0m")
    } else {
        s.to_string()
    }
}

fn badge(a: Action) -> String {
    match a {
        Action::Ok => paint("2", "  ok    "),
        Action::Create => paint("32", "+ create"),
        Action::Update => paint("33", "~ update"),
        Action::Remove => paint("31", "- remove"),
        Action::Conflict => paint("1;35", "! conflict"),
        Action::Blocked => paint("90", "? blocked"),
    }
}

pub(crate) fn print_plan(plan: &Plan, show_ok: bool, all_diffs: bool) {
    let show = |a: Action| show_ok || a != Action::Ok;

    if !plan.items.is_empty() {
        println!("{}", paint("1", "Files"));
        for item in &plan.items {
            if !show(item.action) {
                continue;
            }
            let note = if item.mode == Some(Mode::Generated) {
                "← generated".to_string()
            } else {
                item.source
                    .as_deref()
                    .map(|s| format!("← {s}"))
                    .unwrap_or_default()
            };
            print_row(item.action, &item.target, &note, item.reason.as_deref());
            if (all_diffs || item.action == Action::Conflict)
                && let Some(d) = &item.diff
            {
                print_diff(d);
            }
        }
    }

    if !plan.packages.is_empty() {
        println!("{}", paint("1", "Packages"));
        for item in &plan.packages {
            if !show(item.action) {
                continue;
            }
            let mut target = format!("{} {}", kind_label(item.kind), item.name);
            if let Some(v) = &item.version {
                target.push_str(&format!("@{v}"));
            }
            let note = item
                .profile
                .as_deref()
                .map(|p| format!("← {p}"))
                .unwrap_or_default();
            print_row(item.action, &target, &note, item.reason.as_deref());
        }
    }

    if !plan.macos.is_empty() {
        println!("{}", paint("1", "macOS"));
        for item in &plan.macos {
            if !show(item.action) {
                continue;
            }
            let target = match item.kind {
                MacosKind::Dock => item.target.clone(),
                MacosKind::DockSetting => format!("Dock · {}", item.target),
                MacosKind::DefaultApp => format!("Default app · {}", item.target),
            };
            print_row(item.action, &target, "", item.reason.as_deref());
            if (all_diffs || item.action == Action::Conflict)
                && let Some(d) = &item.diff
            {
                print_diff(d);
            }
        }
    }

    let n = |a| plan.count(a);
    println!(
        "\n{} create, {} update, {} remove, {} conflict, {} blocked, {} ok",
        n(Action::Create),
        n(Action::Update),
        n(Action::Remove),
        n(Action::Conflict),
        n(Action::Blocked),
        n(Action::Ok)
    );
}

fn kind_label(kind: PackageKind) -> &'static str {
    match kind {
        PackageKind::Tap => "tap",
        PackageKind::Formula => "formula",
        PackageKind::Cask => "cask",
        PackageKind::Mas => "mas",
        PackageKind::Mise => "mise",
    }
}

fn print_row(action: Action, target: &str, note: &str, reason: Option<&str>) {
    println!("{:<11} {:<40} {}", badge(action), target, paint("2", note));
    if let Some(r) = reason {
        println!("{:<11} {}", "", paint("2", r));
    }
}

pub(crate) fn print_diff(d: &str) {
    for line in d.lines() {
        let code = match line.chars().next() {
            Some('+') if !line.starts_with("+++") => "32",
            Some('-') if !line.starts_with("---") => "31",
            Some('@') => "36",
            _ => "2",
        };
        println!("    {}", paint(code, line));
    }
}

pub(crate) fn print_report(r: &ApplyReport) {
    for res in &r.results {
        let tag = match res.outcome {
            Outcome::Applied => paint("32", "applied"),
            Outcome::Skipped => paint("33", "skipped"),
            Outcome::Failed => paint("31", "failed "),
            Outcome::Unchanged => continue,
        };
        let msg = res
            .message
            .as_deref()
            .map(|m| format!("  {m}"))
            .unwrap_or_default();
        println!("{tag} {}{}", res.target, paint("2", &msg));
    }
    if let Some(dir) = &r.backup_dir {
        println!("Backups: {dir}");
    }
}

pub(crate) fn print_event(event: ApplyEvent) {
    match event {
        ApplyEvent::Stage { label, total } => {
            println!("{} {label} ({total})", paint("1", "›"))
        }
        ApplyEvent::Step {
            index,
            text,
            command,
        } => {
            let tag = if command {
                paint("36", "$")
            } else {
                paint("2", "·")
            };
            println!("{tag} {index:>2} {text}");
        }
        ApplyEvent::Output { stderr, text } => {
            println!("    {}", paint(if stderr { "31" } else { "2" }, &text));
        }
    }
}

pub(crate) fn print_repo(status: &kitout_core::RepoStatus) {
    if !status.is_git {
        println!("The repo is not a git repository.");
        return;
    }
    let head = if status.detached {
        "detached HEAD".to_string()
    } else {
        status
            .branch
            .clone()
            .unwrap_or_else(|| "(unknown branch)".to_string())
    };
    let upstream = status
        .upstream
        .as_deref()
        .map(|upstream| format!(" -> {upstream}"))
        .unwrap_or_default();
    let sync = match (status.ahead, status.behind) {
        (0, 0) => String::new(),
        (ahead, 0) => format!(" · {ahead} ahead"),
        (0, behind) => format!(" · {behind} behind"),
        (ahead, behind) => format!(" · {ahead} ahead, {behind} behind"),
    };
    println!("{}{upstream}{sync}", paint("1", &head));

    if status.changes.is_empty() {
        println!("{}", paint("32", "clean"));
        return;
    }
    println!(
        "\n{} ({})",
        paint("1", "Uncommitted changes"),
        status.changes.len()
    );
    for change in &status.changes {
        let (kind, area) = match change.kind {
            kitout_core::ChangeKind::Untracked => ("untracked", String::new()),
            kitout_core::ChangeKind::Conflicted => ("conflict", String::new()),
            kind => {
                let label = match kind {
                    kitout_core::ChangeKind::Added => "added",
                    kitout_core::ChangeKind::Deleted => "deleted",
                    kitout_core::ChangeKind::Renamed => "renamed",
                    kitout_core::ChangeKind::TypeChanged => "type changed",
                    _ => "modified",
                };
                let area = match (change.staged, change.unstaged) {
                    (true, true) => " (staged, unstaged)",
                    (true, false) => " (staged)",
                    _ => " (unstaged)",
                };
                (label, area.to_string())
            }
        };
        println!("  {:<12} {}{}", kind, change.path, paint("2", &area));
    }
}

pub(crate) fn print_nix(status: &NixStatus) {
    if !status.installed {
        println!("Nix is not installed on this machine.");
        return;
    }
    let flavor = match status.flavor {
        NixFlavor::Darwin => "nix-darwin",
        NixFlavor::Nixos => "NixOS",
        NixFlavor::Nix => "Nix",
    };
    println!(
        "{} {}",
        paint("1", flavor),
        status.version.as_deref().unwrap_or("(unknown version)")
    );
    if let Some(system) = &status.system {
        let mut line = match system.generation {
            Some(generation) => format!("generation {generation} · {} kept", system.count),
            None => format!("no active generation · {} kept", system.count),
        };
        if let Some(size) = &system.size {
            line.push_str(&format!(" · {size}"));
        }
        println!("system: {line}");
    }

    if !status.generations.is_empty() {
        println!(
            "\n{} ({})",
            paint("1", "User profile generations"),
            status.generations.len()
        );
        for generation in &status.generations {
            let mark = if generation.current {
                paint("32", "*")
            } else {
                " ".into()
            };
            println!(
                "{mark} {:>4}  {}",
                generation.number,
                paint("2", &generation.date)
            );
        }
    }

    if !status.packages.is_empty() {
        println!(
            "\n{} ({})",
            paint("1", "Profile packages"),
            status.packages.len()
        );
        for package in &status.packages {
            let version = package
                .version
                .as_deref()
                .map(|v| format!("@{v}"))
                .unwrap_or_default();
            let note = if package.active {
                String::new()
            } else {
                paint("33", " (inactive)")
            };
            println!("  {}{version}{note}", package.name);
        }
    }

    if let Some(flake) = &status.flake
        && !flake.inputs.is_empty()
    {
        println!("\n{} ({})", paint("1", "Flake inputs"), flake.inputs.len());
        for input in &flake.inputs {
            println!("  {:<28} {}", input.name, paint("2", &input.source));
        }
    }
}

pub(crate) fn print_switch_plan(plan: &SwitchPlan) {
    println!(
        "{} {} {}",
        paint("1", "Nix switch"),
        paint("2", "→"),
        plan.flake
    );
    if let (Some(before), Some(after)) = (&plan.size_before, &plan.size_after) {
        println!("  closure {before} → {after}");
    }
    if let (Some(current), Some(next)) = (plan.current_generation, plan.next_generation) {
        println!("  generation {current} → {next}");
    }
    println!("  {}", paint("2", &plan.command));

    if plan.up_to_date {
        println!("\nAlready running the system this repo builds.");
    } else if plan.changes.is_empty() {
        println!("\nNo package changes in the closure.");
    } else {
        let added = plan
            .changes
            .iter()
            .filter(|c| c.kind == ClosureChangeKind::Added)
            .count();
        let removed = plan
            .changes
            .iter()
            .filter(|c| c.kind == ClosureChangeKind::Removed)
            .count();
        let changed = plan.changes.len() - added - removed;
        println!(
            "\n{} ({added} added, {changed} changed, {removed} removed)",
            paint("1", "Closure changes")
        );
        for change in &plan.changes {
            let (tag, code) = match change.kind {
                ClosureChangeKind::Added => ("+ added  ", "32"),
                ClosureChangeKind::Removed => ("- remove ", "31"),
                ClosureChangeKind::Changed => ("~ change ", "33"),
            };
            let versions = match (&change.from, &change.to) {
                (Some(from), Some(to)) => format!("{from} → {to}"),
                (None, Some(to)) => to.clone(),
                (Some(from), None) => from.clone(),
                (None, None) => String::new(),
            };
            let delta = change
                .size_delta
                .as_deref()
                .map(|d| paint(if d.starts_with('-') { "32" } else { "33" }, d))
                .unwrap_or_default();
            println!(
                "{:<11} {:<28} {:<22} {delta}",
                paint(code, tag),
                change.name,
                versions
            );
        }
    }

    if !plan.warnings.is_empty() {
        println!("\n{}", paint("1", "Warnings"));
        for warning in &plan.warnings {
            println!("  {} {warning}", paint("33", "!"));
        }
    }
}
