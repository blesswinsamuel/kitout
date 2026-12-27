use super::*;
use crate::runner::fake::Fake;
use std::path::Path;

fn ctx<'a>(fake: &'a Fake) -> SystemContext<'a> {
    SystemContext {
        home: Path::new("/home/u"),
        exec: fake,
    }
}

fn packages(yaml: &str) -> Packages {
    let p: Packages = serde_yaml_ng::from_str(yaml).unwrap();
    p
}

#[test]
fn merge_unions_lists_and_layers_mise() {
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages("brew: { formulae: [jq, jq, rg], casks: [zen] }"),
        "base",
    );
    merge(
        &mut desired,
        &packages("brew: { formulae: [rg, fd] }\nmise: { tools: { bun: latest } }"),
        "work",
    );
    merge(
        &mut desired,
        &packages("mise: { tools: { node: '20' } }"),
        "extra",
    );
    let names: Vec<_> = desired
        .brew
        .formulae
        .iter()
        .map(|n| n.name.as_str())
        .collect();
    assert_eq!(names, ["jq", "rg", "fd"]);
    assert_eq!(desired.brew.formulae[0].profile, "base");
    assert_eq!(desired.brew.casks.len(), 1);
    let mise = desired.mise.unwrap();
    assert_eq!(mise.profile, "extra");
    assert_eq!(mise.tool_profiles["bun"], "work");
    assert_eq!(mise.tool_profiles["node"], "extra");
}

#[test]
fn mise_toml_quotes_keys_and_keeps_inline_tables() {
    let mise: Mise = serde_yaml_ng::from_str(
        "tools:\n  bun: latest\n  \"github:x/y\": latest\n  opencode: { version: latest, allow_builds: [\"@opencode/cli\"] }\nsettings:\n  use_versions_host: true\nenv:\n  \"_.path\": [\"$HOME/go/bin\"]\n  GOBIN: $HOME/go/bin\n",
    )
    .unwrap();
    let text = mise_toml(&mise).unwrap();
    assert_eq!(
        text,
        "[tools]\n\
         bun = \"latest\"\n\
         \"github:x/y\" = \"latest\"\n\
         opencode = { version = \"latest\", allow_builds = [\"@opencode/cli\"] }\n\
         \n[settings]\nuse_versions_host = true\n\
         \n[env]\nGOBIN = \"$HOME/go/bin\"\n_.path = [\"$HOME/go/bin\"]\n"
    );
}

#[test]
fn plan_reports_missing_present_and_blocked() {
    let fake = Fake::new(
        &["brew", "mas", "mise"],
        &[
            ("brew tap", "homebrew/services\n"),
            ("brew list --formula", "jq\n"),
            ("brew list --cask", ""),
            ("mas list", "497799835 Xcode (15.0)\n"),
            (
                "mise ls --json --installed --global",
                r#"{"bun":[{"version":"1.1.0","installed":true}],"rust":[{"version":"1.80.0","installed":true}]}"#,
            ),
        ],
    );
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages(
            "brew: { taps: [homebrew/cask], formulae: [jq, rg], casks: [zen], mas: [497799835, 12345] }\n\
             mise: { tools: { bun: latest, rust: '1.83' } }",
        ),
        "p",
    );
    let items = plan(&desired, &ctx(&fake)).unwrap();
    let action = |id: &str| items.iter().find(|i| i.id == id).unwrap().action;
    assert_eq!(action("tap:homebrew/cask"), Action::Create);
    assert_eq!(action("formula:jq"), Action::Ok);
    assert_eq!(action("formula:rg"), Action::Create);
    assert_eq!(action("cask:zen"), Action::Create);
    assert_eq!(action("mas:497799835"), Action::Ok);
    assert_eq!(action("mas:12345"), Action::Create);
    assert_eq!(action("mise:bun"), Action::Ok);
    assert_eq!(action("mise:rust"), Action::Update);
}

