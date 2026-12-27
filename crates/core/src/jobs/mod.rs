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
mod tests;
