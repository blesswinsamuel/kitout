use super::*;
use crate::config::Harness;

#[test]
fn frontmatter_description_is_flattened() {
    let tmp = tempfile::tempdir().unwrap();
    let md = tmp.path().join("SKILL.md");
    fs::write(
        &md,
        "---\nname: demo\ndescription: |\n  Does a thing\n  on two lines.\n---\n# Demo\n",
    )
    .unwrap();
    assert_eq!(
        skill_description(&md).as_deref(),
        Some("Does a thing on two lines.")
    );
}

#[test]
fn scan_and_select_skills() {
    let tmp = tempfile::tempdir().unwrap();
    for name in ["a", "b", "c"] {
        let dir = tmp.path().join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            format!("---\ndescription: {name}\n---\n"),
        )
        .unwrap();
    }
    fs::create_dir_all(tmp.path().join("no-skill")).unwrap();

    let found = scan_skills(tmp.path()).unwrap().unwrap();
    let names: Vec<_> = found.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["a", "b", "c"]);

    let skills = Skills {
        source: None,
        include: vec!["a".into(), "c".into()],
        exclude: vec!["c".into()],
    };
    assert_eq!(
        select_skills(&found, &skills, "s").unwrap(),
        vec!["a".to_string()]
    );
    let missing = select_skills(
        &found,
        &Skills {
            include: vec!["nope".into()],
            ..Skills::default()
        },
        "s",
    )
    .unwrap_err();
    assert!(missing.contains("nope"), "{missing}");
}

#[test]
fn merge_lets_later_profiles_override_and_extends_lists() {
    let mut into = Agents::default();
    merge(
        &mut into,
        &Agents {
            harnesses: [(
                "claude-code".to_string(),
                Harness {
                    skills_dir: Some("~/one".into()),
                    providers: [(
                        "acme".to_string(),
                        HarnessProvider {
                            slots: [
                                ("opus".to_string(), "old-opus".to_string()),
                                ("sonnet".to_string(), "old-sonnet".to_string()),
                            ]
                            .into(),
                            agents: [("plan".to_string(), "old-plan".to_string())].into(),
                            fallbacks: vec!["old-fallback".into()],
                            ..Default::default()
                        },
                    )]
                    .into(),
                    ..Harness::default()
                },
            )]
            .into(),
            providers: [(
                "acme".to_string(),
                Provider {
                    name: None,
                    api: ProviderApi::OpenAi,
                    base_url: "https://a.test".into(),
                    api_key: Some("dotenv://~/.env#A".into()),
                },
            )]
            .into(),
            mcp: BTreeMap::new(),
            skills: Some(Skills {
                source: Some("a".into()),
                include: vec!["x".into()],
                exclude: vec![],
            }),
        },
    );
    merge(
        &mut into,
        &Agents {
            harnesses: [
                (
                    "claude-code".to_string(),
                    Harness {
                        providers: [(
                            "acme".to_string(),
                            HarnessProvider {
                                model: Some("m".into()),
                                slots: [("opus".to_string(), "new-opus".to_string())].into(),
                                agents: [("plan".to_string(), "new-plan".to_string())].into(),
                                fallbacks: vec!["new-fallback".into()],
                            },
                        )]
                        .into(),
                        default: Some("acme".into()),
                        ..Harness::default()
                    },
                ),
                ("codex".to_string(), Harness::default()),
            ]
            .into(),
            providers: [(
                "acme".to_string(),
                Provider {
                    name: Some("Acme".into()),
                    api: ProviderApi::Anthropic,
                    base_url: "https://b.test".into(),
                    api_key: None,
                },
            )]
            .into(),
            mcp: BTreeMap::new(),
            skills: Some(Skills {
                source: Some("b".into()),
                include: vec!["y".into()],
                exclude: vec!["z".into()],
            }),
        },
    );
    assert_eq!(
        into.harnesses["claude-code"].skills_dir.as_deref(),
        Some("~/one")
    );
    assert_eq!(
        into.harnesses["claude-code"].default.as_deref(),
        Some("acme")
    );
    assert_eq!(
        into.harnesses["claude-code"].providers["acme"]
            .model
            .as_deref(),
        Some("m")
    );
    let slots = &into.harnesses["claude-code"].providers["acme"].slots;
    assert_eq!(slots["opus"], "new-opus");
    assert_eq!(slots["sonnet"], "old-sonnet");
    let agents = &into.harnesses["claude-code"].providers["acme"].agents;
    assert_eq!(agents["plan"], "new-plan");
    assert_eq!(
        into.harnesses["claude-code"].providers["acme"].fallbacks,
        ["new-fallback"]
    );
    assert!(into.harnesses.contains_key("codex"));
    assert_eq!(into.providers["acme"].base_url, "https://b.test");
    assert_eq!(into.providers["acme"].api, ProviderApi::Anthropic);
    let skills = into.skills.unwrap();
    assert_eq!(skills.source.as_deref(), Some("b"));
    assert_eq!(skills.include, ["x", "y"]);
    assert_eq!(skills.exclude, ["z"]);
}