#[test]
fn missing_binaries_block_instead_of_failing() {
    let fake = Fake::new(&[], &[]);
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages("brew: { formulae: [jq] }\nmise: { tools: { bun: latest } }"),
        "p",
    );
    let items = plan(&desired, &ctx(&fake)).unwrap();
    assert!(
        items.iter().all(|i| i.action == Action::Blocked),
        "{items:?}"
    );
    assert!(fake.calls().is_empty());
}

#[test]
fn prune_removes_what_is_no_longer_listed() {
    let fake = Fake::new(
        &["brew"],
        &[
            ("brew tap", ""),
            ("brew list --formula", "jq\nrg\nfd\n"),
            ("brew list --cask", ""),
            ("brew list --installed-on-request", "jq\nrg\nfd\n"),
            ("brew leaves", "jq\nrg\nfd\n"),
        ],
    );
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages("prune: true\nbrew: { formulae: [jq] }"),
        "p",
    );
    let items = plan(&desired, &ctx(&fake)).unwrap();
    let removed: Vec<_> = items
        .iter()
        .filter(|i| i.action == Action::Remove)
        .map(|i| i.name.as_str())
        .collect();
    assert_eq!(removed, ["fd", "rg"]);
}

#[test]
fn prune_skips_dependencies_and_required_tools() {
    let fake = Fake::new(
        &["brew"],
        &[
            ("brew tap", ""),
            // `fd` and `libpng` are installed but as dependencies.
            ("brew list --formula", "jq\nrg\nfd\nlibpng\nmise\n"),
            ("brew list --cask", ""),
            ("brew list --installed-on-request", "jq\nrg\nfd\nmise\n"),
            ("brew leaves", "jq\nrg\nmise\n"),
        ],
    );
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages("prune: true\nbrew: { formulae: [jq] }"),
        "p",
    );
    let items = plan(&desired, &ctx(&fake)).unwrap();
    let removed: Vec<_> = items
        .iter()
        .filter(|i| i.action == Action::Remove)
        .map(|i| i.name.as_str())
        .collect();
    assert_eq!(removed, ["rg"]);
}

#[test]
fn mas_items_carry_app_name_and_version() {
    let fake = Fake::new(
        &["mas"],
        &[(
            "mas list",
            "497799835 Xcode (15.0)\n\
             1320661439 Microsoft Remote Desktop (10.9.6)\n\
             12345 NoVersion\n",
        )],
    );
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages("brew: { mas: [497799835, 1320661439, 999] }"),
        "p",
    );
    let items = plan(&desired, &ctx(&fake)).unwrap();
    let find = |id: &str| items.iter().find(|i| i.id == id).unwrap();
    assert_eq!(find("mas:497799835").display_name.as_deref(), Some("Xcode"));
    assert_eq!(find("mas:497799835").version.as_deref(), Some("15.0"));
    assert_eq!(
        find("mas:1320661439").display_name.as_deref(),
        Some("Microsoft Remote Desktop")
    );
    assert_eq!(find("mas:12345").display_name.as_deref(), Some("NoVersion"));
    assert_eq!(find("mas:12345").version, None);
    // Declared but not installed: `mas list` has no name to offer.
    assert_eq!(find("mas:999").display_name, None);
}

#[test]
fn prune_uninstalls_mas_apps() {
    let fake = Fake::new(
        &["mas"],
        &[("mas list", "497799835 Xcode (15.0)\n12345 Old (1.0)\n")],
    );
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages("prune: true\nbrew: { mas: [497799835] }"),
        "p",
    );
    let items = plan(&desired, &ctx(&fake)).unwrap();
    let removed: Vec<_> = items
        .iter()
        .filter(|i| i.action == Action::Remove)
        .collect();
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0].name, "12345");
    assert_eq!(removed[0].display_name.as_deref(), Some("Old"));
    assert_eq!(removed[0].version.as_deref(), Some("1.0"));

    let report = apply(&desired, &ctx(&fake), None, &mut |_| {}).unwrap();
    assert!(
        report
            .iter()
            .any(|r| r.id == "mas:12345" && r.outcome == Outcome::Applied)
    );
    assert!(fake.calls().iter().any(|c| c == "mas uninstall 12345"));
}

