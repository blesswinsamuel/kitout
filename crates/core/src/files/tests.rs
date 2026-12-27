use super::*;
use crate::config::Config;
use crate::resolve::resolve;

struct Env {
    _tmp: tempfile::TempDir,
    repo: PathBuf,
    home: PathBuf,
    state: PathBuf,
}

impl Env {
    fn new(config: &str, sources: &[(&str, &str)]) -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let home = tmp.path().join("home");
        let state = tmp.path().join("state");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&repo).unwrap();
        fs::write(repo.join("kitout.yaml"), config).unwrap();
        for (p, c) in sources {
            let p = repo.join(p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, c).unwrap();
        }
        Env {
            _tmp: tmp,
            repo,
            home,
            state,
        }
    }

    fn resolved(&self) -> Resolved {
        let cfg = Config::load(&self.repo).unwrap();
        resolve(
            &cfg,
            "h",
            &self.repo,
            &self.home,
            &self.home.join(".config"),
        )
        .unwrap()
    }

    fn ctx(&self) -> FilesContext<'_> {
        FilesContext {
            home: &self.home,
            state_dir: &self.state,
            secrets: Arc::new(Secrets::new(self.home.clone(), self.repo.clone())),
        }
    }

    fn plan(&self) -> Plan {
        plan(&self.resolved(), &self.ctx()).unwrap()
    }

    fn apply(&self, res: &[(&str, Resolution)]) -> ApplyReport {
        let res = res
            .iter()
            .map(|(t, r)| (self.home.join(t).display().to_string(), *r))
            .collect();
        apply(&self.resolved(), &self.ctx(), &res, &mut |_| {}).unwrap()
    }

    fn action(&self, target: &str) -> Action {
        let id = self.home.join(target).display().to_string();
        self.plan()
            .items
            .iter()
            .find(|i| i.id == id)
            .unwrap()
            .action
    }
}

fn cfg(files: &str) -> String {
    format!(
        "version: 1\nhosts: {{ h: {{ profiles: [p], vars: {{ name: Ada }} }} }}\nprofiles:\n  p:\n    files:\n{files}"
    )
}

#[test]
fn link_create_then_ok() {
    let e = Env::new(&cfg("      ~/.zshrc: z\n"), &[("z", "zsh\n")]);
    assert_eq!(e.action(".zshrc"), Action::Create);
    let r = e.apply(&[]);
    assert_eq!(r.count(Outcome::Applied), 1);
    assert_eq!(
        fs::read_link(e.home.join(".zshrc")).unwrap(),
        e.repo.join("z")
    );
    assert_eq!(e.action(".zshrc"), Action::Ok);
}

#[test]
fn existing_unmanaged_file_is_a_conflict_with_diff() {
    let e = Env::new(&cfg("      ~/.zshrc: z\n"), &[("z", "new\n")]);
    fs::write(e.home.join(".zshrc"), "old\n").unwrap();
    let p = e.plan();
    let item = &p.items[0];
    assert_eq!(item.action, Action::Conflict);
    assert!(item.can_adopt);
    assert!(item.diff.as_ref().unwrap().contains("-old\n+new"));

    // Not resolved → skipped, file untouched.
    e.apply(&[]);
    assert_eq!(fs::read_to_string(e.home.join(".zshrc")).unwrap(), "old\n");

    // Overwrite → backed up, then linked.
    let r = e.apply(&[(".zshrc", Resolution::Overwrite)]);
    let backup =
        PathBuf::from(r.backup_dir.unwrap()).join(e.home.join(".zshrc").strip_prefix("/").unwrap());
    assert_eq!(fs::read_to_string(backup).unwrap(), "old\n");
    assert_eq!(e.action(".zshrc"), Action::Ok);
}

#[test]
fn identical_existing_file_becomes_link_without_conflict() {
    let e = Env::new(&cfg("      ~/.zshrc: z\n"), &[("z", "same\n")]);
    fs::write(e.home.join(".zshrc"), "same\n").unwrap();
    assert_eq!(e.action(".zshrc"), Action::Update);
}

