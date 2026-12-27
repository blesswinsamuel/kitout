mod prompt;
mod render;

use prompt::{ask_conflict, confirm, read_secret_value};
use render::{
    paint, print_agents, print_event, print_mcp_search, print_mcp_servers, print_models_provider,
    print_models_providers, print_nix, print_plan, print_repo, print_report, print_secrets,
    print_skill_report, print_skill_statuses, print_switch_plan,
};

use std::collections::BTreeMap;
use std::io::IsTerminal as _;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Result, anyhow, bail};
use clap::{Parser, Subcommand};
use kitout_core::maintenance::{Maintenance, MaintenanceOutcome};
use kitout_core::models::{self, Catalog, CatalogModel, CatalogProvider};
use kitout_core::nix::NixAction;
use kitout_core::packages::{PackageBackend, Upgrade};
use kitout_core::skills::{SkillCheckState, SkillUpdateState};
use kitout_core::{
    Action, ApplyLayer, ApplyReport, Config, Context, Engine, Machine, OperationLock, Outcome,
    Plan, Resolution, paths, repo,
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
    /// Manage remote machines over SSH (`kitout rpc --stdio`)
    Machines {
        #[command(subcommand)]
        action: Option<MachinesCommand>,
    },
    /// Serve kitout's JSON-RPC protocol over stdin/stdout (used by SSH remotes)
    Rpc {
        /// Communicate via newline-delimited JSON over stdin/stdout
        #[arg(long)]
        stdio: bool,
    },
}

#[derive(Subcommand)]
enum MachinesCommand {
    /// List configured remote machines
    List,
    /// Add or update a remote machine
    Add {
        /// Unique friendly name
        name: String,
        /// SSH target (e.g. user@host or ~/.ssh/config alias)
        target: String,
        /// Optional SSH port
        #[arg(long)]
        port: Option<u16>,
        /// Optional path to kitout binary on the remote
        #[arg(long)]
        binary: Option<String>,
    },
    /// Remove a configured remote machine
    Remove {
        /// Machine name
        name: String,
    },
    /// Probe reachability, host id, version, and plan counts over SSH
    Status {
        /// Probe only one named machine (default: all)
        name: Option<String>,
    },
    /// Show the remote machine's plan over SSH
    Plan {
        /// Machine name
        name: String,
        /// Also list items already ok
        #[arg(long)]
        all: bool,
        /// Print diffs for updates as well as conflicts
        #[arg(long)]
        diff: bool,
    },
    /// Apply the remote machine's plan over SSH
    Apply {
        /// Machine name
        name: String,
        /// Apply only these layers (repeatable); default is all
        #[arg(long = "layer", value_enum)]
        layers: Vec<LayerArg>,
        /// Overwrite conflicts remotely (backups are saved on the remote)
        #[arg(long)]
        overwrite: bool,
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
        Command::Rpc { stdio } => {
            if !stdio {
                bail!("rpc: pass --stdio");
            }
            let repo = cli.repo.clone();
            let host = cli.host.clone();
            let stdin = std::io::stdin();
            let stdout = std::io::stdout();
            kitout_core::rpc::serve_stdio(
                || Engine::open(Context::discover(repo.clone(), host.clone())?),
                stdin.lock(),
                stdout.lock(),
            )?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Machines { action } => match action.unwrap_or(MachinesCommand::List) {
            MachinesCommand::List => {
                let remotes = kitout_core::ops::remotes_list()?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&remotes)?);
                } else if remotes.is_empty() {
                    println!(
                        "No remote machines configured. Add one with `kitout machines add <name> <target>`."
                    );
                } else {
                    for r in remotes {
                        let port = r.port.map(|p| format!(":{p}")).unwrap_or_default();
                        let bin = r
                            .binary
                            .as_deref()
                            .map(|b| format!("  ({b})"))
                            .unwrap_or_default();
                        println!("{:<18} {}{}{}", r.name, r.target, port, bin);
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
            MachinesCommand::Add {
                name,
                target,
                port,
                binary,
            } => {
                let remotes = kitout_core::ops::remotes_add(kitout_core::RemoteMachine {
                    name: name.clone(),
                    target: target.clone(),
                    port,
                    binary,
                })?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&remotes)?);
                } else {
                    println!("Saved remote machine {name} ({target}).");
                }
                Ok(ExitCode::SUCCESS)
            }
            MachinesCommand::Remove { name } => {
                let remotes = kitout_core::ops::remotes_remove(&name)?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&remotes)?);
                } else {
                    println!("Removed remote machine {name}.");
                }
                Ok(ExitCode::SUCCESS)
            }
            MachinesCommand::Status { name } => {
                let statuses = kitout_core::ops::remote_status(name.as_deref())?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&statuses)?);
                } else if statuses.is_empty() {
                    println!("No remote machines configured.");
                } else {
                    for s in statuses {
                        if s.reachable {
                            println!(
                                "{:<18} {:<8} host={}  pending={}  conflicts={}  blocked={}",
                                s.name,
                                "online",
                                s.host.as_deref().unwrap_or("-"),
                                s.pending_count,
                                s.conflict_count,
                                s.blocked_count,
                            );
                        } else {
                            println!(
                                "{:<18} {:<8} {}",
                                s.name,
                                "offline",
                                s.error.as_deref().unwrap_or("unreachable")
                            );
                        }
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
            MachinesCommand::Plan { name, all, diff } => {
                let plan = kitout_core::ops::remote_plan(&name)?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&plan)?);
                } else {
                    print_plan(&plan, all, diff);
                }
                Ok(ExitCode::SUCCESS)
            }
            MachinesCommand::Apply {
                name,
                layers,
                overwrite,
            } => {
                let mut resolutions = BTreeMap::new();
                if overwrite {
                    let plan = kitout_core::ops::remote_plan(&name)?;
                    for item in &plan.items {
                        if item.action == Action::Conflict {
                            resolutions.insert(item.id.clone(), Resolution::Overwrite);
                        }
                    }
                }
                let layer_list: Option<Vec<ApplyLayer>> = if layers.is_empty() {
                    None
                } else {
                    Some(layers.into_iter().map(Into::into).collect())
                };
                let report =
                    kitout_core::ops::remote_apply(&name, &resolutions, layer_list.as_deref())?;
                finish(&report, cli.json)
            }
        },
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
