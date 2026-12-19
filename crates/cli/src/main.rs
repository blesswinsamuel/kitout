use std::collections::BTreeMap;
use std::io::{BufRead as _, IsTerminal as _, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use loadout_core::config::Mode;
use loadout_core::macos::MacosKind;
use loadout_core::packages::{PackageBackend, PackageKind};
use loadout_core::{
    Action, ApplyReport, Config, Context, Engine, Machine, Outcome, Plan, PlanItem, Resolution,
    paths, repo,
};

#[derive(Parser)]
#[command(
    name = "loadout",
    version,
    about = "Set up a machine from one repo: dotfiles, packages and AI agents"
)]
struct Cli {
    /// Repo containing loadout.yaml (default: machine.yaml, then LOADOUT_REPO)
    #[arg(long, global = true, env = "LOADOUT_REPO")]
    repo: Option<PathBuf>,
    /// Host to apply (default: machine.yaml, then LOADOUT_HOST)
    #[arg(long, global = true, env = "LOADOUT_HOST")]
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
    },
    /// Show only what differs from the repo
    Status,
    /// List the hosts defined in the repo
    Hosts,
    /// Set this machine's repo and host (stored in machine.yaml)
    Use {
        /// Path to the repo containing loadout.yaml (`~` is expanded)
        #[arg(value_name = "REPO")]
        path: String,
        /// Host name from the repo
        #[arg(value_name = "HOST")]
        name: Option<String>,
    },
    /// Clone a repo that contains loadout.yaml
    Clone {
        /// Git URL to clone
        #[arg(value_name = "URL")]
        url: String,
        /// Where to clone to (default: ~/dotfiles)
        #[arg(value_name = "DIR")]
        dest: Option<String>,
    },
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
                paint("2", &format!("Next: loadout use {} <host>", repo.display()))
            );
            Ok(ExitCode::SUCCESS)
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
        Command::Apply {
            overwrite,
            yes,
            package,
        } => {
            let engine = Engine::open(Context::discover(cli.repo, cli.host)?)?;
            match package {
                Some(backend) => apply_packages(&engine, backend.into(), yes, cli.json),
                None => apply_all(&engine, overwrite, yes, cli.json),
            }
        }
    }
}

/// Everything the repo describes: files, packages and macOS settings.
fn apply_all(engine: &Engine, overwrite: bool, yes: bool, json: bool) -> Result<ExitCode> {
    let plan = engine.plan()?;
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
    finish(&engine.apply(&res)?, json)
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