#[test]
fn adopt_pulls_disk_change_into_repo() {
    let e = Env::new(&cfg("      ~/.zshrc: z\n"), &[("z", "repo\n")]);
    fs::write(e.home.join(".zshrc"), "mine\n").unwrap();
    e.apply(&[(".zshrc", Resolution::Adopt)]);
    assert_eq!(fs::read_to_string(e.repo.join("z")).unwrap(), "mine\n");
    assert_eq!(e.action(".zshrc"), Action::Ok);
}

#[test]
fn template_update_is_safe_until_edited_on_disk() {
    let e = Env::new(
        &cfg("      ~/.gitconfig: { source: g, mode: template }\n"),
        &[("g", "name = {{ name }}\n")],
    );
    e.apply(&[]);
    assert_eq!(
        fs::read_to_string(e.home.join(".gitconfig")).unwrap(),
        "name = Ada\n"
    );

    fs::write(e.repo.join("g"), "user = {{ name }}\n").unwrap();
    assert_eq!(e.action(".gitconfig"), Action::Update);
    e.apply(&[]);

    fs::write(e.home.join(".gitconfig"), "hand edit\n").unwrap();
    fs::write(e.repo.join("g"), "v3\n").unwrap();
    assert_eq!(e.action(".gitconfig"), Action::Conflict);
}

#[test]
fn removed_from_config_is_removed_if_unchanged() {
    let e = Env::new(
        &cfg("      ~/.a: a\n      ~/.b: { source: b, mode: copy }\n"),
        &[("a", "a"), ("b", "b")],
    );
    e.apply(&[]);
    fs::write(e.repo.join("kitout.yaml"), cfg("      ~/.a: a\n")).unwrap();
    assert_eq!(e.action(".b"), Action::Remove);
    e.apply(&[]);
    assert!(!e.home.join(".b").exists());
    assert!(e.plan().items.iter().all(|i| i.action == Action::Ok));
}

#[test]
fn missing_secret_blocks_only_that_file() {
    let e = Env::new(
        &cfg("      ~/.a: a\n      ~/.tok: { source: t, mode: template }\n"),
        &[("a", "a"), ("t", "{{ secret('dotenv://~/.env#UNSET') }}")],
    );
    assert_eq!(e.action(".tok"), Action::Blocked);
    let r = e.apply(&[]);
    assert_eq!(r.count(Outcome::Applied), 1);
    assert_eq!(r.count(Outcome::Skipped), 1);
}

#[test]
fn existing_directory_is_a_conflict_and_never_removed() {
    let e = Env::new(
        &cfg("      ~/.config/nvim: nvim\n"),
        &[("nvim/init.lua", "x")],
    );
    fs::create_dir_all(e.home.join(".config/nvim")).unwrap();
    assert_eq!(e.action(".config/nvim"), Action::Conflict);
    let r = e.apply(&[(".config/nvim", Resolution::Overwrite)]);
    assert_eq!(r.count(Outcome::Applied), 1, "{:?}", r.results);
    assert_eq!(e.action(".config/nvim"), Action::Ok);
}

fn skills_cfg(skills: &str) -> String {
    format!(
        "version: 1\nhosts: {{ h: {{ profiles: [p] }} }}\nprofiles:\n  p:\n    agents:\n      harnesses: {{ claude-code: {{}}, opencode: {{ skillsDir: ~/custom/skills }} }}\n      skills: {skills}\n"
    )
}

