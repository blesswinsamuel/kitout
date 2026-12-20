import { createEffect, createSignal, For, Show } from "solid-js";
import { Loader2 } from "lucide-solid";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "./ui/dialog";
import { Banner } from "./banner";
import { Button } from "./ui/button";
import { cn } from "../lib/utils";
import type { ApplyEvent, ApplyReport, ApplyResult } from "../lib/api";

const LOG_LIMIT = 2000;

export interface LogLine {
  kind: "stage" | "command" | "output" | "error";
  text: string;
}

interface Progress {
  label: string;
  index: number;
  total: number;
  command: string;
}

/** Progress and log state for one apply, fed by the events core streams. */
export function useApplyLog() {
  const [log, setLog] = createSignal<LogLine[]>([]);
  const [progress, setProgress] = createSignal<Progress | null>(null);
  const [open, setOpen] = createSignal(false);

  const push = (line: LogLine) =>
    setLog((prev) => {
      const next = [...prev, line];
      return next.length > LOG_LIMIT ? next.slice(next.length - LOG_LIMIT) : next;
    });

  const begin = (label: string) => {
    setLog([]);
    setProgress({ label, index: 0, total: 0, command: "" });
  };

  const reset = () => {
    setProgress(null);
    setLog([]);
  };

  const onEvent = (event: ApplyEvent) => {
    if (event.type === "stage") {
      setProgress({ label: event.label, index: 0, total: event.total, command: "" });
      push({
        kind: "stage",
        text: `${event.label} · ${event.total} step${event.total === 1 ? "" : "s"}`,
      });
    } else if (event.type === "step") {
      setProgress((prev) => ({
        label: prev?.label ?? "",
        index: event.index,
        total: prev?.total ?? event.index,
        command: event.command ? event.text : "",
      }));
      push({ kind: event.command ? "command" : "output", text: event.text });
    } else {
      push({ kind: event.stderr ? "error" : "output", text: event.text });
    }
  };

  return { log, progress, open, setOpen, begin, reset, onEvent, push };
}

/** A thin bar above the content: what the apply is doing right now. */
export function ApplyProgressBar(props: {
  title: string;
  progress: Progress | null;
  onShowLog: () => void;
  class?: string;
}) {
  return (
    <Show when={props.progress}>
      {(p) => (
        <button
          type="button"
          class={cn(
            "flex w-full items-center gap-2 border-b bg-accent/40 px-4 py-2 text-left text-xs hover:bg-accent/70",
            props.class,
          )}
          onClick={props.onShowLog}
        >
          <Loader2 class="size-3.5 shrink-0 animate-spin text-muted-foreground" />
          <span class="shrink-0 font-medium">
            {props.title} {p().label}
          </span>
          <span class="shrink-0 text-muted-foreground">
            {p().index > 0
              ? `step ${p().index} of ${p().total}`
              : p().total > 0
                ? `${p().total} step${p().total === 1 ? "" : "s"}`
                : "starting…"}
          </span>
          <Show when={p().command}>
            <span class="truncate font-mono text-[11px] text-muted-foreground">{p().command}</span>
          </Show>
          <span class="ml-auto shrink-0 text-muted-foreground underline">Show log</span>
        </button>
      )}
    </Show>
  );
}

/** The outcome of an apply, with links to the log and a dismiss button. */
export function ApplyResultBanner(props: {
  report: ApplyReport;
  onShowLog: () => void;
  onDismiss: () => void;
}) {
  const count = (outcome: ApplyResult["outcome"]) =>
    props.report.results.filter((result) => result.outcome === outcome).length;
  return (
    <Banner
      tone="success"
      actions={
        <>
          <Button variant="ghost" size="sm" onClick={props.onShowLog}>
            Log
          </Button>
          <Button variant="ghost" size="sm" onClick={props.onDismiss}>
            Dismiss
          </Button>
        </>
      }
    >
      Applied {count("applied")}, skipped {count("skipped")}, failed {count("failed")}.
      {props.report.backupDir && (
        <span class="opacity-80"> Backups in {props.report.backupDir}</span>
      )}
    </Banner>
  );
}

export function ApplyErrorBanner(props: {
  message: string;
  onShowLog?: () => void;
  onDismiss?: () => void;
}) {
  return (
    <Banner
      tone="destructive"
      actions={
        <>
          <Show when={props.onShowLog}>
            <Button variant="ghost" size="sm" onClick={() => props.onShowLog?.()}>
              Log
            </Button>
          </Show>
          <Show when={props.onDismiss}>
            <Button variant="ghost" size="sm" onClick={() => props.onDismiss?.()}>
              Dismiss
            </Button>
          </Show>
        </>
      }
    >
      {props.message}
    </Banner>
  );
}

/** The full log of an apply, streamed while it ran. */
export function ApplyLogDialog(props: {
  open: boolean;
  title: string;
  lines: LogLine[];
  onClose: () => void;
}) {
  let box: HTMLDivElement | undefined;

  createEffect(() => {
    props.lines;
    if (!props.open) return;
    queueMicrotask(() => {
      if (box) box.scrollTop = box.scrollHeight;
    });
  });

  return (
    <Dialog
      open={props.open}
      onOpenChange={(open) => {
        if (!open) props.onClose();
      }}
    >
      <DialogContent class="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>{props.title}</DialogTitle>
        </DialogHeader>
        <div
          ref={(el) => (box = el)}
          class="selectable max-h-[60vh] overflow-auto rounded-md bg-muted/40 px-3 py-2 font-mono text-[11px] leading-5"
        >
          <Show
            when={props.lines.length > 0}
            fallback={<div class="text-muted-foreground">No output yet.</div>}
          >
            <For each={props.lines}>
              {(line) => (
                <div
                  class={cn(
                    "whitespace-pre-wrap break-words",
                    line.kind === "stage" &&
                      "mt-3 border-b pb-1 font-sans text-[11px] font-medium uppercase tracking-wide text-muted-foreground first:mt-0",
                    line.kind === "command" && "mt-2 font-medium text-foreground first:mt-0",
                    line.kind === "error" && "text-destructive",
                  )}
                >
                  {line.kind === "command" ? `$ ${line.text}` : line.text}
                </div>
              )}
            </For>
          </Show>
        </div>
      </DialogContent>
    </Dialog>
  );
}
