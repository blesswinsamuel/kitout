use super::*;
use crate::runner::Line;
use crate::runner::fake::Fake;
use std::path::PathBuf;
use std::sync::Mutex;

const OLD: &str = "1111111111111111111111111111111111111111";
const NEW: &str = "2222222222222222222222222222222222222222";

fn write_lock(repo: &Path, json: &str) {
    fs::write(repo.join(LOCK_FILE), json).unwrap();
}

fn valid_lock() -> String {
    format!(
        r#"{{
  "version": 1,
  "skills": {{
"demo": {{
  "source": "acme/skills",
  "ref": "main",
  "path": "skills/demo",
  "commit": "{OLD}"
}}
  }}
}}"#
    )
}

fn write_skill(root: &Path, name: &str, extra: &str) {
    fs::create_dir_all(root).unwrap();
    fs::write(
        root.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Demo\n---\n# Demo\n{extra}"),
    )
    .unwrap();
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let target = to.join(entry.file_name());
        if path.is_dir() {
            copy_tree(&path, &target);
        } else {
            fs::copy(&path, &target).unwrap();
        }
    }
}

#[test]
fn parses_and_round_trips_the_lock_file() {
    let tmp = tempfile::tempdir().unwrap();
    write_lock(tmp.path(), &valid_lock());
    let lock = load_lock(tmp.path()).unwrap().unwrap();
    assert_eq!(lock.version, 1);
    let entry = &lock.skills["demo"];
    assert_eq!(entry.source, "acme/skills");
    assert_eq!(entry.reference, "main");
    assert_eq!(entry.path, "skills/demo");
    assert_eq!(entry.commit.as_deref(), Some(OLD));

    save_lock(tmp.path(), &lock).unwrap();
    let text = fs::read_to_string(tmp.path().join(LOCK_FILE)).unwrap();
    assert!(
        text.starts_with("{\n  \"version\": 1,\n  \"skills\": {"),
        "{text}"
    );
    assert!(text.contains("\"source\": \"acme/skills\""), "{text}");
    assert!(text.ends_with('\n'), "{text}");
    assert_eq!(load_lock(tmp.path()).unwrap().unwrap().skills.len(), 1);
}

#[test]
fn missing_lock_is_none_but_check_and_update_need_it() {
    let tmp = tempfile::tempdir().unwrap();
    let fake = Fake::new(&["git"], &[]);
    assert!(load_lock(tmp.path()).unwrap().is_none());
    let err = check(tmp.path(), &fake).unwrap_err();
    assert!(
        err.to_string().contains("kitout.lock does not exist"),
        "{err}"
    );
    let err = update(tmp.path(), "skills", &fake, &[], false).unwrap_err();
    assert!(
        err.to_string().contains("kitout.lock does not exist"),
        "{err}"
    );
}

