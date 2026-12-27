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
    crate::ApplyLayer::export_all(&cfg).unwrap();
    crate::HostSummary::export_all(&cfg).unwrap();
    crate::Overview::export_all(&cfg).unwrap();
    crate::machine::RemoteMachine::export_all(&cfg).unwrap();
    crate::rpc::RemoteOverview::export_all(&cfg).unwrap();
    crate::rpc::RemoteStatus::export_all(&cfg).unwrap();
}
