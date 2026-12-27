//! Clap argument definitions for the `kitout` CLI.

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use kitout_core::ApplyLayer;
use kitout_core::maintenance::Maintenance;
use kitout_core::packages::PackageBackend;

#[derive(Parser)]
#[command(
    name = "kitout",
    version,
    about = "Set up a machine from one repo: dotfiles, packages and AI agents"
)]
pub(crate) struct Cli {
    /// Repo containing kitout.yaml (default: machine.yaml, then KITOUT_REPO)
    #[arg(long, global = true, env = "KITOUT_REPO")]
    pub(crate) repo: Option<PathBuf>,
    /// Host to apply (default: machine.yaml, then KITOUT_HOST)
    #[arg(long, global = true, env = "KITOUT_HOST")]
    pub(crate) host: Option<String>,
    /// Output JSON instead of text
    #[arg(long, global = true)]
    pub(crate) json: bool,
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Subcommand)]
pub(crate) enum Command {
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
pub(crate) enum MachinesCommand {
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
    /// Install or upgrade the kitout CLI binary on the remote over SSH (latest release)
    Install {
        /// Machine name
        name: String,
    },
    /// Clone this machine's repo on the remote (if needed) and run `kitout use`
    Setup {
        /// Machine name
        name: String,
        /// Host id from kitout.yaml
        host: String,
        /// Optional destination path on the remote (default: ~/<repo-dir-name>)
        #[arg(long)]
        dest: Option<String>,
        /// Optional git remote URL override (default: local repo's origin URL)
        #[arg(long)]
        repo_url: Option<String>,
    },
}

#[derive(Subcommand)]
pub(crate) enum RepoCommand {
    /// Show branch, remote sync state and uncommitted changes
    Status,
}

#[derive(Subcommand)]
pub(crate) enum AgentsCommand {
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
pub(crate) enum BackupsCommand {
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
pub(crate) enum SkillsCommand {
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
pub(crate) enum SecretCommand {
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
pub(crate) enum NixCommand {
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
pub(crate) enum ModelsCommand {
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
pub(crate) enum McpCommand {
    /// Search the official MCP registry
    Search {
        /// What to search for; empty lists the registry's first page
        #[arg(value_name = "QUERY", default_value = "")]
        query: String,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum MaintainArg {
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

#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum LayerArg {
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
pub(crate) enum PackageArg {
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