#[test]
fn skills_are_linked_per_harness_and_removed_when_disabled() {
    let e = Env::new(
        &skills_cfg("{ source: home/agents/skills }"),
        &[
            (
                "home/agents/skills/alpha/SKILL.md",
                "---\ndescription: A\n---\n",
            ),
            (
                "home/agents/skills/beta/SKILL.md",
                "---\ndescription: B\n---\n",
            ),
        ],
    );
    let plan = e.plan();
    assert_eq!(plan.count(Action::Create), 4, "{:?}", plan.items);
    e.apply(&[]);
    assert_eq!(
        fs::read_link(e.home.join(".claude/skills/alpha")).unwrap(),
        e.repo.join("home/agents/skills/alpha")
    );
    assert_eq!(
        fs::read_link(e.home.join("custom/skills/beta")).unwrap(),
        e.repo.join("home/agents/skills/beta")
    );
    assert_eq!(e.action(".claude/skills/alpha"), Action::Ok);

    // Excluding a skill removes it from every harness that had it.
    fs::write(
        e.repo.join("kitout.yaml"),
        skills_cfg("{ source: home/agents/skills, exclude: [beta] }"),
    )
    .unwrap();
    assert_eq!(e.action(".claude/skills/beta"), Action::Remove);
    assert_eq!(e.action(".claude/skills/alpha"), Action::Ok);
    e.apply(&[]);
    assert!(fs::symlink_metadata(e.home.join(".claude/skills/beta")).is_err());
    assert!(fs::symlink_metadata(e.home.join("custom/skills/beta")).is_err());
}

#[test]
fn a_missing_skills_source_is_blocked_in_the_plan() {
    let e = Env::new(&skills_cfg("{ source: home/agents/skills }"), &[]);
    let plan = e.plan();
    let blocked = plan
        .items
        .iter()
        .find(|i| i.id == "agents:skills")
        .expect("blocked item");
    assert_eq!(blocked.action, Action::Blocked);
    assert!(blocked.reason.as_ref().unwrap().contains("does not exist"));
    e.apply(&[]);
}

#[test]
fn an_unmanaged_skill_directory_is_a_conflict() {
    let e = Env::new(
        &skills_cfg("{ source: home/agents/skills }"),
        &[("home/agents/skills/alpha/SKILL.md", "x")],
    );
    fs::create_dir_all(e.home.join(".claude/skills/alpha")).unwrap();
    assert_eq!(e.action(".claude/skills/alpha"), Action::Conflict);
    let r = e.apply(&[(".claude/skills/alpha", Resolution::Overwrite)]);
    assert_eq!(r.count(Outcome::Applied), 2, "{:?}", r.results);
    assert_eq!(e.action(".claude/skills/alpha"), Action::Ok);
    // The backed-up directory is gone from the target, not deleted.
    let backup = PathBuf::from(r.backup_dir.unwrap()).join(
        e.home
            .join(".claude/skills/alpha")
            .strip_prefix("/")
            .unwrap(),
    );
    assert!(backup.is_dir());
}

fn mise_cfg(extra: &str) -> String {
    format!(
        "version: 1\nhosts: {{ h: {{ profiles: [p] }} }}\nprofiles:\n  p:\n    packages:\n      mise:\n        tools: {{ bun: latest }}\n{extra}"
    )
}

#[test]
fn a_generated_file_is_created_tracked_and_removed() {
    let e = Env::new(&mise_cfg(""), &[]);
    let target = e.home.join(".config/mise/config.toml");
    assert_eq!(e.action(".config/mise/config.toml"), Action::Create);
    e.apply(&[]);
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "[tools]\nbun = \"latest\"\n"
    );
    assert_eq!(e.action(".config/mise/config.toml"), Action::Ok);

    // A hand edit is drift, not an update: the generated file is tracked.
    fs::write(&target, "[tools]\nnode = \"22\"\n").unwrap();
    assert_eq!(e.action(".config/mise/config.toml"), Action::Conflict);
    e.apply(&[(".config/mise/config.toml", Resolution::Overwrite)]);
    assert_eq!(e.action(".config/mise/config.toml"), Action::Ok);

    // Dropping packages.mise removes the file kitout wrote.
    fs::write(
        e.repo.join("kitout.yaml"),
        "version: 1\nhosts: { h: { profiles: [p] } }\nprofiles: { p: {} }",
    )
    .unwrap();
    assert_eq!(e.action(".config/mise/config.toml"), Action::Remove);
    e.apply(&[]);
    assert!(!target.exists());
}

