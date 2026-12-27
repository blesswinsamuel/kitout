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
