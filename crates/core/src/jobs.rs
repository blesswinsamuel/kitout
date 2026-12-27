//! Background work that outlives the request that started it.
//!
//! Every operation that changes the machine (apply, reconcile packages, nix,
//! maintenance) runs as a job. The job's status, progress, result and event
//! log live here — in memory while kitout runs, and under
//! `$XDG_STATE_HOME/kitout/jobs/` across restarts — so reloading or reopening
//! the app picks up where the operation is instead of losing it.
//!
//! Only one mutating job runs at a time, across every tab, app instance and
//! the CLI: the registry rejects a second one in this process, and an
//! advisory lock on `operation.lock` rejects one from another process. A job
//! that was still running when kitout last exited is marked `interrupted` on
//! startup — its thread is gone, so its progress would be a lie.

use std::any::Any;
use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{BufRead as _, BufReader, Write as _};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::events::ApplyEvent;
use crate::files::Resolution;
use crate::maintenance::Maintenance;
use crate::nix::NixAction;
use crate::packages::{PackageBackend, PackageKind};
use crate::{ApplyLayer, Engine};

/// How many finished jobs stay in the registry and on disk.
const KEEP_JOBS: usize = 20;
/// How many events a job keeps for late readers.
const MAX_EVENTS: usize = 5000;
/// How many events one snapshot returns; the caller pages with `after`.
const MAX_BATCH: usize = 2000;
/// How many events are written to disk. Beyond this only memory has them.
const MAX_PERSISTED_EVENTS: u64 = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    Apply,
    ApplyPackages,
    Nix,
    NixPlanSwitch,
    NixSwitch,
    Maintenance,
    UpgradePackage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Running,
    Succeeded,
    Failed,
    Interrupted,
}

/// What the UI shows while a job runs: the current stage and step.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct JobProgress {
    pub stage: String,
    #[ts(type = "number")]
    pub index: usize,
    #[ts(type = "number")]
    pub total: usize,
    /// The command line of the current step, when it is a command.
    pub command: Option<String>,
}

/// One event of a job, numbered so a reader can ask for only what it has not
/// seen yet.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct JobEvent {
    #[ts(type = "number")]
    pub seq: u64,
    #[serde(flatten)]
    pub event: ApplyEvent,
}

/// The operation to run. Serialized as a tagged union, `{"type": "apply", ...}`.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum JobRequest {
    Apply {
        resolutions: BTreeMap<String, Resolution>,
        #[serde(default)]
        layers: Vec<ApplyLayer>,
    },
    ApplyPackages {
        backend: PackageBackend,
    },
    Nix {
        action: NixAction,
    },
    NixPlanSwitch,
    NixSwitch {
        fingerprint: String,
    },
    Maintenance {
        action: Maintenance,
    },
    UpgradePackage {
        kind: PackageKind,
        name: String,
    },
}

impl JobRequest {
    pub fn kind(&self) -> JobKind {
        match self {
            JobRequest::Apply { .. } => JobKind::Apply,
            JobRequest::ApplyPackages { .. } => JobKind::ApplyPackages,
            JobRequest::Nix { .. } => JobKind::Nix,
            JobRequest::NixPlanSwitch => JobKind::NixPlanSwitch,
            JobRequest::NixSwitch { .. } => JobKind::NixSwitch,
            JobRequest::Maintenance { .. } => JobKind::Maintenance,
            JobRequest::UpgradePackage { .. } => JobKind::UpgradePackage,
        }
    }

    /// The job's title, shown while it runs and in its result banner.
    pub fn label(&self) -> String {
        match self {
            JobRequest::Apply { layers, .. } => {
                if layers.is_empty() || layers.len() >= 3 {
                    "Apply changes".into()
                } else {
                    let names: Vec<&str> = layers.iter().map(|l| l.label()).collect();
                    format!("Apply {}", names.join(", "))
                }
            }
            JobRequest::ApplyPackages { backend } => format!("Reconcile {}", backend.label()),
            JobRequest::Nix { action } => action.label().to_string(),
            JobRequest::NixPlanSwitch => "Preview switch".into(),
            JobRequest::NixSwitch { .. } => "Switch system".into(),
            JobRequest::Maintenance { action } => {
                format!("{} {}", action.backend().label(), action.label())
            }
            JobRequest::UpgradePackage { name, .. } => format!("Upgrade {name}"),
        }
    }

