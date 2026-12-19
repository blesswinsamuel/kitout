import { createEffect, createMemo, createSignal, For, Show } from "solid-js";
import { ActionBadge } from "../components/action";
import { ApplyLogDialog, ApplyProgressBar, useApplyLog } from "../components/apply-log";
import { PageHeader } from "../components/page";
import { Badge } from "../components/ui/badge";
import { Button } from "../components/ui/button";
import { SegmentedTabs, Tabs } from "../components/ui/tabs";
import {
  errorMessage,
  type Action,
  type ApplyEvent,
  type ApplyReport,
  type PackageBackend,
  type PackageItem,
  type PackageKind,
  type Plan,
} from "../lib/api";
import { cn } from "../lib/cn";

const backends: { id: PackageBackend; label: string; kinds: PackageKind[] }[] = [
  { id: "brew", label: "Homebrew", kinds: ["formula", "cask", "tap"] },
  { id: "mas", label: "Mac App Store", kinds: ["mas"] },
  { id: "mise", label: "mise", kinds: ["mise"] },
];

const isChange = (action: Action) => action === "create" || action === "update" || action === "remove";

const kindLabels: Record<PackageKind, string> = {
  formula: "Formulae",
  cask: "Casks",
  tap: "Taps",
  mas: "Apps",
  mise: "Tools",
};

function PackageRow(props: { item: PackageItem }) {
  const pruned = () => props.item.action === "remove";
  return (
    <tr class={cn("hover:bg-accent/40", pruned() && "bg-danger/5 hover:bg-danger/10")}>
      <td class="selectable px-4 py-1.5">
        <Show
          when={props.item.displayName}
          fallback={<span class="font-mono text-[12px]">{props.item.name}</span>}
        >
          {(name) => (
            <>
              <div class="text-[12px]">{name()}</div>
              <div class="font-mono text-[11px] text-muted-foreground">{props.item.name}</div>
            </>
          )}
        </Show>
        <Show when={props.item.reason}>
          <div class="text-[11px] text-muted-foreground">{props.item.reason}</div>
        </Show>
      </td>
      <td class="px-4 py-1.5 text-xs text-muted-foreground">{props.item.version}</td>
      <td class="px-4 py-1.5 text-xs">{props.item.profile}</td>
      <td class="px-4 py-1.5">
        <ActionBadge action={props.item.action} />
      </td>
    </tr>
  );
}