#[test]
fn rejects_invalid_lock_entries() {
    let cases = [
        (r#"{"version": 2, "skills": {}}"#, "unsupported version"),
        (r#"{"version": 1, "skills": {}, "extra": 1}"#, "extra"),
        (
            r#"{"version": 1, "skills": {"../bad": {"source": "a/b", "ref": "main", "path": ""}}}"#,
            "invalid skill name",
        ),
        (
            r#"{"version": 1, "skills": {"demo": {"source": "https://github.com/a/b", "ref": "main", "path": ""}}}"#,
            "owner/repo",
        ),
        (
            r#"{"version": 1, "skills": {"demo": {"source": "a/b", "ref": "-main", "path": ""}}}"#,
            "branch name",
        ),
        (
            r#"{"version": 1, "skills": {"demo": {"source": "a/b", "ref": "main", "path": "../x"}}}"#,
            "normalized relative path",
        ),
        (
            r#"{"version": 1, "skills": {"demo": {"source": "a/b", "ref": "main", "path": "", "commit": "abc"}}}"#,
            "40-character hex commit",
        ),
        (
            r#"{"version": 1, "skills": {"demo": {"source": "a/b", "ref": "main", "path": "", "exclude": [""]}}}"#,
            "must not be empty",
        ),
        (
            r#"{"version": 1, "skills": {"demo": {"source": "a/b", "ref": "main", "path": "", "wat": 1}}}"#,
            "wat",
        ),
    ];
    for (json, expected) in cases {
        let tmp = tempfile::tempdir().unwrap();
        write_lock(tmp.path(), json);
        let err = format!("{:#}", load_lock(tmp.path()).unwrap_err());
        assert!(err.contains(expected), "{json}: {err}");
    }
}

#[test]
fn remote_head_parses_the_branch_tip_and_rejects_odd_output() {
    let url = clone_url("acme/skills");
    let key = format!("git ls-remote {url} refs/heads/main");
    let fake = Fake::new(
        &["git"],
        &[(
            key.as_str(),
            "2222222222222222222222222222222222222222\trefs/heads/main\n",
        )],
    );
    assert_eq!(remote_head(&fake, "acme/skills", "main").unwrap(), NEW);

    let empty = Fake::new(&["git"], &[(key.as_str(), "")]);
    let err = remote_head(&empty, "acme/skills", "main").unwrap_err();
    assert!(err.to_string().contains("not found"), "{err}");

    let odd = Fake::new(&["git"], &[(key.as_str(), "nope\trefs/heads/main\n")]);
    let err = remote_head(&odd, "acme/skills", "main").unwrap_err();
    assert!(
        format!("{err:#}").contains("unexpected ls-remote"),
        "{err:#}"
    );
}

#[test]
fn check_reports_up_to_date_updates_unpinned_and_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let lock = format!(
        r#"{{
  "version": 1,
  "skills": {{
"current": {{"source": "acme/a", "ref": "main", "path": "", "commit": "{NEW}"}},
"behind": {{"source": "acme/b", "ref": "main", "path": "", "commit": "{OLD}"}},
"fresh": {{"source": "acme/c", "ref": "main", "path": ""}},
"broken": {{"source": "acme/d", "ref": "main", "path": ""}}
  }}
}}"#
    );
    write_lock(tmp.path(), &lock);
    let fake = Fake::new(
        &["git"],
        &[
            (
                "git ls-remote https://github.com/acme/a.git refs/heads/main",
                &format!("{NEW}\trefs/heads/main\n"),
            ),
            (
                "git ls-remote https://github.com/acme/b.git refs/heads/main",
                &format!("{NEW}\trefs/heads/main\n"),
            ),
            (
                "git ls-remote https://github.com/acme/c.git refs/heads/main",
                &format!("{NEW}\trefs/heads/main\n"),
            ),
        ],
    );
    let statuses = check(tmp.path(), &fake).unwrap();
    let by_name: BTreeMap<_, _> = statuses.iter().map(|s| (s.name.as_str(), s)).collect();
    assert_eq!(by_name["current"].state, SkillCheckState::UpToDate);
    assert_eq!(by_name["behind"].state, SkillCheckState::UpdateAvailable);
    assert_eq!(by_name["behind"].latest.as_deref(), Some(NEW));
    assert_eq!(by_name["fresh"].state, SkillCheckState::Unpinned);
    assert_eq!(by_name["broken"].state, SkillCheckState::Error);
    assert!(by_name["broken"].error.is_some());
}

#[test]
fn install_copies_files_skips_git_and_excludes_and_replaces() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("upstream");
    write_skill(&src, "demo", "");
    fs::create_dir_all(src.join(".git")).unwrap();
    fs::write(src.join(".git/config"), "gitdir").unwrap();
    fs::create_dir_all(src.join(".claude-plugin")).unwrap();
    fs::write(src.join(".claude-plugin/plugin.json"), "{}").unwrap();
    fs::create_dir_all(src.join("scripts")).unwrap();
    fs::write(src.join("scripts/run.sh"), "#!/bin/sh\n").unwrap();

    let dest = tmp.path().join("repo/skills/demo");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("stale.txt"), "old").unwrap();

    install_dir(&src, &dest, "demo", &[".claude-plugin".to_string()]).unwrap();
    assert!(dest.join("SKILL.md").is_file());
    assert!(dest.join("scripts/run.sh").is_file());
    assert!(!dest.join(".git").exists());
    assert!(!dest.join(".claude-plugin").exists());
    assert!(!dest.join("stale.txt").exists());
    assert!(!tmp.path().join("repo/skills/.demo.backup").exists());
}

