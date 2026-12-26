import { Button } from "@/components/ui/button";
import type { ApplyReport, JobSnapshot } from "@/lib/api";
import { jobs, useJobs } from "@/lib/jobs";
import {
  ApplyErrorBanner,
  ApplyLogDialog,
  ApplyProgressBar,
  ApplyResultBanner,
} from "./apply-log";
import { Banner } from "./banner";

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
    return job.result === "reported"
      ? `${job.label} reported findings.`
      : `${job.label} finished.`;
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
  const { current: job, lines, logOpen, dismissed } = useJobs();
  const finished =
    job && job.status !== "running" && job.id !== dismissed ? job : null;
  const showLog = () => jobs.setLogOpen(true);

  return (
    <>
      {job?.status === "running" && (
        <ApplyProgressBar
          label={job.label}
          progress={job.progress}
          onShowLog={showLog}
        />
      )}

      {finished && (
        finished.status === "failed" || finished.status === "interrupted" ? (
          <ApplyErrorBanner
            message={errorText(finished)}
            onShowLog={lines.length > 0 ? showLog : undefined}
            onDismiss={jobs.dismiss}
          />
        ) : finished.kind === "apply" || finished.kind === "applyPackages" ? (
          <ApplyResultBanner
            report={finished.result as ApplyReport}
            onShowLog={showLog}
            onDismiss={jobs.dismiss}
          />
        ) : finished.kind !== "nixPlanSwitch" ? (
          <Banner
            tone="success"
            actions={
              <>
                <Button variant="ghost" size="sm" className="h-6 px-2 text-xs" onClick={showLog}>
                  Log
                </Button>
                <Button variant="ghost" size="sm" className="h-6 px-2 text-xs" onClick={jobs.dismiss}>
                  Dismiss
                </Button>
              </>
            }
          >
            {successText(finished)}
          </Banner>
        ) : null
      )}

      <ApplyLogDialog
        open={logOpen}
        title={`${job?.label ?? "Job"} log`}
        lines={lines}
        onClose={() => jobs.setLogOpen(false)}
      />
    </>
  );
}