#[test]
fn mise_prune_runs_before_install() {
    let fake = Fake::new(
        &["mise"],
        &[(
            "mise ls --json --installed --global",
            r#"{"github:can1357/oh-my-pi":[{"version":"18.16.0","installed":true}]}"#,
        )],
    );
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages("prune: true\nmise: { tools: { oh-my-pi: latest } }"),
        "p",
    );
    apply(&desired, &ctx(&fake), None, &mut |_| {}).unwrap();
    let calls = fake.calls();
    let remove = calls
        .iter()
        .position(|c| c == "mise uninstall github:can1357/oh-my-pi@18.16.0")
        .expect("remove");
    let install = calls
        .iter()
        .position(|c| c == "mise install oh-my-pi@latest")
        .expect("install");
    assert!(remove < install, "{calls:?}");
}

#[test]
fn apply_scopes_to_one_backend() {
    let fake = Fake::new(
        &["brew", "mas", "mise"],
        &[
            ("brew tap", ""),
            ("brew list --formula", ""),
            ("brew list --cask", ""),
            ("mas list", ""),
            ("mise ls --json --installed --global", "{}"),
        ],
    );
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages(
            "brew: { formulae: [jq], mas: [497799835] }\n\
             mise: { tools: { bun: latest } }",
        ),
        "p",
    );
    let report = apply(
        &desired,
        &ctx(&fake),
        Some(PackageBackend::Mas),
        &mut |_| {},
    )
    .unwrap();
    let ids: Vec<_> = report.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["mas:497799835"]);
    assert_eq!(report[0].outcome, Outcome::Applied);
    let calls = fake.calls();
    assert!(calls.iter().any(|c| c == "mas install 497799835"));
    assert!(
        !calls
            .iter()
            .any(|c| c.starts_with("brew install") || c.starts_with("mise install")),
        "{calls:?}"
    );
}

#[test]
fn apply_batches_per_kind_in_order() {
    let fake = Fake::new(
        &["brew", "mise"],
        &[
            ("brew tap", ""),
            ("brew list --formula", ""),
            ("brew list --cask", ""),
            ("mise ls --json --installed --global", "{}"),
        ],
    );
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages(
            "brew: { taps: [homebrew/services], formulae: [jq, rg], casks: [zen] }\n\
             mise: { tools: { bun: latest } }",
        ),
        "p",
    );
    let report = apply(&desired, &ctx(&fake), None, &mut |_| {}).unwrap();
    assert_eq!(
        report
            .iter()
            .filter(|r| r.outcome == Outcome::Applied)
            .count(),
        5
    );
    let calls = fake.calls();
    let runs: Vec<_> = calls
        .iter()
        .filter(|c| {
            c.starts_with("brew tap ")
                || c.starts_with("brew install")
                || c.starts_with("mise install")
        })
        .cloned()
        .collect();
    assert_eq!(
        runs,
        [
            "brew tap homebrew/services",
            "brew install jq rg",
            "brew install --cask zen",
            "mise install bun@latest",
        ]
    );
}