    /// Whether the operation changes the machine. Read-only jobs (a switch
    /// preview) may run alongside other work.
    pub fn mutating(&self) -> bool {
        !matches!(self, JobRequest::NixPlanSwitch)
    }
}

/// What a caller sees of a job: its state plus a page of events.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct JobSnapshot {
    pub id: String,
    pub kind: JobKind,
    pub label: String,
    pub mutating: bool,
    pub status: JobStatus,
    pub progress: Option<JobProgress>,
    pub events: Vec<JobEvent>,
    /// The sequence number of the job's latest event.
    #[ts(type = "number")]
    pub last_seq: u64,
    #[ts(type = "unknown | null")]
    pub result: Option<Value>,
    pub error: Option<String>,
    #[ts(type = "number")]
    pub started_at: u64,
    #[ts(type = "number | null")]
    pub finished_at: Option<u64>,
}

/// The persisted half of a job; the event log lives beside it in `<id>.log`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JobRecord {
    id: String,
    kind: JobKind,
    label: String,
    mutating: bool,
    status: JobStatus,
    progress: Option<JobProgress>,
    result: Option<Value>,
    error: Option<String>,
    started_at: u64,
    finished_at: Option<u64>,
}

struct Entry {
    record: JobRecord,
    events: VecDeque<JobEvent>,
    next_seq: u64,
    last_seq: u64,
    /// `false` for jobs loaded from disk whose log file has not been read yet.
    loaded: bool,
    log: Option<File>,
}

impl Entry {
    fn load_events(&mut self, dir: &Path) {
        if self.loaded {
            return;
        }
        let events = read_events(&dir.join(format!("{}.log", self.record.id)));
        self.last_seq = events.back().map(|e| e.seq).unwrap_or(0);
        self.next_seq = self.last_seq + 1;
        self.events = events;
        self.loaded = true;
    }
}

#[derive(Clone)]
pub struct Jobs {
    inner: Arc<Inner>,
}

struct Inner {
    state_dir: PathBuf,
    entries: Mutex<BTreeMap<String, Entry>>,
    counter: AtomicU64,
}

/// Held for the lifetime of a mutating operation so another kitout process
/// (the CLI, or a second app instance) cannot change the machine at the same
/// time. Released on drop, and by the OS if the process exits.
pub struct OperationLock {
    _file: File,
}

