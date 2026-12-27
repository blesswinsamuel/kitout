use std::collections::BTreeMap;
use std::io::{BufRead as _, IsTerminal as _, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Result, anyhow, bail};
use clap::{Parser, Subcommand};
use kitout_core::config::Mode;
use kitout_core::macos::MacosKind;
use kitout_core::maintenance::{Maintenance, MaintenanceOutcome};
use kitout_core::mcp_registry;
use kitout_core::models::{self, Catalog, CatalogModel, CatalogProvider};
use kitout_core::nix::{ClosureChangeKind, NixAction, NixFlavor, NixStatus, SwitchPlan};
use kitout_core::packages::{PackageBackend, PackageKind, Upgrade};
use kitout_core::secrets::{SecretRef, SecretScheme, SecretUseKind};
use kitout_core::skills::{SkillCheckState, SkillUpdateState};
use kitout_core::{
    Action, ApplyEvent, ApplyLayer, ApplyReport, Config, Context, Engine, Machine, OperationLock,
    Outcome, Plan, PlanItem, Resolution, paths, repo,
};

#[derive(Parser)]
#[command(
    name = "kitout",
    version,
    about = "Set up a machine from one repo: dotfiles, packages and AI agents"
)]
struct Cli {
    /// Repo containing kitout.yaml (default: machine.yaml, then KITOUT_REPO)
    #[arg(long, global = true, env = "KITOUT_REPO")]
    repo: Option<PathBuf>,
    /// Host to apply (default: machine.yaml, then KITOUT_HOST)
    #[arg(long, global = true, env = "KITOUT_HOST")]
    host: Option<String>,
    /// Output JSON instead of text
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show what apply would change
    Plan {
        /// Show diffs for every change, not just conflicts
        #[arg(long)]
        diff: bool,
    },
    /// Apply the plan. Conflicts are asked about one by one
    Apply {
        /// Resolve every conflict by overwriting (on-disk copies are backed up)
        #[arg(long)]
        overwrite: bool,
        /// Do not ask for confirmation
        #[arg(long, short)]
        yes: bool,
        /// Apply only packages, from this backend (brew, mas or mise)
        #[arg(long, value_enum, value_name = "BACKEND")]
        package: Option<PackageArg>,
        /// Apply only the specified layer(s): files, packages or macos
        #[arg(
            long = "layer",
            value_enum,
            value_name = "LAYER",
            conflicts_with = "package"
        )]
        layers: Vec<LayerArg>,
    },
    /// Show only what differs from the repo
    Status,
    /// Show the agent harnesses and skills configured for this host
    Agents {
        #[command(subcommand)]
        action: Option<AgentsCommand>,
    },
    /// Show secret references and whether they resolve, or store a keychain value
    Secret {
        #[command(subcommand)]
        action: Option<SecretCommand>,
    },
    /// Check or update skills pinned in kitout.lock
    Skills {
        #[command(subcommand)]
        action: SkillsCommand,
    },
    /// List providers and models from models.dev
    Models {
        #[command(subcommand)]
        action: Option<ModelsCommand>,
    },
    /// Show configured MCP servers, or search the official MCP registry
    Mcp {
        #[command(subcommand)]
        action: Option<McpCommand>,
    },
    /// List the hosts defined in the repo
    Hosts,
    /// Set this machine's repo and host (stored in machine.yaml)
    Use {
        /// Path to the repo containing kitout.yaml (`~` is expanded)
        #[arg(value_name = "REPO")]
        path: String,
        /// Host name from the repo
        #[arg(value_name = "HOST")]
        name: Option<String>,
    },
    /// Clone a repo that contains kitout.yaml
    Clone {
        /// Git URL to clone
        #[arg(value_name = "URL")]
        url: String,
        /// Where to clone to (default: ~/dotfiles)
        #[arg(value_name = "DIR")]
        dest: Option<String>,
    },
    /// Show the repo's git branch, sync state and uncommitted changes
    Repo {
        #[command(subcommand)]
        action: Option<RepoCommand>,
    },
    /// List, diff or restore files saved in kitout's backup folder
    Backups {
        #[command(subcommand)]
        action: Option<BackupsCommand>,
    },
    /// Run local health checks on tools, secrets, repo, symlinks and plan
    Doctor,
    /// Show the state of the Nix installation (packages come from the flake)
    Nix {
        #[command(subcommand)]
        action: Option<NixCommand>,
    },
    /// Run a backend's own housekeeping or updates (brew update, mise upgrade, …)
    Maintain {
        /// Which tool to maintain
        #[arg(value_enum)]
        action: MaintainArg,
    },
    /// Upgrade outdated packages or tools by their plan id (formula:jq, mise:node, …)
    Upgrade {
        /// Plan item ids to upgrade (formula:jq, cask:zen, mas:497799835, mise:node)
        #[arg(value_name = "ITEM", required = true)]
        items: Vec<String>,
    },
}