#[test]
fn brew_items_report_newer_versions() {
    let fake = Fake::new(
        &["brew"],
        &[
            ("brew tap", ""),
            ("brew list --formula", "jq\nrg\n"),
            ("brew list --cask", "zen\n"),
            (
                "brew outdated --json=v2",
                r#"{
                    "formulae": [{"name": "jq", "installed_versions": ["1.7"], "current_version": "1.7.1"}],
                    "casks": [{"name": "zen", "installed_versions": ["1.0"], "current_version": "1.1"}]
                }"#,
            ),
        ],
    );
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages("brew: { formulae: [jq, rg], casks: [zen] }"),
        "p",
    );
    let items = plan(&desired, &ctx(&fake)).unwrap();
    let find = |id: &str| items.iter().find(|i| i.id == id).unwrap();
    assert_eq!(find("formula:jq").version.as_deref(), Some("1.7"));
    assert_eq!(find("formula:jq").latest.as_deref(), Some("1.7.1"));
    assert_eq!(find("formula:jq").action, Action::Ok);
    assert_eq!(find("formula:rg").latest, None);
    assert_eq!(find("cask:zen").version.as_deref(), Some("1.0"));
    assert_eq!(find("cask:zen").latest.as_deref(), Some("1.1"));
}

#[test]
fn mise_items_report_newer_versions() {
    let fake = Fake::new(
        &["mise"],
        &[
            (
                "mise ls --json --installed --global",
                r#"{"bun":[{"version":"1.1.0","installed":true}],"air":[{"version":"1.67.4","installed":true}]}"#,
            ),
            (
                "mise outdated --json --bump",
                r#"{
                    "bun": {"current": "1.1.0", "latest": "1.2.0"},
                    "air": {"current": "1.67.4", "latest": "1.67.4"}
                }"#,
            ),
        ],
    );
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages("mise: { tools: { bun: latest, air: latest } }"),
        "p",
    );
    let items = plan(&desired, &ctx(&fake)).unwrap();
    let find = |id: &str| items.iter().find(|i| i.id == id).unwrap();
    assert_eq!(find("mise:bun").version.as_deref(), Some("1.1.0"));
    assert_eq!(find("mise:bun").latest.as_deref(), Some("1.2.0"));
    assert_eq!(find("mise:air").latest, None);
}

#[test]
fn apply_reports_each_step_and_its_command() {
    let fake = Fake::new(
        &["brew", "mise"],
        &[
            ("brew tap", ""),
            ("brew list --formula", ""),
            ("brew list --cask", ""),
            ("mise ls --json --installed --global", "{}"),
        ],
    );
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages("brew: { formulae: [jq, rg] }\nmise: { tools: { bun: latest } }"),
        "p",
    );
    let mut steps = Vec::new();
    let mut total = 0;
    let mut label = String::new();
    let mut commands = Vec::new();
    apply(&desired, &ctx(&fake), None, &mut |event| match event {
        ApplyEvent::Stage {
            label: stage,
            total: n,
        } => {
            label = stage;
            total = n;
        }
        ApplyEvent::Step {
            index,
            text,
            command: _,
        } => {
            steps.push(index);
            commands.push(text);
        }
        ApplyEvent::Output { .. } => {}
    })
    .unwrap();
    assert_eq!(label, "Packages");
    assert_eq!(total, 2);
    assert_eq!(steps, [1, 2]);
    assert_eq!(commands, ["brew install jq rg", "mise install bun@latest"]);
}

#[test]
fn mas_items_report_newer_versions_with_upgrade_command() {
    let fake = Fake::new(
        &["mas"],
        &[
            (
                "mas list",
                "497799835 Xcode (15.0)\n1320661439 Microsoft Remote Desktop (10.9.6)\n",
            ),
            (
                "mas outdated --json",
                "{\"adamID\":497799835,\"name\":\"Xcode\",\"version\":\"15.0\",\"newVersion\":\"15.4\"}\n\
                 {\"adamID\":\"1320661439\",\"name\":\"Microsoft Remote Desktop\",\"version\":\"10.9.6\",\"newVersion\":\"10.9.7\"}\n",
            ),
        ],
    );
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages("brew: { mas: [497799835, 1320661439, 999] }"),
        "p",
    );
    let items = plan(&desired, &ctx(&fake)).unwrap();
    let find = |id: &str| items.iter().find(|i| i.id == id).unwrap();
    assert_eq!(find("mas:497799835").latest.as_deref(), Some("15.4"));
    assert_eq!(
        find("mas:497799835").upgrade,
        Some(Upgrade::Run {
            command: "mas upgrade 497799835".into()
        })
    );
    assert_eq!(find("mas:1320661439").latest.as_deref(), Some("10.9.7"));
    assert_eq!(find("mas:999").latest, None);
    assert_eq!(find("mas:999").upgrade, None);
}

