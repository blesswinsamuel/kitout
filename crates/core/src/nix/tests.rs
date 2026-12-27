use super::switch::*;
use super::*;
use crate::runner::fake::Fake;

#[test]
fn version_and_generations_are_parsed() {
    assert_eq!(parse_version("nix (Nix) 2.34.8\n"), "2.34.8");
    let generations = parse_generations(
        "   12   2026-09-20 10:00:00\n\
         \x20  13   2026-09-25 14:00:38   (current)\n",
    );
    assert_eq!(generations.len(), 2);
    assert_eq!(generations[1].number, 13);
    assert_eq!(generations[1].date, "2026-09-25 14:00:38");
    assert!(generations[1].current);
    assert!(!generations[0].current);
}

#[test]
fn profile_packages_take_their_version_from_the_store_path() {
    let packages = parse_profile_packages(
        r#"{"elements":{"mutagen":{"active":true,"storePaths":["/nix/store/824ssfapy7c7hv3h2pqg6ssq6sa50qys-mutagen-0.18.1"]},"cloudflared":{"active":false,"storePaths":["/nix/store/x9ajk7bckp8g2wjw6xw61hprp521bckg-cloudflared-2026.9.1"]}}}"#,
    );
    assert_eq!(packages.len(), 2);
    assert_eq!(packages[0].name, "cloudflared");
    assert_eq!(packages[0].version.as_deref(), Some("2026.9.1"));
    assert!(!packages[0].active);
    assert_eq!(packages[1].version.as_deref(), Some("0.18.1"));
}

#[test]
fn profile_packages_tolerate_a_profile_with_no_elements() {
    assert!(parse_profile_packages("{\"elements\":{}}").is_empty());
    assert!(parse_profile_packages("not json").is_empty());
}

#[test]
fn generation_links_are_recognised() {
    assert_eq!(generation_number("system-44-link"), Some(44));
    assert_eq!(generation_number("system-link"), None);
    assert_eq!(generation_number("per-user"), None);
}

#[test]
fn the_closure_size_is_the_last_field() {
    assert_eq!(
        parse_size("/nix/store/abc-darwin-system\t5.6 GiB\n").as_deref(),
        Some("5.6 GiB")
    );
}

#[test]
fn a_flake_lock_yields_its_inputs() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("flake.lock"),
        r#"{"nodes":{"root":{"inputs":{}},"nixpkgs":{"locked":{"lastModified":1792737899,"rev":"abc123","owner":"NixOS","repo":"nixpkgs","type":"github"}},"some":{"locked":{"url":"path:/nix/store/x","type":"path"}}}}"#,
    )
    .unwrap();
    let flake = flake(dir.path()).unwrap();
    assert_eq!(flake.inputs.len(), 2);
    assert_eq!(flake.inputs[0].name, "nixpkgs");
    assert_eq!(flake.inputs[0].source, "github:NixOS/nixpkgs");
    assert_eq!(flake.inputs[0].rev.as_deref(), Some("abc123"));
    assert_eq!(flake.inputs[1].source, "path:/nix/store/x");
}

#[test]
fn a_repo_without_a_flake_has_no_flake() {
    let dir = tempfile::tempdir().unwrap();
    assert!(flake(dir.path()).is_none());
}

#[test]
fn status_reads_the_version_and_flavor_without_touching_the_system() {
    let fake = Fake::new(
        &["nix", "nix-env", "darwin-rebuild"],
        &[
            ("nix --version", "nix (Nix) 2.34.8\n"),
            (
                "nix-env --list-generations",
                "  13  2026-09-25 14:00:38  (current)\n",
            ),
            ("nix profile list --json", "{\"elements\":{}}"),
            (
                "nix path-info -Sh /run/current-system",
                "/nix/store/x\t5.6 GiB\n",
            ),
        ],
    );
    let ctx = SystemContext {
        home: Path::new("/home/u"),
        exec: &fake,
    };
    let repo = tempfile::tempdir().unwrap();
    let status = status(&ctx, repo.path()).unwrap();
    assert!(status.installed);
    assert_eq!(status.version.as_deref(), Some("2.34.8"));
    assert_eq!(status.flavor, NixFlavor::Darwin);
    assert_eq!(status.generations.len(), 1);
}