fn provider_cfg(provider: &str, harness: &str) -> String {
    format!(
        "version: 1\nhosts: {{ h: {{ profiles: [p] }} }}\nprofiles:\n  p:\n    agents:\n      providers:\n        p:\n{provider}      harnesses:\n        claude-code:\n{harness}"
    )
}

const BASE_URL: &str = "          baseUrl: https://api.example.com\n";
const HARNESS: &str =
    "          providers:\n            p:\n              model: claude-x\n          default: p\n";

fn claude_settings_path(e: &Env) -> PathBuf {
    e.home.join(".claude/settings.json")
}

#[test]
fn provider_config_merges_keys_into_existing_settings_and_updates() {
    let e = Env::new(
        &provider_cfg(&format!("          api: anthropic\n{BASE_URL}"), HARNESS),
        &[],
    );
    let settings = claude_settings_path(&e);
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, "{\n  // mine\n  \"theme\": \"dark\"\n}\n").unwrap();

    let plan = e.plan();
    let item = plan
        .items
        .iter()
        .find(|i| i.target == "~/.claude/settings.json")
        .expect("merge item");
    assert_eq!(item.action, Action::Update, "{:?}", item);
    assert_eq!(item.mode, Some(Mode::Merge));
    assert!(item.diff.as_ref().unwrap().contains("api.example.com"));
    e.apply(&[]);

    let text = fs::read_to_string(&settings).unwrap();
    assert!(text.contains("// mine"), "{text}");
    assert!(text.contains("\"theme\": \"dark\""), "{text}");
    assert!(text.contains("ANTHROPIC_BASE_URL"), "{text}");
    assert!(text.contains("\"model\": \"claude-x\""), "{text}");
    assert_eq!(e.action(".claude/settings.json"), Action::Ok);

    // Changing the provider updates only the managed keys.
    fs::write(
        e.repo.join("kitout.yaml"),
        provider_cfg(
            "          api: anthropic\n          baseUrl: https://new.example.com\n",
            HARNESS,
        ),
    )
    .unwrap();
    assert_eq!(e.action(".claude/settings.json"), Action::Update);
    e.apply(&[]);
    let text = fs::read_to_string(&settings).unwrap();
    assert!(text.contains("https://new.example.com"), "{text}");
    assert!(text.contains("// mine"), "{text}");

    // A hand edit of a managed key is a conflict.
    let hand = text.replace("https://new.example.com", "https://hand.example.com");
    fs::write(&settings, hand).unwrap();
    let plan = e.plan();
    let item = plan
        .items
        .iter()
        .find(|i| i.target == "~/.claude/settings.json")
        .unwrap();
    assert_eq!(item.action, Action::Conflict);
    assert!(
        item.reason
            .as_ref()
            .unwrap()
            .contains("changed since last apply")
    );
    e.apply(&[(".claude/settings.json", Resolution::Overwrite)]);
    assert!(
        fs::read_to_string(&settings)
            .unwrap()
            .contains("https://new.example.com")
    );
    assert_eq!(e.action(".claude/settings.json"), Action::Ok);
}

#[test]
fn provider_config_conflicts_on_unmanaged_keys_and_preserves_them() {
    let e = Env::new(
        &provider_cfg(&format!("          api: anthropic\n{BASE_URL}"), HARNESS),
        &[],
    );
    let settings = claude_settings_path(&e);
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(
        &settings,
        "{\n  \"model\": \"user-model\",\n  \"theme\": \"dark\"\n}\n",
    )
    .unwrap();
    let plan = e.plan();
    let item = plan
        .items
        .iter()
        .find(|i| i.target == "~/.claude/settings.json")
        .unwrap();
    assert_eq!(item.action, Action::Conflict);
    assert!(
        item.reason.as_ref().unwrap().contains("model"),
        "{:?}",
        item.reason
    );
    assert!(!item.can_adopt);

    // Skipped, nothing written.
    e.apply(&[]);
    assert!(
        fs::read_to_string(&settings)
            .unwrap()
            .contains("user-model")
    );

    e.apply(&[(".claude/settings.json", Resolution::Overwrite)]);
    let text = fs::read_to_string(&settings).unwrap();
    assert!(text.contains("\"model\": \"claude-x\""), "{text}");
    assert!(text.contains("\"theme\": \"dark\""), "{text}");
    assert_eq!(e.action(".claude/settings.json"), Action::Ok);
}