#[derive(Subcommand)]
enum RepoCommand {
    /// Show branch, remote sync state and uncommitted changes
    Status,
}

#[derive(Subcommand)]
enum AgentsCommand {
    /// Show active harnesses, skills, providers and MCP servers
    Status,
    /// Preview the merged config files kitout writes for a harness (secrets redacted)
    Preview {
        /// Harness id (e.g. claude-code, codex, opencode, pi)
        #[arg(value_name = "HARNESS")]
        harness: String,
    },
    /// Ping a configured provider's /models endpoint (resolves secret ref in memory)
    TestProvider {
        /// Provider id from agents.providers
        #[arg(value_name = "PROVIDER")]
        id: String,
    },
}

#[derive(Subcommand)]
enum BackupsCommand {
    /// List saved backup snapshots (newest first)
    List,
    /// Show the diff between the live file and a backed-up copy
    Diff {
        /// Snapshot directory name (timestamp)
        id: String,
        /// Path relative to the snapshot directory
        path: String,
    },
    /// Restore a backed-up file (saves the current live file first)
    Restore {
        /// Snapshot directory name (timestamp)
        id: String,
        /// Path relative to the snapshot directory
        path: String,
    },
}

#[derive(Subcommand)]
enum SkillsCommand {
    /// Check each pinned skill's upstream branch for new commits
    Check,
    /// Copy selected pinned skills from upstream and move their pins
    Update {
        /// Skill names from kitout.lock; default is every pinned skill
        #[arg(value_name = "NAME")]
        names: Vec<String>,
        /// Replace skills even when they have uncommitted changes
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum SecretCommand {
    /// List every secret reference and whether it resolves
    List,
    /// Exit non-zero when any secret reference does not resolve
    Check,
    /// Store a keychain:// value in the OS keychain
    Set {
        /// Secret reference: keychain://service/account
        #[arg(value_name = "REFERENCE")]
        reference: String,
        /// Value to store; read from stdin when omitted
        #[arg(long)]
        value: Option<String>,
    },
}

#[derive(Subcommand)]
enum NixCommand {
    /// Delete unreachable store paths (`nix store gc`)
    Gc {
        /// Do not ask for confirmation
        #[arg(long, short)]
        yes: bool,
    },
    /// Delete every generation but the current one (`nix-env --delete-generations old`)
    WipeGenerations {
        /// Do not ask for confirmation
        #[arg(long, short)]
        yes: bool,
    },
    /// Update the repo's flake inputs (`nix flake update --flake <repo>`)
    Update {
        /// Do not ask for confirmation
        #[arg(long, short)]
        yes: bool,
    },
    /// Build the flake's system and show what switching would change
    Plan,
    /// Switch the machine to the system the repo's flake builds
    Switch {
        /// Do not ask for confirmation
        #[arg(long, short)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum ModelsCommand {
    /// Download the latest catalog from models.dev
    Refresh,
    /// Show one provider and its models
    Show {
        /// Provider id from models.dev
        #[arg(value_name = "PROVIDER")]
        provider: String,
    },
    /// Search providers and models by id or name
    Search {
        #[arg(value_name = "QUERY")]
        query: String,
    },
}

#[derive(Subcommand)]
enum McpCommand {
    /// Search the official MCP registry
    Search {
        /// What to search for; empty lists the registry's first page
        #[arg(value_name = "QUERY", default_value = "")]
        query: String,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum MaintainArg {
    BrewUpdate,
    BrewUpgrade,
    BrewDoctor,
    BrewCleanup,
    MiseUpdate,
    MisePrune,
    MiseCacheClear,
    MasUpgrade,
}

impl From<MaintainArg> for Maintenance {
    fn from(arg: MaintainArg) -> Maintenance {
        match arg {
            MaintainArg::BrewUpdate => Maintenance::BrewUpdate,
            MaintainArg::BrewUpgrade => Maintenance::BrewUpgrade,
            MaintainArg::BrewDoctor => Maintenance::BrewDoctor,
            MaintainArg::BrewCleanup => Maintenance::BrewCleanup,
            MaintainArg::MiseUpdate => Maintenance::MiseUpdate,
            MaintainArg::MisePrune => Maintenance::MisePrune,
            MaintainArg::MiseCacheClear => Maintenance::MiseCacheClear,
            MaintainArg::MasUpgrade => Maintenance::MasUpgrade,
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{} {e:#}", paint("31", "error:"));
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Use { path, name } => {
            let mut m = Machine::load()?;
            let path = paths::expand_home(&path)?;
            if !path.is_dir() {
                bail!("repo: {} does not exist", path.display());
            }
            let repo = std::fs::canonicalize(&path)?;
            Config::load(&repo)?;
            m.repo = Some(repo);
            if let Some(host) = name {
                m.host = Some(host);
            }
            if let (Some(repo), Some(host)) = (&m.repo, &m.host) {
                let cfg = Config::load(repo)?;
                if !cfg.hosts.contains_key(host) {
                    bail!("host {host:?} is not defined in {}", repo.display());
                }
            }
            m.save()?;
            println!(
                "repo: {}\nhost: {}\n(saved to {})",
                m.repo
                    .as_ref()
                    .map(|r| r.display().to_string())
                    .unwrap_or("-".into()),
                m.host.as_deref().unwrap_or("-"),
                Machine::path()?.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Clone { url, dest } => {
            let dest = match dest {
                Some(dest) => paths::expand_home(&dest)?,
                None => paths::home()?.join("dotfiles"),
            };
            let repo = repo::clone(&url, &dest)?;
            println!("Cloned into {}", repo.display());
            println!(
                "{}",
                paint("2", &format!("Next: kitout use {} <host>", repo.display()))
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Repo { action } => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            match action.unwrap_or(RepoCommand::Status) {
                RepoCommand::Status => {}
            }
            let status = engine.repo_status()?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                print_repo(&status);
            }
            let unsynced = !status.changes.is_empty() || status.behind > 0;
            Ok(if status.is_git && unsynced {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            })
        }
        Command::Backups { action } => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            match action.unwrap_or(BackupsCommand::List) {
                BackupsCommand::List => {
                    let list = engine.backups()?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    } else if list.is_empty() {
                        println!("No backups yet.");
                    } else {
                        for snap in list {
                            println!("{} ({} file(s))", snap.id, snap.entries.len());
                            for entry in snap.entries {
                                println!("  {}  {}", entry.target, entry.path);
                            }
                        }
                    }
                }
                BackupsCommand::Diff { id, path } => {
                    let d = engine.backup_diff(&id, &path)?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&d)?);
                    } else if let Some(text) = d.diff {
                        print!("{text}");
                    } else {
                        println!("No text diff for {} (snapshot {id}).", d.target);
                    }
                }
                BackupsCommand::Restore { id, path } => {
                    let target = engine.restore_backup(&id, &path)?;
                    if cli.json {
                        println!("{}", serde_json::json!({ "restored": target }));
                    } else {
                        println!("Restored {target} from snapshot {id}.");
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Doctor => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            let report = engine.doctor()?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                for check in &report.checks {
                    let badge = match check.level {
                        kitout_core::CheckLevel::Ok => paint("32", "ok  "),
                        kitout_core::CheckLevel::Warn => paint("33", "warn"),
                        kitout_core::CheckLevel::Error => paint("31", "fail"),
                    };
                    println!("[{badge}] {:<18} {}", check.name, check.message);
                }
                println!(
                    "\n{} ok, {} warning(s), {} error(s)",
                    report.ok_count, report.warn_count, report.error_count
                );
            }
            Ok(if report.error_count > 0 {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            })
        }
        Command::Hosts => {
            let ctx = Context::discover(cli.repo, cli.host.or(Some(String::new())))?;
            let cfg = Config::load(&ctx.repo)?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&cfg.hosts)?);
            } else {
                let current = Machine::load()?.host;
                for (name, h) in &cfg.hosts {
                    let mark = if current.as_deref() == Some(name) {
                        "*"
                    } else {
                        " "
                    };
                    println!("{mark} {name:<24} {}", h.profiles.join(" → "));
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Plan { diff } => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            let plan = engine.plan()?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&plan)?);
            } else {
                print_plan(&plan, true, diff);
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Status => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            let plan = engine.plan()?;
            if cli.json {
                let out = serde_json::json!({
                    "items": plan.items.iter().filter(|i| i.action != Action::Ok).collect::<Vec<_>>(),
                    "packages": plan.packages.iter().filter(|i| i.action != Action::Ok).collect::<Vec<_>>(),
                    "macos": plan.macos.iter().filter(|i| i.action != Action::Ok).collect::<Vec<_>>(),
                });
                println!("{}", serde_json::to_string_pretty(&out)?);
            } else {
                print_plan(&plan, false, false);
            }
            Ok(if plan.has_changes() {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            })
        }
        Command::Agents { action } => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            match action.unwrap_or(AgentsCommand::Status) {
                AgentsCommand::Status => {
                    let info = engine.agents_info()?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&info)?);
                    } else {
                        print_agents(&info);
                    }
                    Ok(if info.blocked.is_some() {
                        ExitCode::from(2)
                    } else {
                        ExitCode::SUCCESS
                    })
                }
                AgentsCommand::Preview { harness } => {
                    let files = engine.preview_harness(&harness)?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&files)?);
                    } else if files.is_empty() {
                        println!("No merged config files for harness {harness}.");
                    } else {
                        for file in files {
                            println!("# {} ({:?})", file.target, file.format);
                            println!("{}", file.content);
                        }
                    }
                    Ok(ExitCode::SUCCESS)
                }
                AgentsCommand::TestProvider { id } => {
                    let info = engine.agents_info()?;
                    let provider = info.providers.get(&id).ok_or_else(|| {
                        anyhow!("unknown provider {id:?} (configured in agents.providers?)")
                    })?;
                    let res = engine.test_provider(provider)?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else if res.ok {
                        print!("[{}] {id} · {} ms", paint("32", "ok"), res.latency_ms);
                        if let Some(count) = res.model_count {
                            print!(" · {count} models");
                        }
                        println!();
                        if !res.sample_models.is_empty() {
                            println!("  sample: {}", res.sample_models.join(", "));
                        }
                    } else {
                        println!(
                            "[{}] {id}: {}",
                            paint("31", "fail"),
                            res.error.as_deref().unwrap_or("unknown error")
                        );
                    }
                    Ok(if res.ok {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    })
                }
            }
        }
        Command::Secret { action } => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            match action.unwrap_or(SecretCommand::List) {
                SecretCommand::List | SecretCommand::Check => {
                    let refs = engine.secrets()?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&refs)?);
                    } else {
                        print_secrets(&refs);
                    }
                    Ok(if refs.iter().any(|r| !r.resolved) {
                        ExitCode::from(2)
                    } else {
                        ExitCode::SUCCESS
                    })
                }
                SecretCommand::Set { reference, value } => {
                    let value = match value {
                        Some(value) => value,
                        None => read_secret_value()?,
                    };
                    engine.set_secret(&reference, &value)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(
                                &serde_json::json!({ "reference": reference })
                            )?
                        );
                    } else {
                        println!("{} {}", paint("32", "stored"), reference);
                    }
                    Ok(ExitCode::SUCCESS)
                }
            }
        }
        Command::Skills { action } => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            match action {
                SkillsCommand::Check => {
                    let statuses = engine.skills_check()?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&statuses)?);
                    } else {
                        print_skill_statuses(&statuses);
                    }
                    let outdated = statuses
                        .iter()
                        .any(|status| status.state != SkillCheckState::UpToDate);
                    Ok(if outdated {
                        ExitCode::from(2)
                    } else {
                        ExitCode::SUCCESS
                    })
                }
                SkillsCommand::Update { names, force } => {
                    let report = engine.skills_update(&names, force)?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&report)?);
                    } else {
                        print_skill_report(&report);
                    }
                    Ok(
                        if report
                            .outcomes
                            .iter()
                            .any(|outcome| outcome.state == SkillUpdateState::Error)
                        {
                            ExitCode::FAILURE
                        } else {
                            ExitCode::SUCCESS
                        },
                    )
                }
            }
        }
        Command::Models { action } => {
            let state_dir = paths::state_dir()?;
            let fetch =
                |refresh: bool| models::load(&state_dir, &kitout_core::runner::Command, refresh);
            match action {
                Some(ModelsCommand::Refresh) => {
                    let catalog = fetch(true)?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&catalog)?);
                    } else {
                        println!(
                            "{} providers, {} models (cached in {})",
                            catalog.providers.len(),
                            catalog
                                .providers
                                .iter()
                                .map(|p| p.models.len())
                                .sum::<usize>(),
                            state_dir.display()
                        );
                    }
                }
                Some(ModelsCommand::Show { provider }) => {
                    let catalog = fetch(false)?;
                    let found = catalog
                        .providers
                        .iter()
                        .find(|p| p.id == provider)
                        .ok_or_else(|| anyhow!("models: no provider {provider:?} in models.dev"))?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(found)?);
                    } else {
                        print_models_provider(found);
                    }
                }
                Some(ModelsCommand::Search { query }) => {
                    let catalog = fetch(false)?;
                    let needle = query.to_lowercase();
                    let matches = |id: &str, name: &str| {
                        id.to_lowercase().contains(&needle) || name.to_lowercase().contains(&needle)
                    };
                    let providers: Vec<CatalogProvider> = catalog
                        .providers
                        .into_iter()
                        .filter_map(|p| {
                            if matches(&p.id, &p.name) {
                                return Some(p);
                            }
                            let models: Vec<CatalogModel> = p
                                .models
                                .into_iter()
                                .filter(|m| matches(&m.id, &m.name))
                                .collect();
                            if models.is_empty() {
                                None
                            } else {
                                Some(CatalogProvider { models, ..p })
                            }
                        })
                        .collect();
                    if providers.is_empty() {
                        bail!("models: nothing in models.dev matches {query:?}");
                    }
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&Catalog { providers })?);
                    } else {
                        for provider in &providers {
                            for model in &provider.models {
                                println!(
                                    "{}/{}  {}",
                                    provider.id,
                                    model.id,
                                    if model.name == model.id {
                                        ""
                                    } else {
                                        &model.name
                                    }
                                );
                            }
                        }
                    }
                }
                None => {
                    let catalog = fetch(false)?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&catalog)?);
                    } else {
                        print_models_providers(&catalog);
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Mcp { action } => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            match action {
                Some(McpCommand::Search { query }) => {
                    let results = engine.mcp_search(&query)?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&results)?);
                    } else {
                        print_mcp_search(&results);
                    }
                }
                None => {
                    let info = engine.agents_info()?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&info.mcp)?);
                    } else {
                        print_mcp_servers(&info.mcp);
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Apply {
            overwrite,
            yes,
            package,
            layers,
        } => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            let layers: Vec<ApplyLayer> = layers.into_iter().map(Into::into).collect();
            match package {
                Some(backend) => apply_packages(&engine, backend.into(), yes, cli.json),
                None => apply_all(&engine, overwrite, yes, cli.json, &layers),
            }
        }
        Command::Nix { action } => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            let Some(action) = action else {
                let status = engine.nix_status()?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&status)?);
                } else {
                    print_nix(&status);
                }
                return Ok(ExitCode::SUCCESS);
            };
            let (action, yes) = match action {
                NixCommand::Plan => {
                    let plan = if cli.json {
                        engine.nix_plan_switch(&mut |_| {})?
                    } else {
                        engine.nix_plan_switch(&mut print_event)?
                    };
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&plan)?);
                    } else {
                        print_switch_plan(&plan);
                    }
                    return Ok(ExitCode::SUCCESS);
                }
                NixCommand::Switch { yes } => {
                    let plan = if cli.json {
                        engine.nix_plan_switch(&mut |_| {})?
                    } else {
                        engine.nix_plan_switch(&mut print_event)?
                    };
                    if plan.up_to_date {
                        if cli.json {
                            println!("{}", serde_json::to_string_pretty(&plan)?);
                        } else {
                            print_switch_plan(&plan);
                        }
                        return Ok(ExitCode::SUCCESS);
                    }
                    if cli.json {
                        if !yes {
                            bail!("refusing to switch without confirmation; pass --yes");
                        }
                        let _lock = OperationLock::acquire(&engine.ctx.state_dir)?;
                        engine.nix_switch(&plan.fingerprint, &mut |_| {})?;
                        println!("{}", serde_json::to_string_pretty(&engine.nix_status()?)?);
                        return Ok(ExitCode::SUCCESS);
                    }
                    print_switch_plan(&plan);
                    if !yes {
                        if !std::io::stdin().is_terminal() {
                            bail!("refusing to switch without confirmation; pass --yes");
                        }
                        let next = plan
                            .next_generation
                            .map(|n| format!("generation {n}"))
                            .unwrap_or_else(|| "the new generation".into());
                        if !confirm(&format!("Switch to {next}?"))? {
                            return Ok(ExitCode::FAILURE);
                        }
                    }
                    let _lock = OperationLock::acquire(&engine.ctx.state_dir)?;
                    engine.nix_switch(&plan.fingerprint, &mut print_event)?;
                    return Ok(ExitCode::SUCCESS);
                }
                NixCommand::Gc { yes } => (NixAction::CollectGarbage, yes),
                NixCommand::WipeGenerations { yes } => (NixAction::WipeGenerations, yes),
                NixCommand::Update { yes } => (NixAction::UpdateFlake, yes),
            };
            if !yes {
                if !(std::io::stdin().is_terminal() && !cli.json) {
                    bail!(
                        "refusing to {} without confirmation; pass --yes",
                        action.label().to_lowercase()
                    );
                }
                if !confirm(&format!("{}?", action.label()))? {
                    return Ok(ExitCode::FAILURE);
                }
            }
            let _lock = OperationLock::acquire(&engine.ctx.state_dir)?;
            if cli.json {
                engine.run_nix(action, &mut |_| {})?;
                println!("{}", serde_json::to_string_pretty(&engine.nix_status()?)?);
            } else {
                engine.run_nix(action, &mut print_event)?;
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Maintain { action } => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            let _lock = OperationLock::acquire(&engine.ctx.state_dir)?;
            let outcome = if cli.json {
                let outcome = engine.run_maintenance(action.into(), &mut |_| {})?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({ "outcome": outcome }))?
                );
                outcome
            } else {
                engine.run_maintenance(action.into(), &mut print_event)?
            };
            Ok(match outcome {
                MaintenanceOutcome::Done => ExitCode::SUCCESS,
                // `brew doctor` exits non-zero when it has findings; that is a
                // report, not a failure.
                MaintenanceOutcome::Reported => ExitCode::from(2),
            })
        }
        Command::Upgrade { items } => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            upgrade_items(&engine, &items, cli.json)
        }
    }
}

