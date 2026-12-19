import { CheckCircle2, ChevronLeft, RotateCw } from "lucide-solid";
import { createMemo, createSignal, For, Show } from "solid-js";
import { ActionBadge, ActionIcon } from "../components/action";
import { ApplyLogDialog, ApplyProgressBar, useApplyLog } from "../components/apply-log";
import { DiffView } from "../components/diff-view";
import { EmptyState, PageHeader } from "../components/page";
import { Button } from "../components/ui/button";
import {
  errorMessage,
  type Action,
  type ApplyEvent,
  type ApplyReport,
  type Mode,
  type Plan,
  type Resolution,
} from "../lib/api";
import { cn } from "../lib/cn";

const order: Action[] = ["conflict", "create", "update", "remove", "blocked"];
const groupLabel: Record<Action, string> = {
  conflict: "Needs a decision",
  create: "New",
  update: "Changed",
  remove: "To remove",
  blocked: "Blocked",
  ok: "Up to date",
};

/** One row of the change list, whatever section it came from. */
interface Change {
  id: string;
  action: Action;
  title: string;
  /** The identifier behind a friendly title, when they differ. */
  identifier: string | null;
  section: "file" | "package" | "macOS";
  kind: string;
  source: string | null;
  mode: Mode | null;
  profile: string | null;
  reason: string | null;
  diff: string | null;
  canAdopt: boolean;
  /** Conflicts are the only rows apply asks about. */
  resolvable: boolean;
}

function changesOf(plan: Plan | undefined): Change[] {
  if (!plan) return [];
  return [
    ...plan.items.map((i) => ({
      id: i.id,
      action: i.action,
      title: i.target,
      identifier: null,
      section: "file" as const,
      kind: i.mode ?? "file",
      source: i.source,
      mode: i.mode,
      profile: i.profile,
      reason: i.reason,
      diff: i.diff,
      canAdopt: i.canAdopt,
      resolvable: true,
    })),
    ...plan.packages.map((i) => ({
      id: i.id,
      action: i.action,
      title: i.displayName ?? (i.version ? `${i.name}@${i.version}` : i.name),
      identifier: i.displayName ? i.name : null,
      section: "package" as const,
      kind: i.kind,
      source: null,
      mode: null,
      profile: i.profile,
      reason: i.reason,
      diff: null,
      canAdopt: false,
      resolvable: false,
    })),
    ...plan.macos.map((i) => ({
      id: i.id,
      action: i.action,
      title: i.target,
      identifier: null,
      section: "macOS" as const,
      kind: i.kind,
      source: null,
      mode: null,
      profile: null,
      reason: i.reason,
      diff: i.diff,
      canAdopt: false,
      resolvable: false,
    })),
  ];
}

