import { CheckCircle2, RotateCw } from "lucide-solid";
import { createMemo, createSignal, For, Show } from "solid-js";
import { ActionBadge, ActionIcon } from "../components/action";
import { DiffView } from "../components/diff-view";
import { EmptyState, PageHeader } from "../components/page";
import { Button } from "../components/ui/button";
import type { Action, ApplyReport, Plan, PlanItem, Resolution } from "../lib/api";
import { cn } from "../lib/cn";

const order: Action[] = ["conflict", "create", "update", "remove", "blocked"];
const groupLabel: Record<Action, string> = {
  conflict: "Needs a decision",
  create: "New",
  update: "Changed",
  remove: "Removed from repo",
  blocked: "Blocked",
  ok: "Up to date",
};

export function ChangesView(props: {
  plan: Plan | undefined;
  loading: boolean;
  onRefresh: () => void;
  onApply: (r: Record<string, Resolution>) => Promise<ApplyReport | undefined>;
}) {
  const [selected, setSelected] = createSignal<string | null>(null);
  const [resolutions, setResolutions] = createSignal<Record<string, Resolution>>({});
  const [applying, setApplying] = createSignal(false);
  const [report, setReport] = createSignal<ApplyReport | null>(null);

  const pending = createMemo(() =>
    (props.plan?.items ?? [])
      .filter((i) => i.action !== "ok")
      .sort((a, b) => order.indexOf(a.action) - order.indexOf(b.action)),
  );
  const current = createMemo<PlanItem | undefined>(
    () => pending().find((i) => i.id === selected()) ?? pending()[0],
  );
  const resolutionOf = (i: PlanItem): Resolution => resolutions()[i.id] ?? "skip";
  const applyCount = createMemo(
    () =>
      pending().filter((i) =>
        i.action === "conflict" ? resolutionOf(i) !== "skip" : i.action !== "blocked",
      ).length,
  );

  const apply = async () => {
    setApplying(true);
    try {
      const r = await props.onApply(resolutions());
      if (r) {
        setReport(r);
        setResolutions({});
      }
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

      <Show when={report()}>
        {(r) => (
          <div class="flex items-center justify-between gap-4 border-b bg-success/10 px-4 py-2 text-xs">
            <span>
              Applied {r().results.filter((x) => x.outcome === "applied").length}, skipped{" "}
              {r().results.filter((x) => x.outcome === "skipped").length}, failed{" "}
              {r().results.filter((x) => x.outcome === "failed").length}.
              {r().backupDir && <span class="text-muted-foreground"> Backups in {r().backupDir}</span>}
            </span>
            <Button variant="ghost" size="sm" onClick={() => setReport(null)}>
              Dismiss
            </Button>
          </div>
        )}
      </Show>

      <Show
        when={pending().length > 0}
        fallback={
          <EmptyState icon={<CheckCircle2 />} title="Everything matches the repo">
            Files on this machine are exactly what the repo describes.
          </EmptyState>
        }
      >
        <div class="flex min-h-0 flex-1">
          <div class="w-80 shrink-0 overflow-y-auto border-r py-2">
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
                            <div class="truncate font-mono text-[12px]">{i.target}</div>
                            <Show when={i.action === "conflict"}>
                              <div class="text-[11px] text-muted-foreground capitalize">{resolutionOf(i)}</div>
                            </Show>
                          </div>
                        </button>
                      )}
                    </For>
                  </Show>
                );
              }}
            </For>
          </div>

          <div class="min-w-0 flex-1 overflow-y-auto">
            <Show when={current()}>
              {(i) => (
                <div class="space-y-4 p-5">
                  <div class="space-y-1">
                    <div class="flex items-center gap-2">
                      <span class="selectable font-mono text-sm font-medium">{i().target}</span>
                      <ActionBadge action={i().action} />
                    </div>
                    <div class="flex flex-wrap gap-x-4 text-xs text-muted-foreground">
                      <Show when={i().source}>
                        <span>
                          source <span class="font-mono text-foreground">{i().source}</span>
                        </span>
                      </Show>
                      <Show when={i().mode}>
                        <span>mode {i().mode}</span>
                      </Show>
                      <Show when={i().profile}>
                        <span>profile {i().profile}</span>
                      </Show>
                    </div>
                    <Show when={i().reason}>
                      <div class="text-xs">{i().reason}</div>
                    </Show>
                  </div>

                  <Show when={i().action === "conflict"}>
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
                        {i().action === "create" ? "The file does not exist yet." : "No text diff for this change."}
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
    </div>
  );
}