#[test]
fn upgrade_hints_follow_the_backend_and_mise_pin() {
    let fake = Fake::new(
        &["brew", "mise"],
        &[
            ("brew tap", ""),
            ("brew list --formula", "jq\nrg\n"),
            ("brew list --cask", "zen\n"),
            (
                "brew outdated --json=v2",
                r#"{
                    "formulae": [{"name": "jq", "installed_versions": ["1.7"], "current_version": "1.7.1"}],
                    "casks": [{"name": "zen", "installed_versions": ["1.0"], "current_version": "1.1"}]
                }"#,
            ),
            (
                "mise ls --json --installed --global",
                r#"{
                    "bun": [{"version": "1.1.0", "installed": true}],
                    "node": [{"version": "20.1.0", "installed": true}],
                    "go": [{"version": "1.22.1", "installed": true}]
                }"#,
            ),
            (
                "mise outdated --json --bump",
                r#"{
                    "bun": {"current": "1.1.0", "latest": "1.2.0"},
                    "node": {"current": "20.1.0", "latest": "24.1.0"},
                    "go": {"current": "1.22.1", "latest": "1.22.9"}
                }"#,
            ),
        ],
    );
    let mut desired = Desired::default();
    merge(
        &mut desired,
        &packages(
            "brew: { formulae: [jq, rg], casks: [zen] }\n\
             mise: { tools: { bun: latest, node: '20', go: '1.22' } }",
        ),
        "p",
    );
    let items = plan(&desired, &ctx(&fake)).unwrap();
    let find = |id: &str| items.iter().find(|i| i.id == id).unwrap();
    assert_eq!(
        find("formula:jq").upgrade,
        Some(Upgrade::Run {
            command: "brew upgrade jq".into()
        })
    );
    assert_eq!(find("formula:rg").upgrade, None);
    assert_eq!(
        find("cask:zen").upgrade,
        Some(Upgrade::Run {
            command: "brew upgrade --cask zen".into()
        })
    );
    assert_eq!(
        find("mise:bun").upgrade,
        Some(Upgrade::Run {
            command: "mise upgrade bun".into()
        })
    );
    assert_eq!(
        find("mise:go").upgrade,
        Some(Upgrade::Run {
            command: "mise upgrade go".into()
        })
    );
    assert_eq!(
        find("mise:node").upgrade,
        Some(Upgrade::Pin {
            version: "24.1.0".into()
        })
    );
    assert_eq!(
        serde_json::to_value(find("mise:node").upgrade.as_ref().unwrap()).unwrap(),
        serde_json::json!({ "kind": "pin", "version": "24.1.0" })
    );
    assert_eq!(
        serde_json::to_value(find("formula:jq").upgrade.as_ref().unwrap()).unwrap(),
        serde_json::json!({ "kind": "run", "command": "brew upgrade jq" })
    );
}

