//! Housekeeping for the package backends: `brew update`, `brew upgrade`,
//! `brew doctor`, `brew cleanup`, `mise upgrade`, `mise prune`,
//! `mise cache clear`, `mas upgrade`.
//!
//! These are not part of the plan: they change nothing the repo declares, so
//! they run only when the user asks for them. Everything is delegated to the
//! backend's own command.

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::events::ApplyEvent;
use crate::packages::PackageBackend;
use crate::runner::SystemContext;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "kebab-case")]
pub enum Maintenance {
    BrewUpdate,
    BrewUpgrade,
    BrewDoctor,
    BrewCleanup,
    MiseUpdate,
    MisePrune,
    MiseCacheClear,
    MasUpgrade,
}

/// What the app shows as a button, and the CLI lists in its help.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct MaintenanceInfo {
    pub action: Maintenance,
    pub backend: PackageBackend,
    #[ts(type = "string")]
    pub label: &'static str,
    #[ts(type = "string")]
    pub description: &'static str,
    pub command: String,
}

/// `brew doctor` reports findings with a non-zero exit; that is its answer,
/// not a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum MaintenanceOutcome {
    Done,
    Reported,
}

impl Maintenance {
    pub fn backend(self) -> PackageBackend {
        match self {
            Maintenance::BrewUpdate
            | Maintenance::BrewUpgrade
            | Maintenance::BrewDoctor
            | Maintenance::BrewCleanup => PackageBackend::Brew,
            Maintenance::MiseUpdate | Maintenance::MisePrune | Maintenance::MiseCacheClear => {
                PackageBackend::Mise
            }
            Maintenance::MasUpgrade => PackageBackend::Mas,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Maintenance::BrewUpdate | Maintenance::MiseUpdate => "Update",
            Maintenance::BrewUpgrade | Maintenance::MasUpgrade => "Upgrade",
            Maintenance::BrewDoctor => "Doctor",
            Maintenance::BrewCleanup => "Cleanup",
            Maintenance::MisePrune => "Prune",
            Maintenance::MiseCacheClear => "Clear cache",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Maintenance::BrewUpdate => {
                "Refresh Homebrew and fetch the latest formula and cask definitions."
            }
            Maintenance::BrewUpgrade => {
                "Upgrade installed formulae and casks to their latest versions."
            }
            Maintenance::BrewDoctor => "Check Homebrew for common problems. Changes nothing.",
            Maintenance::BrewCleanup => "Remove stale downloads and old formula versions.",
            Maintenance::MiseUpdate => {
                "Upgrade installed tools to the newest versions their requirements allow."
            }
            Maintenance::MisePrune => "Delete installed tool versions that nothing selects.",
            Maintenance::MiseCacheClear => {
                "Delete mise's cached version lists and release metadata."
            }
            Maintenance::MasUpgrade => "Upgrade installed App Store apps to their latest versions.",
        }
    }

    pub fn command(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Maintenance::BrewUpdate => ("brew", &["update"]),
            Maintenance::BrewUpgrade => ("brew", &["upgrade"]),
            Maintenance::BrewDoctor => ("brew", &["doctor"]),
            Maintenance::BrewCleanup => ("brew", &["cleanup", "--prune=all"]),
            Maintenance::MiseUpdate => ("mise", &["upgrade"]),
            Maintenance::MisePrune => ("mise", &["prune"]),
            Maintenance::MiseCacheClear => ("mise", &["cache", "clear"]),
            Maintenance::MasUpgrade => ("mas", &["upgrade"]),
        }
    }

    fn tolerant(self) -> bool {
        matches!(self, Maintenance::BrewDoctor)
    }

    pub fn info(self) -> MaintenanceInfo {
        let (program, args) = self.command();
        MaintenanceInfo {
            action: self,
            backend: self.backend(),
            label: self.label(),
            description: self.description(),
            command: format!("{program} {}", args.join(" ")),
        }
    }
}