#[test]
fn provider_config_creates_file_private_with_secret_and_state_has_no_secret() {
    let e = Env::new(
        &provider_cfg(
            "          api: anthropic\n          baseUrl: https://api.example.com\n          apiKey: \"dotenv://~/.env#TOKEN\"\n",
            "          providers:\n            p: {}\n          default: p\n",
        ),
        &[],
    );
    fs::write(e.home.join(".env"), "TOKEN=sekret\n").unwrap();
    let plan = e.plan();
    let item = plan
        .items
        .iter()
        .find(|i| i.target == "~/.claude/settings.json")
        .unwrap();
    assert_eq!(item.action, Action::Create);
    assert!(item.diff.is_none(), "private file hides diff");
    e.apply(&[]);

    let settings = claude_settings_path(&e);
    let text = fs::read_to_string(&settings).unwrap();
    assert!(text.contains("sekret"), "{text}");
    assert_eq!(
        fs::metadata(&settings).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let state = fs::read_to_string(e.state.join("state.json")).unwrap();
    assert!(
        !state.contains("sekret"),
        "state must not hold secret values"
    );
    assert_eq!(e.action(".claude/settings.json"), Action::Ok);

    // A missing secret blocks and leaves the file untouched.
    fs::remove_file(e.home.join(".env")).unwrap();
    fs::write(
        e.repo.join("kitout.yaml"),
        provider_cfg(
            "          api: anthropic\n          baseUrl: https://api.example.com\n          apiKey: \"dotenv://~/.env#TOKEN\"\n",
            "          providers:\n            p:\n              model: claude-x\n          default: p\n",
        ),
    )
    .unwrap();
    assert_eq!(e.action(".claude/settings.json"), Action::Blocked);
    assert!(fs::read_to_string(&settings).unwrap().contains("sekret"));
}

#[test]
fn dropping_provider_prunes_managed_keys_and_deletes_created_files() {
    // Created file: removed entirely once no managed keys remain.
    let e = Env::new(
        &provider_cfg(&format!("          api: anthropic\n{BASE_URL}"), HARNESS),
        &[],
    );
    e.apply(&[]);
    assert!(claude_settings_path(&e).exists());
    fs::write(
        e.repo.join("kitout.yaml"),
        "version: 1\nhosts: { h: { profiles: [p] } }\nprofiles: { p: {} }",
    )
    .unwrap();
    assert_eq!(e.action(".claude/settings.json"), Action::Remove);
    e.apply(&[]);
    assert!(!claude_settings_path(&e).exists());

    // User file: only kitout's keys are pruned; the file stays.
    let e = Env::new(
        &provider_cfg(&format!("          api: anthropic\n{BASE_URL}"), HARNESS),
        &[],
    );
    let settings = claude_settings_path(&e);
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, "{\n  \"theme\": \"dark\"\n}\n").unwrap();
    e.apply(&[]);
    fs::write(
        e.repo.join("kitout.yaml"),
        "version: 1\nhosts: { h: { profiles: [p] } }\nprofiles: { p: {} }",
    )
    .unwrap();
    let plan = e.plan();
    let item = plan
        .items
        .iter()
        .find(|i| i.target == "~/.claude/settings.json")
        .unwrap();
    assert_eq!(item.action, Action::Update, "{:?}", item);
    assert!(item.reason.as_ref().unwrap().contains("pruned"));
    e.apply(&[]);
    let text = fs::read_to_string(&settings).unwrap();
    assert!(text.contains("\"theme\": \"dark\""), "{text}");
    assert!(!text.contains("ANTHROPIC_BASE_URL"), "{text}");
    assert!(
        e.plan()
            .items
            .iter()
            .all(|i| i.target != "~/.claude/settings.json")
    );
    assert!(settings.exists());
}