#[test]
fn status_on_a_machine_without_nix_runs_nothing() {
    let fake = Fake::new(&[], &[]);
    let ctx = SystemContext {
        home: Path::new("/home/u"),
        exec: &fake,
    };
    let repo = tempfile::tempdir().unwrap();
    let status = status(&ctx, repo.path()).unwrap();
    assert!(!status.installed);
    assert!(status.version.is_none());
    assert!(status.packages.is_empty());
    assert!(status.generations.is_empty());
}

#[test]
fn maintenance_commands_stream_through_the_executor() {
    let fake = Fake::new(&["nix", "nix-env"], &[]);
    let ctx = SystemContext {
        home: Path::new("/home/u"),
        exec: &fake,
    };
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("flake.nix"), "{ }\n").unwrap();
    let mut events = 0;
    run(NixAction::CollectGarbage, &ctx, repo.path(), &mut |_| {
        events += 1
    })
    .unwrap();
    run(NixAction::WipeGenerations, &ctx, repo.path(), &mut |_| {
        events += 1
    })
    .unwrap();
    run(NixAction::UpdateFlake, &ctx, repo.path(), &mut |_| {
        events += 1
    })
    .unwrap();
    assert_eq!(
        fake.calls(),
        vec![
            "nix store gc".to_string(),
            "nix-env --delete-generations old".to_string(),
            format!("nix flake update --flake {}", repo.path().display()),
        ]
    );
    assert_eq!(events, 6);
}

#[test]
fn updating_the_flake_needs_a_flake() {
    let fake = Fake::new(&["nix"], &[]);
    let ctx = SystemContext {
        home: Path::new("/home/u"),
        exec: &fake,
    };
    let repo = tempfile::tempdir().unwrap();
    let err = run(NixAction::UpdateFlake, &ctx, repo.path(), &mut |_| {}).unwrap_err();
    assert!(err.to_string().contains("no flake.nix"), "{err}");
    assert!(fake.calls().is_empty());
}

#[test]
fn a_missing_nix_is_reported_before_running() {
    let fake = Fake::new(&[], &[]);
    let ctx = SystemContext {
        home: Path::new("/home/u"),
        exec: &fake,
    };
    let repo = tempfile::tempdir().unwrap();
    let err = run(NixAction::CollectGarbage, &ctx, repo.path(), &mut |_| {}).unwrap_err();
    assert!(err.to_string().contains("not on PATH"), "{err}");
    assert!(fake.calls().is_empty());
}

#[test]
fn closure_diffs_are_parsed_without_colours() {
    let changes = parse_diff_closures(
        "\x1b[32;1madded: ∅ → 1.2.3, 4.6 MiB\x1b[0m\n\
         removed: 1.0 → ∅, -2.8 MiB\n\
         upgraded: 5.2p15 → 5.2p32, +20.1 KiB\n\
         rebuilt: 1.0 (same version), 1.0\n\
         brotli: 125.2 KiB\n\
         brotli2: -125.2 KiB\n\
         eps: ∅ → ε, 28.8 KiB\n\
         warning: Git tree '/x' is dirty\n\
         not a diff line\n",
    );
    assert_eq!(
        changes,
        vec![
            ClosureChange {
                name: "added".into(),
                from: None,
                to: Some("1.2.3".into()),
                kind: ClosureChangeKind::Added,
                size_delta: Some("+4.6 MiB".into()),
            },
            ClosureChange {
                name: "removed".into(),
                from: Some("1.0".into()),
                to: None,
                kind: ClosureChangeKind::Removed,
                size_delta: Some("-2.8 MiB".into()),
            },
            ClosureChange {
                name: "upgraded".into(),
                from: Some("5.2p15".into()),
                to: Some("5.2p32".into()),
                kind: ClosureChangeKind::Changed,
                size_delta: Some("+20.1 KiB".into()),
            },
            ClosureChange {
                name: "brotli".into(),
                from: None,
                to: None,
                kind: ClosureChangeKind::Changed,
                size_delta: Some("+125.2 KiB".into()),
            },
            ClosureChange {
                name: "brotli2".into(),
                from: None,
                to: None,
                kind: ClosureChangeKind::Changed,
                size_delta: Some("-125.2 KiB".into()),
            },
            ClosureChange {
                name: "eps".into(),
                from: None,
                to: Some("ε".into()),
                kind: ClosureChangeKind::Added,
                size_delta: Some("+28.8 KiB".into()),
            },
        ]
    );
}