struct GitSim {
    fixture: PathBuf,
    commit: String,
    dirty: bool,
    calls: Mutex<Vec<String>>,
}

impl GitSim {
    fn new(fixture: &Path, commit: &str) -> GitSim {
        GitSim {
            fixture: fixture.to_path_buf(),
            commit: commit.to_string(),
            dirty: false,
            calls: Mutex::new(Vec::new()),
        }
    }

    fn dirty(mut self, dirty: bool) -> GitSim {
        self.dirty = dirty;
        self
    }

    fn clone_url_and_branch(&self, args: &[&str]) -> (String, String) {
        let url = args
            .iter()
            .find(|arg| arg.starts_with("https://"))
            .expect("clone url");
        let branch = args
            .windows(2)
            .find_map(|pair| (pair[0] == "--branch").then(|| pair[1].to_string()))
            .expect("branch");
        (url.to_string(), branch)
    }
}

impl Executor for GitSim {
    fn available(&self, program: &str) -> bool {
        program == "git"
    }

    fn output(&self, program: &str, args: &[&str]) -> Result<String> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("{program} {}", args.join(" ")));
        if program != "git" {
            bail!("unexpected program {program}");
        }
        match args {
            ["clone", rest @ ..] => {
                let checkout = PathBuf::from(rest.last().expect("checkout path"));
                let (_, branch) = self.clone_url_and_branch(args);
                assert_eq!(branch, "main");
                copy_tree(&self.fixture, &checkout);
                Ok(String::new())
            }
            ["-C", _, "rev-parse", "HEAD"] => Ok(format!("{}\n", self.commit)),
            ["-C", _, "status", "--porcelain", "--", _] => Ok(if self.dirty {
                " M x\n".to_string()
            } else {
                String::new()
            }),
            other => bail!("unexpected git args {other:?}"),
        }
    }

    fn output_env(&self, program: &str, args: &[&str], _env: &[(&str, &str)]) -> Result<String> {
        self.output(program, args)
    }

    fn run(
        &self,
        _program: &str,
        _args: &[&str],
        _on_line: &mut dyn FnMut(Line<'_>),
    ) -> Result<()> {
        bail!("run is not used")
    }
}

#[test]
fn update_copies_upstream_into_the_repo_and_moves_the_pin() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    let lock = valid_lock().replace(
        "\"path\": \"skills/demo\",",
        "\"path\": \"skills/demo\",\n      \"exclude\": [\".claude-plugin\"],",
    );
    write_lock(&repo, &lock);
    let old_dest = repo.join("skills/demo");
    fs::create_dir_all(&old_dest).unwrap();
    fs::write(old_dest.join("old.txt"), "old").unwrap();

    let fixture = tmp.path().join("upstream");
    let skill = fixture.join("skills/demo");
    write_skill(&skill, "demo", "");
    fs::create_dir_all(fixture.join(".git")).unwrap();
    fs::create_dir_all(skill.join(".claude-plugin")).unwrap();
    fs::write(skill.join(".claude-plugin/x"), "x").unwrap();
    fs::write(skill.join("new.txt"), "new").unwrap();

    let exec = GitSim::new(&fixture, NEW);
    let report = update(&repo, "skills", &exec, &[], false).unwrap();
    assert_eq!(report.outcomes.len(), 1);
    let outcome = &report.outcomes[0];
    assert_eq!(outcome.state, SkillUpdateState::Updated);
    assert_eq!(outcome.previous.as_deref(), Some(OLD));
    assert_eq!(outcome.commit.as_deref(), Some(NEW));
    assert!(old_dest.join("new.txt").is_file());
    assert!(old_dest.join("SKILL.md").is_file());
    assert!(!old_dest.join("old.txt").exists());
    assert!(!old_dest.join(".git").exists());
    assert!(!old_dest.join(".claude-plugin").exists());

    let lock = load_lock(&repo).unwrap().unwrap();
    assert_eq!(lock.skills["demo"].commit.as_deref(), Some(NEW));
}