impl OperationLock {
    pub fn acquire(state_dir: &Path) -> Result<OperationLock> {
        fs::create_dir_all(state_dir)
            .with_context(|| format!("jobs: create {}", state_dir.display()))?;
        let path = state_dir.join("operation.lock");
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .with_context(|| format!("jobs: open {}", path.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(OperationLock { _file: file }),
            Err(TryLockError::WouldBlock) => {
                bail!("jobs: another operation is already running")
            }
            Err(TryLockError::Error(e)) => {
                Err(e).with_context(|| format!("jobs: lock {}", path.display()))
            }
        }
    }
}

impl Jobs {
    /// Opens the job store for `state_dir`, loading earlier jobs. Jobs that
    /// were still running when kitout last exited are marked `interrupted`.
    pub fn new(state_dir: impl Into<PathBuf>) -> Result<Jobs> {
        let state_dir = state_dir.into();
        let dir = state_dir.join("jobs");
        let mut entries = BTreeMap::new();
        match fs::read_dir(&dir) {
            Ok(read) => {
                for item in read {
                    let path = item
                        .with_context(|| format!("jobs: read {}", dir.display()))?
                        .path();
                    if path.extension().and_then(|e| e.to_str()) != Some("json") {
                        continue;
                    }
                    let Ok(bytes) = fs::read(&path) else {
                        continue;
                    };
                    let Ok(mut record) = serde_json::from_slice::<JobRecord>(&bytes) else {
                        continue;
                    };
                    if record.status == JobStatus::Running {
                        record.status = JobStatus::Interrupted;
                        let _ = save_summary(&dir, &record);
                    }
                    entries.insert(
                        record.id.clone(),
                        Entry {
                            record,
                            events: VecDeque::new(),
                            next_seq: 1,
                            last_seq: 0,
                            loaded: false,
                            log: None,
                        },
                    );
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e).with_context(|| format!("jobs: read {}", dir.display())),
        }
        prune(&dir, &mut entries);
        Ok(Jobs {
            inner: Arc::new(Inner {
                state_dir,
                entries: Mutex::new(entries),
                counter: AtomicU64::new(0),
            }),
        })
    }

    /// Starts a job and returns at once with its initial snapshot. The work
    /// runs on its own thread.
    pub fn start(&self, ctx: crate::Context, request: JobRequest) -> Result<JobSnapshot> {
        self.start_with(ctx, request, Engine::open)
    }

    fn start_with<F>(
        &self,
        ctx: crate::Context,
        request: JobRequest,
        open: F,
    ) -> Result<JobSnapshot>
    where
        F: FnOnce(crate::Context) -> Result<Engine> + Send + 'static,
    {
        let kind = request.kind();
        let label = request.label();
        let mutating = request.mutating();
        let id = self.next_id();
        let started_at = now_unix();
        let dir = self.jobs_dir();

        let mut entries = self.lock();
        if mutating
            && let Some(running) = entries
                .values()
                .find(|e| e.record.mutating && e.record.status == JobStatus::Running)
        {
            bail!("jobs: {} is already running", running.record.label);
        }
        let lock = if mutating {
            Some(OperationLock::acquire(&self.inner.state_dir)?)
        } else {
            None
        };

        fs::create_dir_all(&dir).with_context(|| format!("jobs: create {}", dir.display()))?;
        let log_path = dir.join(format!("{id}.log"));
        let log = File::create(&log_path)
            .with_context(|| format!("jobs: create {}", log_path.display()))?;
        let record = JobRecord {
            id: id.clone(),
            kind,
            label: label.clone(),
            mutating,
            status: JobStatus::Running,
            progress: None,
            result: None,
            error: None,
            started_at,
            finished_at: None,
        };
        if let Err(e) = save_summary(&dir, &record) {
            let _ = fs::remove_file(&log_path);
            return Err(e);
        }
        let entry = Entry {
            record,
            events: VecDeque::new(),
            next_seq: 1,
            last_seq: 0,
            loaded: true,
            log: Some(log),
        };
        let snapshot = snapshot_of(&entry, None);
        entries.insert(id.clone(), entry);
        drop(entries);

        let jobs = self.clone();
        let emit_id = id.clone();
        let panic_label = label.clone();
        let spawned = thread::Builder::new()
            .name(format!("kitout-job-{id}"))
            .spawn(move || {
                let mut on_event = |event: ApplyEvent| jobs.push_event(&emit_id, event);
                // A panic in the work must fail the job, not leave it running
                // in the registry forever.
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    open(ctx).and_then(|engine| engine.perform(request, &mut on_event))
                }));
                let result = match outcome {
                    Ok(result) => result,
                    Err(payload) => Err(anyhow!(
                        "jobs: {panic_label} panicked: {}",
                        panic_message(payload.as_ref())
                    )),
                };
                jobs.finish(&emit_id, result);
                drop(lock);
            });
        if let Err(e) = spawned {
            self.finish(&id, Err(anyhow!("jobs: start {label}: {e}")));
            bail!("jobs: start {label}: {e}");
        }
        Ok(snapshot)
    }

    /// The job currently running, if any. A mutating job wins over read-only
    /// work started at the same time.
    pub fn current(&self) -> Option<JobSnapshot> {
        let entries = self.lock();
        let running = entries
            .values()
            .filter(|e| e.record.status == JobStatus::Running)
            .max_by(|a, b| {
                a.record
                    .mutating
                    .cmp(&b.record.mutating)
                    .then_with(|| a.record.started_at.cmp(&b.record.started_at))
                    .then_with(|| a.record.id.cmp(&b.record.id))
            })?;
        Some(snapshot_of(running, None))
    }

    /// The most recent job: the one running now, or else the last one that
    /// ran. Lets a reopened UI show the job that was interrupted or finished
    /// while it was away.
    pub fn latest(&self) -> Option<JobSnapshot> {
        let dir = self.jobs_dir();
        let mut entries = self.lock();
        let id = entries
            .values()
            .max_by(|a, b| {
                (a.record.status == JobStatus::Running)
                    .cmp(&(b.record.status == JobStatus::Running))
                    .then_with(|| a.record.started_at.cmp(&b.record.started_at))
                    .then_with(|| a.record.id.cmp(&b.record.id))
            })
            .map(|e| e.record.id.clone())?;
        let entry = entries.get_mut(&id)?;
        entry.load_events(&dir);
        Some(snapshot_of(entry, None))
    }

    /// A job's state and the events after `after` (or its most recent events
    /// when `after` is `None`).
    pub fn snapshot(&self, id: &str, after: Option<u64>) -> Result<JobSnapshot> {
        let dir = self.jobs_dir();
        let mut entries = self.lock();
        let Some(entry) = entries.get_mut(id) else {
            bail!("jobs: no job {id:?}");
        };
        entry.load_events(&dir);
        Ok(snapshot_of(entry, after))
    }

    fn jobs_dir(&self) -> PathBuf {
        self.inner.state_dir.join("jobs")
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Entry>> {
        self.inner.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn next_id(&self) -> String {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let count = self.inner.counter.fetch_add(1, Ordering::Relaxed);
        format!("{millis:013}-{}-{count:04}", std::process::id())
    }

    fn push_event(&self, id: &str, event: ApplyEvent) {
        let mut entries = self.lock();
        let Some(entry) = entries.get_mut(id) else {
            return;
        };
        let seq = entry.next_seq;
        entry.next_seq += 1;
        entry.last_seq = seq;
        advance(&mut entry.record.progress, &event);
        let wrapped = JobEvent { seq, event };
        if let Some(log) = entry.log.as_mut()
            && seq <= MAX_PERSISTED_EVENTS
            && let Ok(mut line) = serde_json::to_string(&wrapped)
        {
            line.push('\n');
            let _ = log.write_all(line.as_bytes());
        }
        if entry.events.len() == MAX_EVENTS {
            entry.events.pop_front();
        }
        entry.events.push_back(wrapped);
    }

    fn finish(&self, id: &str, result: Result<Value>) {
        let dir = self.jobs_dir();
        let mut entries = self.lock();
        let Some(entry) = entries.get_mut(id) else {
            return;
        };
        entry.log = None;
        match result {
            Ok(value) => {
                entry.record.status = JobStatus::Succeeded;
                entry.record.result = Some(value);
            }
            Err(e) => {
                entry.record.status = JobStatus::Failed;
                entry.record.error = Some(format!("{e:#}"));
            }
        }
        entry.record.finished_at = Some(now_unix());
        let _ = save_summary(&dir, &entry.record);
        prune(&dir, &mut entries);
    }
}

impl Engine {
    /// Runs the work behind a job request, streaming progress, and returns
    /// its result as JSON for the job record.
    fn perform(&self, request: JobRequest, on_event: &mut dyn FnMut(ApplyEvent)) -> Result<Value> {
        Ok(match request {
            JobRequest::Apply {
                resolutions,
                layers,
            } => serde_json::to_value(self.apply_layers_with(&resolutions, &layers, on_event)?)?,
            JobRequest::ApplyPackages { backend } => {
                serde_json::to_value(self.apply_packages_with(Some(backend), on_event)?)?
            }
            JobRequest::Nix { action } => {
                self.run_nix(action, on_event)?;
                Value::Null
            }
            JobRequest::NixPlanSwitch => serde_json::to_value(self.nix_plan_switch(on_event)?)?,
            JobRequest::NixSwitch { fingerprint } => {
                self.nix_switch(&fingerprint, on_event)?;
                Value::Null
            }
            JobRequest::Maintenance { action } => {
                serde_json::to_value(self.run_maintenance(action, on_event)?)?
            }
            JobRequest::UpgradePackage { kind, name } => {
                self.upgrade(kind, &name, on_event)?;
                Value::Null
            }
        })
    }
}

fn advance(progress: &mut Option<JobProgress>, event: &ApplyEvent) {
    match event {
        ApplyEvent::Stage { label, total } => {
            *progress = Some(JobProgress {
                stage: label.clone(),
                index: 0,
                total: *total,
                command: None,
            });
        }
        ApplyEvent::Step {
            index,
            text,
            command,
        } => {
            let current = progress.get_or_insert_with(JobProgress::default);
            current.index = *index;
            if current.total < *index {
                current.total = *index;
            }
            current.command = command.then(|| text.clone());
        }
        ApplyEvent::Output { .. } => {}
    }
}

fn snapshot_of(entry: &Entry, after: Option<u64>) -> JobSnapshot {
    let events: Vec<JobEvent> = match after {
        Some(after) => entry
            .events
            .iter()
            .filter(|e| e.seq > after)
            .take(MAX_BATCH)
            .cloned()
            .collect(),
        None => {
            let skip = entry.events.len().saturating_sub(MAX_BATCH);
            entry.events.iter().skip(skip).cloned().collect()
        }
    };
    JobSnapshot {
        id: entry.record.id.clone(),
        kind: entry.record.kind,
        label: entry.record.label.clone(),
        mutating: entry.record.mutating,
        status: entry.record.status,
        progress: entry.record.progress.clone(),
        events,
        last_seq: entry.last_seq,
        result: entry.record.result.clone(),
        error: entry.record.error.clone(),
        started_at: entry.record.started_at,
        finished_at: entry.record.finished_at,
    }
}

fn save_summary(dir: &Path, record: &JobRecord) -> Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("jobs: create {}", dir.display()))?;
    let path = dir.join(format!("{}.json", record.id));
    let tmp = dir.join(format!("{}.json.tmp", record.id));
    fs::write(&tmp, serde_json::to_vec_pretty(record)?)
        .with_context(|| format!("jobs: write {}", tmp.display()))?;
    fs::rename(&tmp, &path).with_context(|| format!("jobs: write {}", path.display()))
}