#[test]
fn upgrade_runs_the_backends_own_command() {
    let fake = Fake::new(&["brew", "mas", "mise"], &[]).with_lines(
        "brew",
        &["upgrade", "jq"],
        &["upgraded"],
    );
    let mut events = Vec::new();
    packages_upgrade(&fake, PackageKind::Formula, "jq", &mut events);
    packages_upgrade(&fake, PackageKind::Cask, "zen", &mut events);
    packages_upgrade(&fake, PackageKind::Mas, "497799835", &mut events);
    packages_upgrade(&fake, PackageKind::Mise, "node", &mut events);
    assert_eq!(
        fake.calls(),
        [
            "brew upgrade jq",
            "brew upgrade --cask zen",
            "mas upgrade 497799835",
            "mise upgrade node"
        ]
    );
    assert!(matches!(
        &events[0],
        ApplyEvent::Stage { label, total: 1 } if label == "Homebrew"
    ));
    assert!(matches!(
        &events[1],
        ApplyEvent::Step { index: 1, text, command: true } if text == "brew upgrade jq"
    ));
    assert!(matches!(
        &events[2],
        ApplyEvent::Output { stderr: false, text } if text == "upgraded"
    ));

    let fake = Fake::new(&[], &[]);
    let err = upgrade(PackageKind::Formula, "jq", &ctx(&fake), &mut |_| {}).unwrap_err();
    assert!(format!("{err:#}").contains("not on PATH"));
    assert!(upgrade(PackageKind::Tap, "homebrew/cask", &ctx(&fake), &mut |_| {}).is_err());
}

fn packages_upgrade(fake: &Fake, kind: PackageKind, name: &str, events: &mut Vec<ApplyEvent>) {
    upgrade(kind, name, &ctx(fake), &mut |e| events.push(e)).unwrap();
}

#[test]
fn set_mise_requirement_keeps_comments_and_other_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let text = "# top\n\
                version: 1\n\
                hosts: { h: { profiles: [base, work] } }\n\
                profiles:\n\
                \x20 base:\n\
                \x20   packages:\n\
                \x20     mise:\n\
                \x20       # tools comment\n\
                \x20       tools:\n\
                \x20         bun: latest # keep me\n\
                \x20         opencode: { version: latest, allow_builds: [\"@opencode/cli\"] }\n\
                \x20 work:\n\
                \x20   packages:\n\
                \x20     mise:\n\
                \x20       tools:\n\
                \x20         node: \"20\"\n";
    fs::write(tmp.path().join(CONFIG_FILE), text).unwrap();

    let bump = set_mise_requirement(tmp.path(), "work", "node", "24.1.0").unwrap();
    assert_eq!(
        bump,
        PinBump {
            tool: "node".into(),
            profile: "work".into(),
            from: "20".into(),
            to: "24.1.0".into(),
        }
    );
    let saved = fs::read_to_string(tmp.path().join(CONFIG_FILE)).unwrap();
    assert!(saved.contains("# top"), "{saved}");
    assert!(saved.contains("# tools comment"), "{saved}");
    assert!(saved.contains("# keep me"), "{saved}");
    let config = Config::load(tmp.path()).unwrap();
    assert_eq!(
        config.profiles["work"]
            .packages
            .mise
            .as_ref()
            .unwrap()
            .requirement("node")
            .unwrap(),
        "24.1.0"
    );

    set_mise_requirement(tmp.path(), "base", "opencode", "1.2.3").unwrap();
    let saved = fs::read_to_string(tmp.path().join(CONFIG_FILE)).unwrap();
    assert!(saved.contains("allow_builds"), "{saved}");
    assert!(saved.contains("bun: latest"), "{saved}");
    let config = Config::load(tmp.path()).unwrap();
    let tools = &config.profiles["base"]
        .packages
        .mise
        .as_ref()
        .unwrap()
        .tools;
    assert_eq!(
        config.profiles["base"]
            .packages
            .mise
            .as_ref()
            .unwrap()
            .requirement("opencode")
            .unwrap(),
        "1.2.3"
    );
    assert_eq!(
        tools["opencode"]["allow_builds"][0].as_str(),
        Some("@opencode/cli")
    );

    assert!(set_mise_requirement(tmp.path(), "work", "python", "3.12").is_err());
    assert!(set_mise_requirement(tmp.path(), "work", "node", " ").is_err());
    assert!(set_mise_requirement(tmp.path(), "work", "node", "1 2").is_err());
    // Failed edits leave the file as it was.
    assert_eq!(
        fs::read_to_string(tmp.path().join(CONFIG_FILE)).unwrap(),
        saved
    );
}