#[test]
fn update_keeps_excludes_from_the_lock() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    let lock = valid_lock().replace(
        "\"path\": \"skills/demo\",",
        "\"path\": \"skills/demo\",\n      \"exclude\": [\"vendor\"],",
    );
    write_lock(&repo, &lock);
    let fixture = tmp.path().join("upstream");
    let skill = fixture.join("skills/demo");
    write_skill(&skill, "demo", "");
    fs::create_dir_all(skill.join("vendor")).unwrap();
    fs::write(skill.join("vendor/x"), "x").unwrap();

    let exec = GitSim::new(&fixture, NEW);
    let report = update(&repo, "skills", &exec, &[], false).unwrap();
    assert_eq!(report.outcomes[0].state, SkillUpdateState::Updated);
    let dest = repo.join("skills/demo");
    assert!(!dest.join("vendor").exists());
    assert!(dest.join("SKILL.md").is_file());
}

#[test]
fn update_reports_up_to_date_without_touching_files() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    write_lock(&repo, &valid_lock());
    let fixture = tmp.path().join("upstream");
    write_skill(&fixture.join("skills/demo"), "demo", "");

    let exec = GitSim::new(&fixture, OLD);
    let report = update(&repo, "skills", &exec, &[], false).unwrap();
    assert_eq!(report.outcomes[0].state, SkillUpdateState::UpToDate);
    assert!(!repo.join("skills/demo").exists());
}

#[test]
fn update_refuses_uncommitted_skill_changes_unless_forced() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    write_lock(&repo, &valid_lock());
    let dest = repo.join("skills/demo");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("local.txt"), "keep").unwrap();
    let fixture = tmp.path().join("upstream");
    let skill = fixture.join("skills/demo");
    write_skill(&skill, "demo", "");
    fs::write(skill.join("new.txt"), "new").unwrap();

    let exec = GitSim::new(&fixture, NEW).dirty(true);
    let report = update(&repo, "skills", &exec, &[], false).unwrap();
    assert_eq!(report.outcomes[0].state, SkillUpdateState::Error);
    assert!(
        report.outcomes[0]
            .error
            .as_deref()
            .unwrap()
            .contains("uncommitted changes")
    );
    assert!(dest.join("local.txt").is_file());
    assert_eq!(
        load_lock(&repo).unwrap().unwrap().skills["demo"]
            .commit
            .as_deref(),
        Some(OLD)
    );

    let exec = GitSim::new(&fixture, NEW).dirty(true);
    let report = update(&repo, "skills", &exec, &[], true).unwrap();
    assert_eq!(report.outcomes[0].state, SkillUpdateState::Updated);
    assert!(dest.join("new.txt").is_file());
    assert!(!dest.join("local.txt").exists());
}

#[test]
fn update_rejects_name_mismatches_and_unknown_skills() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    write_lock(&repo, &valid_lock());
    let fixture = tmp.path().join("upstream");
    write_skill(&fixture.join("skills/demo"), "other", "");

    let exec = GitSim::new(&fixture, NEW);
    let err = update(&repo, "skills", &exec, &["nope".to_string()], false).unwrap_err();
    assert!(err.to_string().contains("not in kitout.lock"), "{err}");

    let report = update(&repo, "skills", &exec, &[], false).unwrap();
    assert_eq!(report.outcomes[0].state, SkillUpdateState::Error);
    assert!(
        report.outcomes[0]
            .error
            .as_deref()
            .unwrap()
            .contains("declares name")
    );
    assert!(!repo.join("skills/demo").exists());
}

#[test]
fn locked_skills_reports_presence_and_dirty_state() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    write_lock(&repo, &valid_lock());
    let exec = GitSim::new(tmp.path(), NEW).dirty(true);
    let missing = locked_skills(&repo, "skills", &exec).unwrap();
    assert_eq!(missing.len(), 1);
    assert!(!missing[0].present);
    assert!(!missing[0].dirty);

    fs::create_dir_all(repo.join("skills/demo")).unwrap();
    let present = locked_skills(&repo, "skills", &exec).unwrap();
    assert!(present[0].present);
    assert!(present[0].dirty);
}
