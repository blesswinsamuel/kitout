import { useSyncExternalStore } from "react";
import {
  api,
  inTauri,
  type ApplyEvent,
  type JobRequest,
  type JobSnapshot,
} from "./api";

export interface LogLine {
  kind: "stage" | "command" | "output" | "error";
  text: string;
}

/** How many lines the log keeps in memory; older ones fall off the top. */
const LOG_LIMIT = 2000;
/** How often the UI asks the backend what a running job has done. */
const POLL_MS = 300;
/** Give up following a job after this many failed polls in a row. */
const MAX_POLL_FAILURES = 5;
const DISMISSED_KEY = "kitout.ui.dismissedJob";

function lineOf(event: ApplyEvent): LogLine {
  if (event.type === "stage") {
    return {
      kind: "stage",
      text: `${event.label} · ${event.total} step${event.total === 1 ? "" : "s"}`,
    };
  }
  if (event.type === "step") {
    return { kind: event.command ? "command" : "output", text: event.text };
  }
  return { kind: event.stderr ? "error" : "output", text: event.text };
}

function readDismissed(): string | null {
  try {
    return localStorage.getItem(DISMISSED_KEY);
  } catch {
    return null;
  }
}

function storeDismissed(id: string) {
  try {
    localStorage.setItem(DISMISSED_KEY, id);
  } catch {
    // Only remembered for this page then.
  }
}

export interface JobsStoreSnapshot {
  current: JobSnapshot | null;
  lines: LogLine[];
  logOpen: boolean;
  dismissed: string | null;
  running: boolean;
}

let state: JobsStoreSnapshot = {
  current: null,
  lines: [],
  logOpen: false,
  dismissed: readDismissed(),
  running: false,
};

const listeners = new Set<() => void>();

function emit(patch: Partial<JobsStoreSnapshot>) {
  const nextCurrent = patch.current !== undefined ? patch.current : state.current;
  state = {
    ...state,
    ...patch,
    running: nextCurrent?.status === "running",
  };
  for (const listener of listeners) listener();
}

let cursor = 0;
let generation = 0;
let timer: ReturnType<typeof setTimeout> | undefined;
let streamAbort: AbortController | undefined;
let resuming = false;
let failures = 0;
let waiters: { id: string; resolve: (snapshot: JobSnapshot) => void }[] = [];

function resolveWaiters(snapshot: JobSnapshot) {
  const settling = waiters.filter((waiter) => waiter.id === snapshot.id);
  if (settling.length === 0) return;
  waiters = waiters.filter((waiter) => waiter.id !== snapshot.id);
  for (const waiter of settling) waiter.resolve(snapshot);
}

function appendLines(incoming: LogLine[]) {
  if (incoming.length === 0) return;
  const next = [...state.lines, ...incoming];
  emit({
    lines: next.length > LOG_LIMIT ? next.slice(next.length - LOG_LIMIT) : next,
  });
}

function stripEvents(snapshot: JobSnapshot): JobSnapshot {
  return { ...snapshot, events: [] };
}

function adopt(snapshot: JobSnapshot, reset: boolean) {
  const previous = state.current;
  if (previous && previous.id !== snapshot.id) resolveWaiters(previous);
  generation += 1;
  failures = 0;
  if (timer) {
    clearTimeout(timer);
    timer = undefined;
  }
  if (streamAbort) {
    streamAbort.abort();
    streamAbort = undefined;
  }
  if (reset) {
    const events = snapshot.events ?? [];
    cursor = events.length > 0 ? events[events.length - 1].seq : 0;
    emit({
      lines: events.map(lineOf).slice(-LOG_LIMIT),
      logOpen: false,
      current: stripEvents(snapshot),
    });
  } else {
    emit({ current: stripEvents(snapshot) });
  }
  if (snapshot.status === "running") {
    follow(snapshot.id, generation);
  } else {
    resolveWaiters(snapshot);
  }
}