#[test]
fn diff_agents_returns_unified_diff_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let original =
        "version: 1\nhosts:\n  mac:\n    profiles: [base]\nprofiles:\n  base:\n    vars: {}\n";
    let path = dir.path().join(CONFIG_FILE);
    fs::write(&path, original).unwrap();

    let agents = Agents {
        harnesses: BTreeMap::from([("claude-code".into(), Harness::default())]),
        ..Default::default()
    };
    let diff = diff_agents(dir.path(), "base", &agents).unwrap().unwrap();
    assert!(diff.contains("a/kitout.yaml"));
    assert!(diff.contains("+    agents:"));
    assert!(diff.contains("claude-code"));
    // File on disk must remain untouched.
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
}

#[test]
fn save_agents_keeps_comments_and_round_trips() {
    let tmp = tempfile::tempdir().unwrap();
    let text = "# top comment\nversion: 1\nhosts: { h: { profiles: [p] } }\nprofiles:\n  p:\n    # keep me\n    files: {}\n";
    fs::write(tmp.path().join(CONFIG_FILE), text).unwrap();
    let agents = Agents {
        harnesses: [
            ("claude-code".to_string(), Harness::default()),
            (
                "opencode".to_string(),
                Harness {
                    skills_dir: Some("~/custom/skills".into()),
                    providers: [(
                        "acme".to_string(),
                        HarnessProvider {
                            model: Some("m".into()),
                            ..Default::default()
                        },
                    )]
                    .into(),
                    default: Some("acme".into()),
                },
            ),
        ]
        .into(),
        providers: [(
            "acme".to_string(),
            Provider {
                name: Some("Acme".into()),
                api: ProviderApi::OpenAi,
                base_url: "https://a.test/v1".into(),
                api_key: Some("dotenv://~/.env#ACME_KEY".into()),
            },
        )]
        .into(),
        mcp: [(
            "github".to_string(),
            crate::config::McpServer {
                command: Some("npx".into()),
                args: vec!["-y".into(), "@modelcontextprotocol/server-github".into()],
                env: [(
                    "TOKEN".to_string(),
                    "dotenv://~/.env#GITHUB_TOKEN".to_string(),
                )]
                .into(),
                ..Default::default()
            },
        )]
        .into(),
        skills: Some(Skills {
            source: Some("home/agents/skills".into()),
            include: vec!["grilling".into()],
            exclude: vec![],
        }),
    };
    save_agents(tmp.path(), "p", &agents).unwrap();
    let saved = fs::read_to_string(tmp.path().join(CONFIG_FILE)).unwrap();
    assert!(saved.contains("# top comment"), "{saved}");
    assert!(saved.contains("# keep me"), "{saved}");
    let parsed = Config::load(tmp.path()).unwrap();
    let p = &parsed.profiles["p"].agents;
    assert!(p.harnesses.contains_key("claude-code"));
    assert_eq!(
        p.harnesses["opencode"].skills_dir.as_deref(),
        Some("~/custom/skills")
    );
    assert_eq!(
        p.skills.as_ref().unwrap().source.as_deref(),
        Some("home/agents/skills")
    );
    assert_eq!(p.skills.as_ref().unwrap().include, ["grilling"]);
    assert_eq!(p.harnesses["opencode"].default.as_deref(), Some("acme"));
    assert_eq!(
        p.harnesses["opencode"].providers["acme"].model.as_deref(),
        Some("m")
    );
    assert_eq!(p.providers["acme"].base_url, "https://a.test/v1");
    assert_eq!(
        p.providers["acme"].api_key.as_deref(),
        Some("dotenv://~/.env#ACME_KEY")
    );
    assert_eq!(p.mcp["github"].command.as_deref(), Some("npx"));
    assert_eq!(
        p.mcp["github"].args,
        ["-y", "@modelcontextprotocol/server-github"]
    );
    assert_eq!(p.mcp["github"].env["TOKEN"], "dotenv://~/.env#GITHUB_TOKEN");

    save_agents(tmp.path(), "p", &Agents::default()).unwrap();
    let saved = fs::read_to_string(tmp.path().join(CONFIG_FILE)).unwrap();
    assert!(!saved.contains("agents:"), "{saved}");
    assert!(saved.contains("# keep me"), "{saved}");
}