export function PackagesView(props: {
  plan: Plan | undefined;
  onReconcile: (
    backend: PackageBackend,
    onEvent: (event: ApplyEvent) => void,
  ) => Promise<ApplyReport>;
}) {
  const items = () => props.plan?.packages ?? [];
  const pending = () => items().filter((i) => i.action !== "ok").length;
  const removals = () => items().filter((i) => i.action === "remove");
  const rowsOf = (kinds: PackageKind[]) => items().filter((i) => kinds.includes(i.kind));
  const alertOf = (kinds: PackageKind[]) => rowsOf(kinds).some((i) => i.action !== "ok");

  const activeBackends = createMemo(() => backends.filter((b) => rowsOf(b.kinds).length > 0));
  const [backend, setBackend] = createSignal<PackageBackend | null>(null);

  createEffect(() => {
    const ids = activeBackends().map((b) => b.id);
    const current = backend();
    if (!current || !ids.includes(current)) setBackend(ids[0] ?? null);
  });

  const currentBackend = () => activeBackends().find((b) => b.id === backend());

  const [applying, setApplying] = createSignal(false);
  const [report, setReport] = createSignal<ApplyReport | null>(null);
  const [error, setError] = createSignal<string | null>(null);
  const applyLog = useApplyLog();

  const backendChanges = () => {
    const b = currentBackend();
    return b ? rowsOf(b.kinds).filter((i) => isChange(i.action)).length : 0;
  };

  const reconcile = async () => {
    const b = currentBackend();
    if (!b) return;
    setApplying(true);
    setError(null);
    setReport(null);
    applyLog.begin(b.label);
    try {
      setReport(await props.onReconcile(b.id, applyLog.onEvent));
    } catch (e) {
      applyLog.push({ kind: "error", text: errorMessage(e) });
      setError(errorMessage(e));
    } finally {
      setApplying(false);
    }
  };

  const subTabs = createMemo(() =>
    (currentBackend()?.kinds ?? [])
      .map((kind) => ({ kind, rows: items().filter((i) => i.kind === kind) }))
      .filter((t) => t.rows.length > 0),
  );
  const [kind, setKind] = createSignal<PackageKind | null>(null);

  createEffect(() => {
    const ids = subTabs().map((t) => t.kind);
    if (!kind() || !ids.includes(kind() as PackageKind)) setKind(ids[0] ?? null);
  });

  const rows = () => items().filter((i) => i.kind === kind());
  const declared = () => rows().filter((i) => i.action !== "remove");
  const pruned = () => rows().filter((i) => i.action === "remove");

  return (
    <div class="flex h-full flex-col">
      <PageHeader
        title="Packages"
        subtitle={pending() > 0 ? `${pending()} pending of ${items().length}` : `${items().length} managed`}
      >
        <Show when={removals().length > 0}>
          <Badge tone="danger">{removals().length} to prune</Badge>
        </Show>
        <Show when={backendChanges() > 0}>
          <Button size="sm" onClick={reconcile} disabled={applying()}>
            {applying() ? "Reconciling…" : `Reconcile ${currentBackend()?.label}`}
          </Button>
        </Show>
      </PageHeader>
      <Show when={applying()}>
        <ApplyProgressBar
          title="Reconciling"
          progress={applyLog.progress()}
          onShowLog={() => applyLog.setOpen(true)}
        />
      </Show>
      <Show when={report()}>
        {(r) => (
          <div class="flex items-center justify-between gap-4 border-b bg-success/10 px-4 py-2 text-xs">
            <span>
              Applied {r().results.filter((x) => x.outcome === "applied").length}, skipped{" "}
              {r().results.filter((x) => x.outcome === "skipped").length}, failed{" "}
              {r().results.filter((x) => x.outcome === "failed").length}.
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
        <div class="flex items-center justify-between gap-4 border-b bg-danger/10 px-4 py-2 text-xs text-danger">
          <span class="selectable">{error()}</span>
          <Button variant="ghost" size="sm" onClick={() => applyLog.setOpen(true)}>
            Log
          </Button>
        </div>
      </Show>
      <Show
        when={activeBackends().length > 0}
        fallback={
          <div class="px-4 py-6 text-xs text-muted-foreground">
            No packages yet. Add <span class="font-mono">packages.brew</span> or{" "}
            <span class="font-mono">packages.mise</span> to a profile in loadout.yaml.
          </div>
        }
      >
        <Tabs
          value={backend()}
          onChange={(id) => setBackend(id as PackageBackend)}
          tabs={activeBackends().map((b) => ({
            id: b.id,
            label: b.label,
            count: rowsOf(b.kinds).length,
            alert: alertOf(b.kinds),
          }))}
        />
        <Show when={subTabs().length > 1}>
          <SegmentedTabs
            value={kind()}
            onChange={(id) => setKind(id as PackageKind)}
            tabs={subTabs().map((t) => ({
              id: t.kind,
              label: kindLabels[t.kind],
              count: t.rows.length,
              alert: t.rows.some((i) => i.action !== "ok"),
            }))}
          />
        </Show>
        <div class="flex-1 overflow-auto">
          <table class="w-full text-left">
            <thead class="sticky top-0 bg-background text-[11px] text-muted-foreground">
              <tr class="border-b">
                <th class="px-4 py-2 font-medium">Name</th>
                <th class="px-4 py-2 font-medium">Version</th>
                <th class="px-4 py-2 font-medium">Profile</th>
                <th class="px-4 py-2 font-medium">Status</th>
              </tr>
            </thead>
            <tbody class="divide-y">
              <For each={declared()}>{(i) => <PackageRow item={i} />}</For>
              <Show when={pruned().length > 0}>
                <tr class="bg-danger/5">
                  <td colspan={4} class="px-4 py-1.5 text-[11px] font-medium text-danger">
                    Installed but not listed · {pruned().length} will be pruned
                  </td>
                </tr>
                <For each={pruned()}>{(i) => <PackageRow item={i} />}</For>
              </Show>
            </tbody>
          </table>
        </div>
      </Show>
      <ApplyLogDialog
        open={applyLog.open()}
        title={`${applyLog.progress()?.label ?? currentBackend()?.label ?? "Packages"} log`}
        lines={applyLog.log()}
        onClose={() => applyLog.setOpen(false)}
      />
    </div>
  );
}
