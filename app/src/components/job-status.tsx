import { Show } from "solid-js";
import {
  ApplyErrorBanner,
  ApplyLogDialog,
  ApplyProgressBar,
  ApplyResultBanner,
} from "./apply-log";
import { Banner } from "./banner";
import { Button } from "./ui/button";
import { jobs } from "../lib/jobs";
import type { ApplyReport, JobSnapshot } from "../lib/api";

function errorText(job: JobSnapshot): string {
  if (job.status === "interrupted") {
    return job.error
      ? `${job.label} was interrupted: ${job.error}`
      : `${job.label} was interrupted when kitout stopped.`;
  }
  return job.error ?? `${job.label} failed.`;
}

function successText(job: JobSnapshot): string {
  if (job.kind === "maintenance") {
    return job.result === "reported" ? `${job.label} reported findings.` : `${job.label} finished.`;
  }
  if (job.kind === "nix" && job.label === "Update flake inputs") {
    return "Flake inputs updated. Switch the system to apply them.";
  }
  return `${job.label} finished.`;
}

/**
 * The job the backend is running, and its outcome once it stops. Sits above
 * every view so progress and results survive navigating and reloading.
 */
export function JobStatus() {
  const job = () => jobs.current();
  const finished = () => {
    const current = job();
    if (!current || current.status === "running") return null;
    return current.id === jobs.dismissed() ? null : current;
  };
  const showLog = () => jobs.setLogOpen(true);
  return (
    <>
      <Show when={job()?.status === "running" ? job() : null}>
        {(running) => (
          <ApplyProgressBar
            label={running().label}
            progress={running().progress}
            onShowLog={showLog}
          />
        )}
      </Show>
      <Show when={finished()}>
        {(done) => (
          <Show
            when={done().status === "failed" || done().status === "interrupted"}
            fallback={
              <Show
                when={done().kind === "apply" || done().kind === "applyPackages"}
                fallback={
                  <Show when={done().kind !== "nixPlanSwitch"}>
                    <Banner
                      tone="success"
                      actions={
                        <>
                          <Button variant="ghost" size="sm" onClick={showLog}>
                            Log
                          </Button>
                          <Button variant="ghost" size="sm" onClick={jobs.dismiss}>
                            Dismiss
                          </Button>
                        </>
                      }
                    >
                      {successText(done())}
                    </Banner>
                  </Show>
                }
              >
                <ApplyResultBanner
                  report={done().result as ApplyReport}
                  onShowLog={showLog}
                  onDismiss={jobs.dismiss}
                />
              </Show>
            }
          >
            <ApplyErrorBanner
              message={errorText(done())}
              onShowLog={jobs.lines().length > 0 ? showLog : undefined}
              onDismiss={jobs.dismiss}
            />
          </Show>
        )}
      </Show>
      <ApplyLogDialog
        open={jobs.logOpen()}
        title={`${job()?.label ?? "Job"} log`}
        lines={jobs.lines()}
        onClose={() => jobs.setLogOpen(false)}
      />
    </>
  );
}
