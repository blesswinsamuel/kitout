//! Exports shared API types from `kitout-core` to `app/src/lib/generated/`
//! via `ts-rs`. Run `cargo test -p kitout-core export_bindings` after changing
//! any derived type.

use std::path::PathBuf;

use ts_rs::{Config, TS};

fn output_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../app/src/lib/generated")
}

#[test]
fn export_bindings() {
    let dir = output_dir();
    std::fs::create_dir_all(&dir).expect("create generated bindings dir");
    let cfg = Config::default().with_out_dir(&dir);

    crate::config::Mode::export_all(&cfg).unwrap();
    crate::config::ProviderApi::export_all(&cfg).unwrap();
    crate::config::Provider::export_all(&cfg).unwrap();
    crate::config::HarnessProvider::export_all(&cfg).unwrap();
    crate::config::Harness::export_all(&cfg).unwrap();
    crate::config::Skills::export_all(&cfg).unwrap();
    crate::config::McpTransport::export_all(&cfg).unwrap();
    crate::config::McpServer::export_all(&cfg).unwrap();
    crate::config::Agents::export_all(&cfg).unwrap();

    crate::merge::MergeFormat::export_all(&cfg).unwrap();
    crate::events::ApplyEvent::export_all(&cfg).unwrap();

    crate::files::Action::export_all(&cfg).unwrap();
    crate::files::Resolution::export_all(&cfg).unwrap();
    crate::files::PlanItem::export_all(&cfg).unwrap();
    crate::files::Plan::export_all(&cfg).unwrap();
    crate::files::Outcome::export_all(&cfg).unwrap();
    crate::files::ApplyResult::export_all(&cfg).unwrap();
    crate::files::ApplyReport::export_all(&cfg).unwrap();

    crate::packages::PackageKind::export_all(&cfg).unwrap();
    crate::packages::PackageBackend::export_all(&cfg).unwrap();
    crate::packages::Upgrade::export_all(&cfg).unwrap();
    crate::packages::PinBump::export_all(&cfg).unwrap();
    crate::packages::PackageItem::export_all(&cfg).unwrap();

    crate::macos::MacosKind::export_all(&cfg).unwrap();
    crate::macos::MacosItem::export_all(&cfg).unwrap();

    crate::doctor::CheckLevel::export_all(&cfg).unwrap();
    crate::doctor::DoctorCheck::export_all(&cfg).unwrap();
    crate::doctor::DoctorReport::export_all(&cfg).unwrap();

    crate::backups::BackupEntry::export_all(&cfg).unwrap();
    crate::backups::BackupSnapshot::export_all(&cfg).unwrap();
    crate::backups::BackupDiff::export_all(&cfg).unwrap();

    crate::provider_check::ProviderTestResult::export_all(&cfg).unwrap();
    crate::provider_check::HarnessPreviewFile::export_all(&cfg).unwrap();
    crate::providers::ExistingProvider::export_all(&cfg).unwrap();

    crate::agents::ModelSlotSpec::export_all(&cfg).unwrap();
    crate::agents::SkillInfo::export_all(&cfg).unwrap();
    crate::agents::ProfileAgents::export_all(&cfg).unwrap();
    crate::agents::KnownHarness::export_all(&cfg).unwrap();
    crate::agents::HarnessEntryState::export_all(&cfg).unwrap();
    crate::agents::HarnessEntry::export_all(&cfg).unwrap();
    crate::agents::ActiveHarness::export_all(&cfg).unwrap();
    crate::agents::AgentsInfo::export_all(&cfg).unwrap();

    crate::mcp_registry::RegistryVariable::export_all(&cfg).unwrap();
    crate::mcp_registry::RegistryPackage::export_all(&cfg).unwrap();
    crate::mcp_registry::RegistryRemote::export_all(&cfg).unwrap();
    crate::mcp_registry::SuggestedMcp::export_all(&cfg).unwrap();
    crate::mcp_registry::RegistryServer::export_all(&cfg).unwrap();
    crate::mcp_registry::SearchResults::export_all(&cfg).unwrap();

    crate::models::CatalogModel::export_all(&cfg).unwrap();
    crate::models::CatalogProvider::export_all(&cfg).unwrap();
    crate::models::Catalog::export_all(&cfg).unwrap();

    crate::skills::LockedSkill::export_all(&cfg).unwrap();
    crate::skills::SkillCheckState::export_all(&cfg).unwrap();
    crate::skills::SkillUpdateStatus::export_all(&cfg).unwrap();
    crate::skills::SkillUpdateState::export_all(&cfg).unwrap();
    crate::skills::SkillUpdateOutcome::export_all(&cfg).unwrap();
    crate::skills::SkillUpdateReport::export_all(&cfg).unwrap();

    crate::secrets::SecretScheme::export_all(&cfg).unwrap();
    crate::secrets::SecretUseKind::export_all(&cfg).unwrap();
    crate::secrets::SecretUse::export_all(&cfg).unwrap();
    crate::secrets::SecretRef::export_all(&cfg).unwrap();

    crate::repo::ChangeKind::export_all(&cfg).unwrap();
    crate::repo::RepoChange::export_all(&cfg).unwrap();
    crate::repo::RepoStatus::export_all(&cfg).unwrap();
    crate::repo::RepoCommit::export_all(&cfg).unwrap();

    crate::ops::MachineInfo::export_all(&cfg).unwrap();
    crate::ops::RepoState::export_all(&cfg).unwrap();

    crate::nix::NixFlavor::export_all(&cfg).unwrap();
    crate::nix::SystemStatus::export_all(&cfg).unwrap();
    crate::nix::Generation::export_all(&cfg).unwrap();
    crate::nix::ProfilePackage::export_all(&cfg).unwrap();
    crate::nix::FlakeInput::export_all(&cfg).unwrap();
    crate::nix::Flake::export_all(&cfg).unwrap();
    crate::nix::NixStatus::export_all(&cfg).unwrap();
    crate::nix::NixAction::export_all(&cfg).unwrap();
    crate::nix::ClosureChangeKind::export_all(&cfg).unwrap();
    crate::nix::ClosureChange::export_all(&cfg).unwrap();
    crate::nix::SwitchPlan::export_all(&cfg).unwrap();

    crate::maintenance::Maintenance::export_all(&cfg).unwrap();
    crate::maintenance::MaintenanceInfo::export_all(&cfg).unwrap();
    crate::maintenance::MaintenanceOutcome::export_all(&cfg).unwrap();

    crate::jobs::JobKind::export_all(&cfg).unwrap();
    crate::jobs::JobStatus::export_all(&cfg).unwrap();
    crate::jobs::JobProgress::export_all(&cfg).unwrap();
    crate::jobs::JobEvent::export_all(&cfg).unwrap();
    crate::jobs::JobRequest::export_all(&cfg).unwrap();
    crate::jobs::JobSnapshot::export_all(&cfg).unwrap();

    crate::ApplyLayer::export_all(&cfg).unwrap();
    crate::HostSummary::export_all(&cfg).unwrap();
    crate::Overview::export_all(&cfg).unwrap();
    crate::machine::RemoteMachine::export_all(&cfg).unwrap();
    crate::rpc::RemoteOverview::export_all(&cfg).unwrap();
    crate::rpc::RemoteStatus::export_all(&cfg).unwrap();
    crate::rpc::RemoteInstallResult::export_all(&cfg).unwrap();
    crate::rpc::RemoteSetupResult::export_all(&cfg).unwrap();
}