export function ChangesView(props: {
  plan: Plan | undefined;
  loading: boolean;
  onRefresh: () => void;
  onApply: (
    r: Record<string, Resolution>,
    onEvent: (event: ApplyEvent) => void,
  ) => Promise<ApplyReport | undefined>;
}) {
  const [selected, setSelected] = createSignal<string | null>(null);
  const [resolutions, setResolutions] = createSignal<Record<string, Resolution>>({});
  const [applying, setApplying] = createSignal(false);
  const [report, setReport] = createSignal<ApplyReport | null>(null);
  const [error, setError] = createSignal<string | null>(null);
  const applyLog = useApplyLog();

  const pending = createMemo(() =>
    changesOf(props.plan)
      .filter((i) => i.action !== "ok")
      .sort((a, b) => order.indexOf(a.action) - order.indexOf(b.action)),
  );
  const current = createMemo<Change | undefined>(
    () => pending().find((i) => i.id === selected()) ?? pending()[0],
  );
  const resolutionOf = (i: Change): Resolution => resolutions()[i.id] ?? "skip";
  const applyCount = createMemo(
    () =>
      pending().filter((i) =>
        i.action === "conflict" ? resolutionOf(i) !== "skip" : i.action !== "blocked",
      ).length,
  );

  const apply = async () => {
    setApplying(true);
    setError(null);
    setReport(null);
    applyLog.begin("changes");
    try {
      const r = await props.onApply(resolutions(), applyLog.onEvent);
      if (r) {
        setReport(r);
        setResolutions({});
        setSelected(null);
      }
    } catch (e) {
      applyLog.push({ kind: "error", text: errorMessage(e) });
      setError(errorMessage(e));
    } finally {
      setApplying(false);
    }
  };

  return (
    <div class="flex h-full flex-col">
      <PageHeader title="Changes" subtitle={`${pending().length} pending`}>
        <Button variant="ghost" size="icon" title="Refresh" onClick={props.onRefresh} disabled={props.loading}>
          <RotateCw class={cn(props.loading && "animate-spin")} />
        </Button>
        <Button onClick={apply} disabled={applying() || applyCount() === 0}>
          {applying() ? "Applying…" : `Apply ${applyCount()} change${applyCount() === 1 ? "" : "s"}`}
        </Button>
      </PageHeader>

      <Show when={applying()}>
        <ApplyProgressBar
          title="Applying"
          progress={applyLog.progress()}
          onShowLog={() => applyLog.setOpen(true)}
        />
      </Show>

      <Show when={report()}>
        {(r) => (
          <div class="flex flex-wrap items-center justify-between gap-2 border-b bg-success/10 px-4 py-2 text-xs">
            <span>
              Applied {r().results.filter((x) => x.outcome === "applied").length}, skipped{" "}
              {r().results.filter((x) => x.outcome === "skipped").length}, failed{" "}
              {r().results.filter((x) => x.outcome === "failed").length}.
              {r().backupDir && <span class="text-muted-foreground"> Backups in {r().backupDir}</span>}
            </span>
            <div class="flex items-center gap-2">
              <Button variant="ghost" size="sm" onClick={() => applyLog.setOpen(true)}>
                Log
              </Button>
              <Button variant="ghost" size="sm" onClick={() => setReport(null)}>
                Dismiss
              </Button>
            </div>
          </div>
        )}
      </Show>

      <Show when={error()}>
        <div class="flex flex-wrap items-center justify-between gap-2 border-b bg-danger/10 px-4 py-2 text-xs text-danger">
          <span class="selectable">{error()}</span>
          <Button variant="ghost" size="sm" onClick={() => applyLog.setOpen(true)}>
            Log
          </Button>
        </div>
      </Show>

      <Show
        when={pending().length > 0}
        fallback={
          <EmptyState icon={<CheckCircle2 />} title="Everything matches the repo">
            Files, packages and macOS settings on this machine are exactly what the repo describes.
          </EmptyState>
        }
      >
        <div class="flex min-h-0 flex-1">
          <div
            class={cn(
              // A phone has no room for two panes: the list fills the width and
              // steps aside while one change is open.
              "w-80 shrink-0 overflow-y-auto border-r py-2 max-md:w-full max-md:border-r-0",
              selected() && "max-md:hidden",
            )}
          >
            <For each={order}>
              {(action) => {
                const items = () => pending().filter((i) => i.action === action);
                return (
                  <Show when={items().length > 0}>
                    <div class="px-4 pt-2 pb-1 text-[11px] font-medium text-muted-foreground">
                      {groupLabel[action]} · {items().length}
                    </div>
                    <For each={items()}>
                      {(i) => (
                        <button
                          type="button"
                          onClick={() => setSelected(i.id)}
                          class={cn(
                            "mx-2 flex w-[calc(100%-1rem)] items-center gap-2 rounded-md px-2 py-1.5 text-left",
                            current()?.id === i.id ? "bg-accent" : "hover:bg-accent/60",
                          )}
                        >
                          <ActionIcon action={i.action} />
                          <div class="min-w-0 flex-1">
                            <div class="truncate font-mono text-[12px]">{i.title}</div>
                            <div class="truncate text-[11px] text-muted-foreground capitalize">
                              {i.action === "conflict" ? resolutionOf(i) : `${i.section} · ${i.kind}`}
                            </div>
                          </div>
                        </button>
                      )}
                    </For>
                  </Show>
                );
              }}
            </For>
          </div>

          <div class={cn("min-w-0 flex-1 overflow-y-auto", !selected() && "max-md:hidden")}>
            <Show when={current()}>
              {(i) => (
                <div class="space-y-4 p-4 sm:p-5">
                  <Button
                    variant="ghost"
                    size="sm"
                    class="-ml-2 md:hidden"
                    onClick={() => setSelected(null)}
                  >
                    <ChevronLeft /> All changes
                  </Button>
                  <div class="space-y-1">
                    <div class="flex items-center gap-2">
                      <span class="selectable font-mono text-sm font-medium">{i().title}</span>
                      <ActionBadge action={i().action} />
                    </div>
                    <div class="flex flex-wrap gap-x-4 text-xs text-muted-foreground">
                      <span>
                        {i().section === "file" ? "file" : i().section} <span class="text-foreground">{i().kind}</span>
                      </span>
                      <Show when={i().source}>
                        <span>
                          source <span class="font-mono text-foreground">{i().source}</span>
                        </span>
                      </Show>
                      <Show when={i().section === "file" && i().mode === "generated"}>
                        <span>written from packages.mise</span>
                      </Show>
                      <Show when={i().section === "file" && i().mode === "merge"}>
                        <span>keys merged into an existing config</span>
                      </Show>
                      <Show when={i().identifier}>
                        <span>
                          id <span class="font-mono text-foreground">{i().identifier}</span>
                        </span>
                      </Show>
                      <Show when={i().profile}>
                        <span>
                          profile <span class="text-foreground">{i().profile}</span>
                        </span>
                      </Show>
                    </div>
                    <Show when={i().reason}>
                      <div class="text-xs">{i().reason}</div>
                    </Show>
                  </div>

                  <Show when={i().action === "conflict" && i().resolvable}>
                    <div class="space-y-2 rounded-lg border p-3">
                      <div class="text-xs font-medium">How should loadout handle this file?</div>
                      <div class="inline-flex rounded-md border bg-muted p-0.5">
                        <For
                          each={
                            [
                              ["overwrite", "Overwrite", "Back up the file on disk, then write the repo version."],
                              ["adopt", "Adopt", "Copy the file on disk into the repo, then manage it."],
                              ["skip", "Skip", "Leave it alone for now."],
                            ] as const
                          }
                        >
                          {([value, label, hint]) => (
                            <button
                              type="button"
                              title={hint}
                              disabled={value === "adopt" && !i().canAdopt}
                              onClick={() => setResolutions({ ...resolutions(), [i().id]: value })}
                              class={cn(
                                "h-6 rounded px-3 text-xs font-medium disabled:opacity-40",
                                resolutionOf(i()) === value ? "bg-background shadow-sm" : "text-muted-foreground",
                              )}
                            >
                              {label}
                            </button>
                          )}
                        </For>
                      </div>
                      <div class="text-[11px] text-muted-foreground">
                        {resolutionOf(i()) === "overwrite"
                          ? "The current file is moved to the backups folder before writing."
                          : resolutionOf(i()) === "adopt"
                            ? "The repo source is replaced with what is on disk."
                            : "Nothing happens to this file on apply."}
                      </div>
                    </div>
                  </Show>

                  <Show
                    when={i().diff}
                    fallback={
                      <div class="text-xs text-muted-foreground">
                        {i().action === "create"
                          ? "This does not exist on the machine yet."
                          : "No text diff for this change."}
                      </div>
                    }
                  >
                    {(d) => <DiffView diff={d()} />}
                  </Show>
                </div>
              )}
            </Show>
          </div>
        </div>
      </Show>
      <ApplyLogDialog
        open={applyLog.open()}
        title="Apply log"
        lines={applyLog.log()}
        onClose={() => applyLog.setOpen(false)}
      />
    </div>
  );
}