#[test]
fn untracked_files_get_a_warning() {
    assert_eq!(untracked_warning(" M flake.nix\n"), None);
    let one = untracked_warning("?? nix/new.nix\n").unwrap();
    assert!(one.contains("1 untracked file"), "{one}");
    assert!(one.contains("git add"), "{one}");
    let two = untracked_warning("?? a\n?? b\n").unwrap();
    assert!(two.contains("2 untracked files"), "{two}");
    assert!(two.contains("are ignored"), "{two}");
}

#[test]
fn the_flake_output_names_follow_the_flavor() {
    assert_eq!(
        system_attr(NixFlavor::Darwin, "mac").unwrap(),
        "darwinConfigurations.mac.system"
    );
    assert_eq!(
        system_attr(NixFlavor::Nixos, "box").unwrap(),
        "nixosConfigurations.box.config.system.build.toplevel"
    );
    assert!(system_attr(NixFlavor::Nix, "mac").is_err());
    assert_eq!(flake_host("host", None), "host");
    assert_eq!(flake_host("host", Some(" macbook ")), "macbook");
    assert_eq!(flake_host("host", Some("  ")), "host");
    let (program, args) = switch_command(NixFlavor::Darwin, "/r#mac");
    assert_eq!(program, "sudo");
    assert_eq!(args, ["darwin-rebuild", "switch", "--flake", "/r#mac"]);
    let (program, args) = switch_command(NixFlavor::Nixos, "/r#box");
    assert_eq!(program, "sudo");
    assert_eq!(args, ["nixos-rebuild", "switch", "--flake", "/r#box"]);
}

fn switch_fixture(lines: &[&str]) -> (tempfile::TempDir, Fake, String, String) {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("flake.nix"), "{ }\n").unwrap();
    let target = "/nix/store/new-system".to_string();
    let current = "/nix/store/old-system".to_string();
    let target_ref = format!("{}#darwinConfigurations.mac.system", repo.path().display());
    let mut fake = Fake::new(
        &["nix", "darwin-rebuild"],
        &[
            (
                &format!("nix path-info -Sh {current}"),
                "/nix/store/old\t5.6 GiB\n",
            ),
            (
                &format!("nix path-info -Sh {target}"),
                "/nix/store/new\t6.1 GiB\n",
            ),
        ],
    )
    .with_lines(
        "nix",
        &["build", "--no-link", "--print-out-paths", &target_ref],
        &[&target],
    );
    if !lines.is_empty() {
        fake = fake.with_lines("nix", &["store", "diff-closures", &current, &target], lines);
    }
    (repo, fake, current, target)
}