#[test]
fn merge_replaces_mcp_servers_by_name() {
    let mut into = Agents::default();
    merge(
        &mut into,
        &Agents {
            mcp: [(
                "github".to_string(),
                crate::config::McpServer {
                    command: Some("npx".into()),
                    ..Default::default()
                },
            )]
            .into(),
            ..Default::default()
        },
    );
    merge(
        &mut into,
        &Agents {
            mcp: [
                (
                    "github".to_string(),
                    crate::config::McpServer {
                        url: Some("https://mcp.example.com/mcp".into()),
                        ..Default::default()
                    },
                ),
                (
                    "docs".to_string(),
                    crate::config::McpServer {
                        url: Some("https://docs.example.com/mcp".into()),
                        ..Default::default()
                    },
                ),
            ]
            .into(),
            ..Default::default()
        },
    );
    assert_eq!(into.mcp.len(), 2);
    assert_eq!(
        into.mcp["github"].url.as_deref(),
        Some("https://mcp.example.com/mcp")
    );
    assert_eq!(into.mcp["github"].command, None);
    assert_eq!(
        into.mcp["docs"].url.as_deref(),
        Some("https://docs.example.com/mcp")
    );
}

#[test]
fn harness_entries_show_managed_conflicts_and_unmanaged() {
    use std::os::unix::fs::symlink;

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = root.join("home");
    let source = root.join("repo/agents/skills");
    for name in ["alpha", "old"] {
        fs::create_dir_all(source.join(name)).unwrap();
        fs::write(source.join(name).join("SKILL.md"), name).unwrap();
    }
    let dir = home.join(".claude/skills");
    fs::create_dir_all(&dir).unwrap();
    symlink(source.join("alpha"), dir.join("alpha")).unwrap();
    symlink(root.join("elsewhere/skills/beta"), dir.join("beta")).unwrap();
    fs::create_dir_all(dir.join("gamma")).unwrap();

    let selected = vec!["alpha".to_string(), "beta".to_string()];
    let entries = scan_harness_entries(&dir, &home, &source, &selected, &State::default()).unwrap();
    let states: Vec<_> = entries.iter().map(|e| (e.name.as_str(), e.state)).collect();
    assert_eq!(
        states,
        [
            ("alpha", HarnessEntryState::Managed),
            ("beta", HarnessEntryState::Conflict),
            ("gamma", HarnessEntryState::Unmanaged),
        ]
    );
    assert_eq!(entries[2].kind, "directory");
    assert!(
        entries[1].kind.starts_with("symlink to "),
        "{:?}",
        entries[1].kind
    );

    // An entry kitout recorded in state stays managed even when the repo
    // no longer selects it; applying will remove it.
    let codex = home.join(".codex/skills");
    fs::create_dir_all(&codex).unwrap();
    symlink(source.join("old"), codex.join("old")).unwrap();
    let mut state = State::default();
    state.files.insert(
        codex.join("old"),
        Entry::Link {
            to: source.join("old"),
        },
    );
    let entries = scan_harness_entries(&codex, &home, &source, &selected, &state).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].state, HarnessEntryState::Managed);

    let missing = home.join(".missing/skills");
    assert!(
        scan_harness_entries(&missing, &home, &source, &selected, &state)
            .unwrap()
            .is_empty()
    );
}