/// The housekeeping a backend offers; empty for backends without any.
pub fn for_backend(backend: PackageBackend) -> Vec<MaintenanceInfo> {
    [
        Maintenance::BrewUpdate,
        Maintenance::BrewUpgrade,
        Maintenance::BrewDoctor,
        Maintenance::BrewCleanup,
        Maintenance::MiseUpdate,
        Maintenance::MisePrune,
        Maintenance::MiseCacheClear,
        Maintenance::MasUpgrade,
    ]
    .into_iter()
    .filter(|action| action.backend() == backend)
    .map(Maintenance::info)
    .collect()
}

/// Runs one housekeeping command, streaming its output.
pub fn run(
    action: Maintenance,
    ctx: &SystemContext,
    on_event: &mut dyn FnMut(ApplyEvent),
) -> Result<MaintenanceOutcome> {
    let (program, args) = action.command();
    if !ctx.exec.available(program) {
        bail!("maintenance: {program} is not on PATH");
    }
    on_event(ApplyEvent::Stage {
        label: action.label().to_string(),
        total: 1,
    });
    on_event(ApplyEvent::Step {
        index: 1,
        text: format!("{program} {}", args.join(" ")),
        command: true,
    });
    let result = ctx.exec.run(program, args, &mut |line| {
        on_event(ApplyEvent::Output {
            stderr: line.stderr,
            text: line.text.to_string(),
        });
    });
    match result {
        Ok(()) => Ok(MaintenanceOutcome::Done),
        Err(_) if action.tolerant() => Ok(MaintenanceOutcome::Reported),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::fake::Fake;
    use std::path::Path;

    fn ctx<'a>(fake: &'a Fake) -> SystemContext<'a> {
        SystemContext {
            home: Path::new("/home/u"),
            exec: fake,
        }
    }

    #[test]
    fn each_backend_lists_its_own_actions() {
        let brew: Vec<_> = for_backend(PackageBackend::Brew)
            .into_iter()
            .map(|info| info.label)
            .collect();
        assert_eq!(brew, ["Update", "Upgrade", "Doctor", "Cleanup"]);
        let mise: Vec<_> = for_backend(PackageBackend::Mise)
            .into_iter()
            .map(|info| info.label)
            .collect();
        assert_eq!(mise, ["Update", "Prune", "Clear cache"]);
        let mas: Vec<_> = for_backend(PackageBackend::Mas)
            .into_iter()
            .map(|info| info.label)
            .collect();
        assert_eq!(mas, ["Upgrade"]);
    }

    #[test]
    fn commands_are_the_backends_own() {
        assert_eq!(Maintenance::BrewUpdate.command(), ("brew", &["update"][..]));
        assert_eq!(
            Maintenance::BrewUpgrade.command(),
            ("brew", &["upgrade"][..])
        );
        assert_eq!(
            Maintenance::BrewCleanup.command(),
            ("brew", &["cleanup", "--prune=all"][..])
        );
        assert_eq!(
            Maintenance::MiseUpdate.command(),
            ("mise", &["upgrade"][..])
        );
        assert_eq!(
            Maintenance::MiseCacheClear.command(),
            ("mise", &["cache", "clear"][..])
        );
        assert_eq!(Maintenance::MasUpgrade.command(), ("mas", &["upgrade"][..]));
    }

    #[test]
    fn a_run_streams_its_command_through_the_executor() {
        let fake = Fake::new(&["brew", "mise"], &[]);
        let mut events = Vec::new();
        run(Maintenance::MisePrune, &ctx(&fake), &mut |event| {
            events.push(event)
        })
        .unwrap();
        assert_eq!(fake.calls(), ["mise prune"]);
        assert!(matches!(events[0], ApplyEvent::Stage { .. }));
        assert!(matches!(&events[1], ApplyEvent::Step { command: true, .. }));
    }

    #[test]
    fn a_missing_tool_is_reported_before_running() {
        let fake = Fake::new(&[], &[]);
        let err = run(Maintenance::BrewDoctor, &ctx(&fake), &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("not on PATH"), "{err}");
        assert!(fake.calls().is_empty());
    }
}