#[test]
fn a_switch_plan_builds_and_diffs_against_the_running_system() {
    let (repo, fake, current, target) = switch_fixture(&[
        "hello: ∅ → 2.12.1, 1.5 MiB",
        "bash: 5.2p15 → 5.2p32, +20.1 KiB",
    ]);
    let ctx = SystemContext {
        home: Path::new("/home/u"),
        exec: &fake,
    };
    let mut events = Vec::new();
    let plan = plan_switch_with(
        &ctx,
        repo.path(),
        "laptop",
        Some("mac"),
        Some(&current),
        &mut |event| events.push(event),
    )
    .unwrap();
    assert_eq!(plan.flavor, NixFlavor::Darwin);
    assert_eq!(plan.host, "mac");
    assert_eq!(plan.flake, format!("{}#mac", repo.path().display()));
    assert_eq!(
        plan.command,
        format!(
            "sudo darwin-rebuild switch --flake {}#mac",
            repo.path().display()
        )
    );
    assert_eq!(plan.target, target);
    assert!(!plan.up_to_date);
    assert_eq!(plan.size_before.as_deref(), Some("5.6 GiB"));
    assert_eq!(plan.size_after.as_deref(), Some("6.1 GiB"));
    assert_eq!(plan.changes.len(), 2);
    assert_eq!(plan.changes[0].kind, ClosureChangeKind::Added);
    assert_eq!(plan.changes[1].kind, ClosureChangeKind::Changed);
    assert_eq!(plan.fingerprint.len(), 64);
    assert!(events.iter().any(|e| matches!(e, ApplyEvent::Stage { .. })));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ApplyEvent::Output { .. }))
    );

    // The fingerprint follows the flake's contents.
    std::fs::write(repo.path().join("flake.nix"), "{ description = \"x\"; }\n").unwrap();
    let again = plan_switch_with(
        &ctx,
        repo.path(),
        "laptop",
        Some("mac"),
        Some(&current),
        &mut |_| {},
    )
    .unwrap();
    assert_ne!(again.fingerprint, plan.fingerprint);
}

#[test]
fn a_plan_that_matches_the_running_system_is_up_to_date() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("flake.nix"), "{ }\n").unwrap();
    let target = "/nix/store/same-system";
    let target_ref = format!(
        "{}#darwinConfigurations.laptop.system",
        repo.path().display()
    );
    let fake = Fake::new(
        &["nix", "darwin-rebuild"],
        &[(
            &format!("nix path-info -Sh {target}"),
            "/nix/store/x\t5 GiB\n",
        )],
    )
    .with_lines(
        "nix",
        &["build", "--no-link", "--print-out-paths", &target_ref],
        &[target],
    );
    let ctx = SystemContext {
        home: Path::new("/home/u"),
        exec: &fake,
    };
    let plan =
        plan_switch_with(&ctx, repo.path(), "laptop", None, Some(target), &mut |_| {}).unwrap();
    assert!(plan.up_to_date);
    assert!(plan.changes.is_empty());
    assert!(
        !fake
            .calls()
            .iter()
            .any(|call| call.contains("diff-closures"))
    );
}

#[test]
fn a_switch_runs_the_rebuild_only_for_the_previewed_repo_state() {
    let (repo, fake, current, _) = switch_fixture(&["hello: ∅ → 2.12.1, 1.5 MiB"]);
    let ctx = SystemContext {
        home: Path::new("/home/u"),
        exec: &fake,
    };
    let plan = plan_switch_with(
        &ctx,
        repo.path(),
        "laptop",
        Some("mac"),
        Some(&current),
        &mut |_| {},
    )
    .unwrap();

    let err = switch_system(
        &ctx,
        repo.path(),
        "laptop",
        Some("mac"),
        "stale",
        &mut |_| {},
    )
    .unwrap_err();
    assert!(err.to_string().contains("repo changed"), "{err}");
    assert!(
        !fake
            .calls()
            .iter()
            .any(|call| call.starts_with("sudo darwin-rebuild"))
    );

    switch_system(
        &ctx,
        repo.path(),
        "laptop",
        Some("mac"),
        &plan.fingerprint,
        &mut |_| {},
    )
    .unwrap();
    let want = format!(
        "sudo darwin-rebuild switch --flake {}#mac",
        repo.path().display()
    );
    assert!(fake.calls().contains(&want), "{:?}", fake.calls());
}

#[test]
fn a_machine_without_a_system_profile_cannot_plan_a_switch() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("flake.nix"), "{ }\n").unwrap();
    let fake = Fake::new(&["nix"], &[]);
    let ctx = SystemContext {
        home: Path::new("/home/u"),
        exec: &fake,
    };
    let err = plan_switch_with(&ctx, repo.path(), "laptop", None, None, &mut |_| {}).unwrap_err();
    assert!(err.to_string().starts_with("nix:"), "{err}");
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());
}