function follow(id: string, gen: number) {
  if (inTauri) {
    schedule(id, gen, POLL_MS);
    return;
  }
  const controller = new AbortController();
  streamAbort = controller;
  void api
    .jobsStream(
      id,
      cursor,
      (next) => {
        if (gen !== generation) return;
        failures = 0;
        appendLines(next.events.map(lineOf));
        if (next.events.length > 0) {
          cursor = next.events[next.events.length - 1].seq;
        }
        emit({ current: stripEvents(next) });
        if (next.status !== "running") {
          streamAbort = undefined;
          controller.abort();
          resolveWaiters(next);
        }
      },
      controller.signal,
    )
    .then(() => {
      if (gen !== generation || controller.signal.aborted) return;
      streamAbort = undefined;
      if (state.current?.id === id && state.current.status === "running") {
        schedule(id, gen, POLL_MS);
      }
    })
    .catch(() => {
      if (gen !== generation || controller.signal.aborted) return;
      streamAbort = undefined;
      schedule(id, gen, POLL_MS);
    });
}

function schedule(id: string, gen: number, delay: number) {
  if (timer) clearTimeout(timer);
  timer = setTimeout(() => {
    timer = undefined;
    void poll(id, gen);
  }, delay);
}

async function poll(id: string, gen: number) {
  if (gen !== generation) return;
  const followed = state.current;
  if (!followed || followed.id !== id) return;
  try {
    const next = await api.jobsGet(id, cursor);
    if (gen !== generation) return;
    failures = 0;
    appendLines(next.events.map(lineOf));
    if (next.events.length > 0) {
      cursor = next.events[next.events.length - 1].seq;
    }
    emit({ current: stripEvents(next) });
    if (next.status === "running") {
      schedule(id, gen, POLL_MS);
    } else {
      resolveWaiters(next);
    }
  } catch (e) {
    if (gen !== generation) return;
    failures += 1;
    if (failures < MAX_POLL_FAILURES) {
      schedule(id, gen, POLL_MS * failures * 2);
      return;
    }
    const stopped: JobSnapshot = {
      ...followed,
      status: "interrupted",
      error: e instanceof Error ? e.message : String(e),
    };
    emit({ current: stopped });
    resolveWaiters(stopped);
  }
}

/** Starts a job and resolves with its final snapshot once it stops running. */
async function start(request: JobRequest): Promise<JobSnapshot> {
  const snapshot = await api.jobsStart(request);
  return new Promise<JobSnapshot>((resolve) => {
    waiters.push({ id: snapshot.id, resolve });
    adopt(snapshot, true);
  });
}

/**
 * Picks up the job the backend already has, so a reloaded or reopened UI shows
 * it instead of losing it.
 */
async function resume() {
  if (resuming || state.current?.status === "running") return;
  resuming = true;
  try {
    const latest = await api.jobsLatest();
    if (!latest) return;
    const shown = state.current;
    if (shown?.status === "running") return;
    if (shown?.id === latest.id && shown?.status === latest.status) return;
    adopt(latest, shown?.id !== latest.id);
  } catch {
    // Nothing to resume when the backend cannot be reached; the app gate
    // reports that itself.
  } finally {
    resuming = false;
  }
}

function dismiss() {
  const job = state.current;
  if (!job) return;
  storeDismissed(job.id);
  emit({ dismissed: job.id });
}

function setLogOpen(open: boolean) {
  emit({ logOpen: open });
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function getSnapshot(): JobsStoreSnapshot {
  return state;
}

/** React hook to subscribe to the active backend job state. */
export function useJobs(): JobsStoreSnapshot {
  return useSyncExternalStore(subscribe, getSnapshot);
}

/** Imperative controls for starting, resuming, and viewing jobs. */
export const jobs = {
  start,
  resume,
  dismiss,
  setLogOpen,
  getSnapshot,
};
