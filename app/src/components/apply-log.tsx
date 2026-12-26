import { useEffect, useRef } from "react";
import { Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import type { ApplyReport, ApplyResult, JobProgress } from "@/lib/api";
import type { LogLine } from "@/lib/jobs";
import { cn } from "@/lib/utils";
import { Banner } from "./banner";

/** A thin bar above the content: what the job is doing right now. */
export function ApplyProgressBar({
  label,
  progress,
  onShowLog,
  className,
}: {
  label: string;
  progress: JobProgress | null;
  onShowLog: () => void;
  className?: string;
}) {
  const p: JobProgress = progress ?? { stage: "", index: 0, total: 0, command: null };
  return (
    <button
      type="button"
      className={cn(
        "flex w-full select-none items-center gap-2 border-b bg-accent/50 px-4 py-2 text-left text-xs transition-colors hover:bg-accent",
        className,
      )}
      onClick={onShowLog}
    >
      <Loader2 className="size-3.5 shrink-0 animate-spin text-primary" />
      <span className="shrink-0 font-medium">
        {label}
        {p.stage ? ` ${p.stage}` : ""}
      </span>
      <span className="shrink-0 text-muted-foreground tabular-nums">
        {p.index > 0
          ? `step ${p.index} of ${p.total}`
          : p.total > 0
            ? `${p.total} step${p.total === 1 ? "" : "s"}`
            : "starting…"}
      </span>
      {p.command && (
        <span className="truncate font-mono text-xs text-muted-foreground">{p.command}</span>
      )}
      <span className="ml-auto shrink-0 text-muted-foreground underline underline-offset-2">
        Show log
      </span>
    </button>
  );
}

/** The outcome of an apply, with links to the log and a dismiss button. */
export function ApplyResultBanner({
  report,
  onShowLog,
  onDismiss,
}: {
  report: ApplyReport;
  onShowLog: () => void;
  onDismiss: () => void;
}) {
  const count = (outcome: ApplyResult["outcome"]) =>
    report.results.filter((result) => result.outcome === outcome).length;
  return (
    <Banner
      tone="success"
      actions={
        <>
          <Button variant="ghost" size="sm" className="h-6 px-2 text-xs" onClick={onShowLog}>
            Log
          </Button>
          <Button variant="ghost" size="sm" className="h-6 px-2 text-xs" onClick={onDismiss}>
            Dismiss
          </Button>
        </>
      }
    >
      Applied {count("applied")}, skipped {count("skipped")}, failed {count("failed")}.
      {report.backupDir && (
        <span className="opacity-80"> Backups in {report.backupDir}</span>
      )}
    </Banner>
  );
}

export function ApplyErrorBanner({
  message,
  onShowLog,
  onDismiss,
}: {
  message: string;
  onShowLog?: () => void;
  onDismiss?: () => void;
}) {
  return (
    <Banner
      tone="destructive"
      actions={
        <>
          {onShowLog && (
            <Button variant="ghost" size="sm" className="h-6 px-2 text-xs" onClick={onShowLog}>
              Log
            </Button>
          )}
          {onDismiss && (
            <Button variant="ghost" size="sm" className="h-6 px-2 text-xs" onClick={onDismiss}>
              Dismiss
            </Button>
          )}
        </>
      }
    >
      {message}
    </Banner>
  );
}

/** The full log of an apply, streamed while it ran. */
export function ApplyLogDialog({
  open,
  title,
  lines,
  onClose,
}: {
  open: boolean;
  title: string;
  lines: LogLine[];
  onClose: () => void;
}) {
  const boxRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const el = boxRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [lines, open]);

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
        </DialogHeader>
        <div
          ref={boxRef}
          className="max-h-[60vh] overflow-auto rounded-md border bg-muted/40 px-3 py-2 font-mono text-xs leading-5"
        >
          {lines.length === 0 ? (
            <div className="text-muted-foreground">No output yet.</div>
          ) : (
            lines.map((line, index) => (
              <div
                key={index}
                className={cn(
                  "whitespace-pre-wrap break-words",
                  line.kind === "stage" &&
                    "mt-3 border-b pb-1 font-sans text-xs font-medium uppercase tracking-wide text-muted-foreground first:mt-0",
                  line.kind === "command" && "mt-2 font-medium text-foreground first:mt-0",
                  line.kind === "error" && "text-destructive",
                )}
              >
                {line.kind === "command" ? `$ ${line.text}` : line.text}
              </div>
            ))
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