fn read_events(path: &Path) -> VecDeque<JobEvent> {
    let Ok(file) = File::open(path) else {
        return VecDeque::new();
    };
    let mut events = VecDeque::new();
    for line in BufReader::new(file).lines() {
        let Ok(line) = line else {
            break;
        };
        // A line cut short by a crash is skipped; the rest still loads.
        let Ok(event) = serde_json::from_str::<JobEvent>(&line) else {
            continue;
        };
        if events.len() == MAX_EVENTS {
            events.pop_front();
        }
        events.push_back(event);
    }
    events
}

fn prune(dir: &Path, entries: &mut BTreeMap<String, Entry>) {
    while entries.len() > KEEP_JOBS {
        let oldest = entries
            .iter()
            .filter(|(_, e)| e.record.status != JobStatus::Running)
            .min_by(|(a_id, a), (b_id, b)| {
                a.record
                    .started_at
                    .cmp(&b.record.started_at)
                    .then_with(|| a_id.cmp(b_id))
            })
            .map(|(id, _)| id.clone());
        let Some(id) = oldest else {
            break;
        };
        entries.remove(&id);
        let _ = fs::remove_file(dir.join(format!("{id}.json")));
        let _ = fs::remove_file(dir.join(format!("{id}.log")));
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "unknown panic".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Context;
    use crate::runner::fake::Fake;
    use std::sync::mpsc;
    use std::time::Duration;

    fn fixture() -> (tempfile::TempDir, Context) {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let repo = dir.path().join("repo");
        let state_dir = dir.path().join("state");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&repo).unwrap();
        fs::write(
            repo.join("kitout.yaml"),
            "version: 1\nhosts:\n  mac:\n    profiles: []\n",
        )
        .unwrap();
        let ctx = Context {
            repo,
            host: "mac".into(),
            home,
            state_dir,
        };
        (dir, ctx)
    }

    fn brew_fake() -> Arc<Fake> {
        Arc::new(Fake::new(&["brew"], &[]).with_lines(
            "brew",
            &["update"],
            &["Already up-to-date.", "Updated 1 tap."],
        ))
    }

    fn wait_for(jobs: &Jobs, id: &str) -> JobSnapshot {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let snapshot = jobs.snapshot(id, None).unwrap();
            if snapshot.status != JobStatus::Running {
                return snapshot;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "job {id} did not finish"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_job_records_progress_events_and_result() {
        let (_dir, ctx) = fixture();
        let jobs = Jobs::new(&ctx.state_dir).unwrap();
        let fake = brew_fake();
        let started = jobs
            .start_with(
                ctx.clone(),
                JobRequest::Maintenance {
                    action: Maintenance::BrewUpdate,
                },
                move |ctx| Engine::with_executor(ctx, fake),
            )
            .unwrap();

        assert_eq!(started.label, "Homebrew Update");
        assert_eq!(started.kind, JobKind::Maintenance);
        assert_eq!(started.status, JobStatus::Running);
        assert!(started.mutating);
        assert!(started.events.is_empty());

        let done = wait_for(&jobs, &started.id);
        assert_eq!(done.status, JobStatus::Succeeded);
        assert_eq!(done.result, Some(serde_json::json!("done")));
        assert!(done.error.is_none());
        assert!(done.finished_at.is_some());

        let seqs: Vec<u64> = done.events.iter().map(|e| e.seq).collect();
        assert_eq!(seqs, [1, 2, 3, 4]);
        assert_eq!(done.last_seq, 4);
        assert!(matches!(
            &done.events[0].event,
            ApplyEvent::Stage { label, total } if label == "Update" && *total == 1
        ));
        assert!(matches!(
            &done.events[1].event,
            ApplyEvent::Step { index: 1, text, command: true } if text == "brew update"
        ));
        assert!(matches!(
            &done.events[2].event,
            ApplyEvent::Output { stderr: false, text } if text == "Already up-to-date."
        ));
        assert_eq!(
            done.progress,
            Some(JobProgress {
                stage: "Update".into(),
                index: 1,
                total: 1,
                command: Some("brew update".into()),
            })
        );
        assert!(jobs.current().is_none());
    }

    #[test]
    fn snapshots_page_events_with_a_cursor() {
        let (_dir, ctx) = fixture();
        let jobs = Jobs::new(&ctx.state_dir).unwrap();
        let fake = brew_fake();
        let started = jobs
            .start_with(
                ctx.clone(),
                JobRequest::Maintenance {
                    action: Maintenance::BrewUpdate,
                },
                move |ctx| Engine::with_executor(ctx, fake),
            )
            .unwrap();
        wait_for(&jobs, &started.id);

        let all = jobs.snapshot(&started.id, None).unwrap();
        let after_first = jobs.snapshot(&started.id, Some(1)).unwrap();
        assert_eq!(after_first.events.len(), 3);
        assert!(after_first.events.iter().all(|e| e.seq > 1));
        assert_eq!(after_first.last_seq, all.last_seq);

        let after_last = jobs.snapshot(&started.id, Some(all.last_seq)).unwrap();
        assert!(after_last.events.is_empty());
        assert_eq!(after_last.status, JobStatus::Succeeded);

        let unknown = jobs.snapshot("no-such-job", None).unwrap_err();
        assert!(unknown.to_string().contains("no job"));
    }

    #[test]
    fn snapshots_return_at_most_a_batch() {
        let (_dir, ctx) = fixture();
        let jobs = Jobs::new(&ctx.state_dir).unwrap();
        let mut events = VecDeque::new();
        for seq in 1..=2100u64 {
            events.push_back(JobEvent {
                seq,
                event: ApplyEvent::Output {
                    stderr: false,
                    text: format!("line {seq}"),
                },
            });
        }
        let entry = Entry {
            record: JobRecord {
                id: "job".into(),
                kind: JobKind::Nix,
                label: "Collect garbage".into(),
                mutating: true,
                status: JobStatus::Succeeded,
                progress: None,
                result: None,
                error: None,
                started_at: 1,
                finished_at: Some(2),
            },
            events,
            next_seq: 2101,
            last_seq: 2100,
            loaded: true,
            log: None,
        };
        let tail = snapshot_of(&entry, None);
        assert_eq!(tail.events.len(), MAX_BATCH);
        assert_eq!(tail.events.first().unwrap().seq, 101);
        assert_eq!(tail.events.last().unwrap().seq, 2100);
        assert_eq!(tail.last_seq, 2100);

        let page = snapshot_of(&entry, Some(50));
        assert_eq!(page.events.len(), MAX_BATCH);
        assert_eq!(page.events.first().unwrap().seq, 51);
        assert_eq!(page.events.last().unwrap().seq, 2050);
        let rest = snapshot_of(&entry, Some(2050));
        assert_eq!(rest.events.len(), 50);
        let _ = jobs;
    }

    #[test]
    fn a_reloaded_store_keeps_finished_jobs_and_their_logs() {
        let (_dir, ctx) = fixture();
        let jobs = Jobs::new(&ctx.state_dir).unwrap();
        let fake = brew_fake();
        let started = jobs
            .start_with(
                ctx.clone(),
                JobRequest::Maintenance {
                    action: Maintenance::BrewUpdate,
                },
                move |ctx| Engine::with_executor(ctx, fake),
            )
            .unwrap();
        let done = wait_for(&jobs, &started.id);

        let reloaded = Jobs::new(&ctx.state_dir).unwrap();
        assert!(reloaded.current().is_none());
        let latest = reloaded.latest().unwrap();
        assert_eq!(latest.id, started.id);
        assert_eq!(latest.status, JobStatus::Succeeded);
        assert!(!latest.events.is_empty());
        let snapshot = reloaded.snapshot(&started.id, None).unwrap();
        assert_eq!(snapshot.status, JobStatus::Succeeded);
        assert_eq!(snapshot.result, done.result);
        assert_eq!(snapshot.last_seq, done.last_seq);
        let texts: Vec<_> = snapshot
            .events
            .iter()
            .map(|e| match &e.event {
                ApplyEvent::Output { text, .. } => text.clone(),
                other => format!("{other:?}"),
            })
            .collect();
        assert!(texts.contains(&"Updated 1 tap.".to_string()));
    }

    #[test]
    fn a_job_left_running_is_marked_interrupted_on_load() {
        let (_dir, ctx) = fixture();
        let dir = ctx.state_dir.join("jobs");
        let record = JobRecord {
            id: "0000000000001-1-0000".into(),
            kind: JobKind::Apply,
            label: "Apply changes".into(),
            mutating: true,
            status: JobStatus::Running,
            progress: None,
            result: None,
            error: None,
            started_at: 1,
            finished_at: None,
        };
        save_summary(&dir, &record).unwrap();
        fs::write(
            dir.join(format!("{}.log", record.id)),
            "{\"seq\":1,\"type\":\"stage\",\"label\":\"files\",\"total\":2}\n",
        )
        .unwrap();

        let jobs = Jobs::new(&ctx.state_dir).unwrap();
        assert!(jobs.current().is_none());
        let latest = jobs.latest().unwrap();
        assert_eq!(latest.id, record.id);
        assert_eq!(latest.status, JobStatus::Interrupted);
        assert_eq!(latest.events.len(), 1);
        let snapshot = jobs.snapshot(&record.id, None).unwrap();
        assert_eq!(snapshot.status, JobStatus::Interrupted);
        assert_eq!(snapshot.events.len(), 1);
        assert_eq!(snapshot.last_seq, 1);

        let on_disk: JobRecord =
            serde_json::from_slice(&fs::read(dir.join(format!("{}.json", record.id))).unwrap())
                .unwrap();
        assert_eq!(on_disk.status, JobStatus::Interrupted);
    }

    #[test]
    fn one_mutating_job_runs_at_a_time() {
        let (_dir, ctx) = fixture();
        let jobs = Jobs::new(&ctx.state_dir).unwrap();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let fake = brew_fake();
        let running = jobs
            .start_with(
                ctx.clone(),
                JobRequest::Maintenance {
                    action: Maintenance::BrewUpdate,
                },
                move |ctx| {
                    let _ = release_rx.recv();
                    Engine::with_executor(ctx, fake)
                },
            )
            .unwrap();

        let current = jobs.current().expect("a running job");
        assert_eq!(current.id, running.id);

        let second_fake = brew_fake();
        let rejected = jobs
            .start_with(
                ctx.clone(),
                JobRequest::Apply {
                    resolutions: BTreeMap::new(),
                    layers: Vec::new(),
                },
                move |ctx| Engine::with_executor(ctx, second_fake),
            )
            .unwrap_err();
        assert!(
            rejected
                .to_string()
                .contains("Homebrew Update is already running"),
            "{rejected:#}"
        );

        // So does another store on the same state dir (another process).
        let other = Jobs::new(&ctx.state_dir).unwrap();
        let third_fake = brew_fake();
        let outside = other
            .start_with(
                ctx.clone(),
                JobRequest::Maintenance {
                    action: Maintenance::BrewUpdate,
                },
                move |ctx| Engine::with_executor(ctx, third_fake),
            )
            .unwrap_err();
        assert!(
            outside
                .to_string()
                .contains("another operation is already running"),
            "{outside:#}"
        );

        // Read-only work is not blocked.
        let preview_fake = brew_fake();
        let preview = jobs
            .start_with(ctx.clone(), JobRequest::NixPlanSwitch, move |ctx| {
                Engine::with_executor(ctx, preview_fake)
            })
            .unwrap();
        assert!(!preview.mutating);

        release_tx.send(()).unwrap();
        let done = wait_for(&jobs, &running.id);
        assert_eq!(done.status, JobStatus::Succeeded);
        // `current` keeps reporting the mutating job while read-only work runs.
        assert!(wait_for(&jobs, &preview.id).status != JobStatus::Running);
    }

    #[test]
    fn the_operation_lock_is_released_when_dropped() {
        let (_dir, ctx) = fixture();
        let lock = OperationLock::acquire(&ctx.state_dir).unwrap();
        let err = OperationLock::acquire(&ctx.state_dir).err().unwrap();
        assert!(err.to_string().contains("already running"), "{err:#}");
        drop(lock);
        OperationLock::acquire(&ctx.state_dir).unwrap();
    }

    #[test]
    fn events_are_retained_to_the_cap() {
        let (_dir, ctx) = fixture();
        let jobs = Jobs::new(&ctx.state_dir).unwrap();
        jobs.lock().insert(
            "job".into(),
            Entry {
                record: JobRecord {
                    id: "job".into(),
                    kind: JobKind::Nix,
                    label: "Collect garbage".into(),
                    mutating: true,
                    status: JobStatus::Running,
                    progress: None,
                    result: None,
                    error: None,
                    started_at: 1,
                    finished_at: None,
                },
                events: VecDeque::new(),
                next_seq: 1,
                last_seq: 0,
                loaded: true,
                log: None,
            },
        );
        for i in 0..MAX_EVENTS + 5 {
            jobs.push_event(
                "job",
                ApplyEvent::Output {
                    stderr: false,
                    text: format!("line {i}"),
                },
            );
        }
        let snapshot = jobs.snapshot("job", None).unwrap();
        assert_eq!(snapshot.last_seq, (MAX_EVENTS + 5) as u64);
        assert_eq!(snapshot.events.len(), MAX_BATCH);
        assert_eq!(snapshot.events.last().unwrap().seq, (MAX_EVENTS + 5) as u64);
        let entries = jobs.lock();
        assert_eq!(entries["job"].events.len(), MAX_EVENTS);
        assert_eq!(entries["job"].events.front().unwrap().seq, 6);
    }

    #[test]
    fn a_panicking_job_fails_instead_of_staying_running() {
        let (_dir, ctx) = fixture();
        let jobs = Jobs::new(&ctx.state_dir).unwrap();
        let started = jobs
            .start_with(
                ctx.clone(),
                JobRequest::Nix {
                    action: NixAction::CollectGarbage,
                },
                move |_ctx| -> Result<Engine> { panic!("boom") },
            )
            .unwrap();
        let done = wait_for(&jobs, &started.id);
        assert_eq!(done.status, JobStatus::Failed);
        assert!(done.error.unwrap().contains("boom"));
        assert!(jobs.current().is_none());
    }
}