fn upgrade_items(engine: &Engine, ids: &[String], json: bool) -> Result<ExitCode> {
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

fn print_mcp_servers(servers: &std::collections::BTreeMap<String, kitout_core::config::McpServer>) {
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

fn print_mcp_search(results: &mcp_registry::SearchResults) {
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

fn print_models_providers(catalog: &Catalog) {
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

fn print_models_provider(provider: &CatalogProvider) {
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

fn print_skill_statuses(statuses: &[kitout_core::skills::SkillUpdateStatus]) {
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

fn print_skill_report(report: &kitout_core::skills::SkillUpdateReport) {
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

fn print_secrets(refs: &[SecretRef]) {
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

fn read_secret_value() -> Result<String> {
    let stdin = std::io::stdin();
    let hidden = stdin.is_terminal();
    if hidden {
        let _ = std::process::Command::new("stty").arg("-echo").status();
        print!("Value: ");
        std::io::stdout().flush()?;
    }
    let mut line = String::new();
    let read = stdin.read_line(&mut line);
    if hidden {
        let _ = std::process::Command::new("stty").arg("echo").status();
        println!();
    }
    read?;
    let value = line.trim_end_matches(['\r', '\n']).to_string();
    if value.is_empty() {
        bail!("secret: the value is empty");
    }
    Ok(value)
}

fn print_agents(info: &kitout_core::agents::AgentsInfo) {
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

/// Everything the repo describes (or just the selected `layers`).
fn apply_all(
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
fn apply_packages(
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

fn finish(report: &ApplyReport, json: bool) -> Result<ExitCode> {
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

#[derive(Clone, Copy, clap::ValueEnum)]
enum LayerArg {
    Files,
    Packages,
    Macos,
}

impl From<LayerArg> for ApplyLayer {
    fn from(arg: LayerArg) -> ApplyLayer {
        match arg {
            LayerArg::Files => ApplyLayer::Files,
            LayerArg::Packages => ApplyLayer::Packages,
            LayerArg::Macos => ApplyLayer::Macos,
        }
    }
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum PackageArg {
    Brew,
    Mas,
    Mise,
}

impl From<PackageArg> for PackageBackend {
    fn from(arg: PackageArg) -> PackageBackend {
        match arg {
            PackageArg::Brew => PackageBackend::Brew,
            PackageArg::Mas => PackageBackend::Mas,
            PackageArg::Mise => PackageBackend::Mise,
        }
    }
}

fn color() -> bool {
    std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none()
}

fn paint(code: &str, s: &str) -> String {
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

fn print_plan(plan: &Plan, show_ok: bool, all_diffs: bool) {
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

fn print_diff(d: &str) {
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

fn print_report(r: &ApplyReport) {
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

fn print_event(event: ApplyEvent) {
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

fn print_repo(status: &kitout_core::RepoStatus) {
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

fn print_nix(status: &NixStatus) {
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

fn print_switch_plan(plan: &SwitchPlan) {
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

fn prompt(q: &str) -> Result<String> {
    print!("{q} ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim().to_lowercase())
}

fn confirm(q: &str) -> Result<bool> {
    Ok(matches!(
        prompt(&format!("{q} [y/N]"))?.as_str(),
        "y" | "yes"
    ))
}

fn ask_conflict(item: &PlanItem) -> Result<Resolution> {
    let opts = if item.can_adopt {
        "[o]verwrite, [a]dopt, [s]kip, [d]iff"
    } else {
        "[o]verwrite, [s]kip, [d]iff"
    };
    loop {
        match prompt(&format!(
            "{} {}: {opts}?",
            paint("1;35", "conflict"),
            item.target
        ))?
        .as_str()
        {
            "o" | "overwrite" => return Ok(Resolution::Overwrite),
            "a" | "adopt" if item.can_adopt => return Ok(Resolution::Adopt),
            "s" | "skip" | "" => return Ok(Resolution::Skip),
            "d" | "diff" => match &item.diff {
                Some(d) => print_diff(d),
                None => println!("    (no text diff available)"),
            },
            _ => {}
        }
    }
}
