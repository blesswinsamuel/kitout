import { Package } from "lucide-solid";
import { createEffect, createMemo, createResource, createSignal, For, Show } from "solid-js";
import { ActionBadge } from "../components/action";
import { ApplyLogDialog, ApplyProgressBar, useApplyLog } from "../components/apply-log";
import { Banner } from "../components/banner";
import { EmptyState, PageHeader } from "../components/page";
import { Badge } from "../components/ui/badge";
import { Button } from "../components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "../components/ui/dialog";
import { Tabs, TabsList, TabsTrigger } from "../components/ui/tabs";
import {
  api,
  errorMessage,
  type Action,
  type ApplyEvent,
  type ApplyReport,
  type MaintenanceInfo,
  type PackageBackend,
  type PackageItem,
  type PackageKind,
  type Plan,
} from "../lib/api";
import { cn } from "../lib/utils";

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
  const outdated = () => props.item.action === "ok" && props.item.latest !== null;
  const version = () =>
    props.item.latest && props.item.version
      ? `${props.item.version} → ${props.item.latest}`
      : (props.item.version ?? props.item.latest);
  return (
    <tr class={cn("hover:bg-accent/40", pruned() && "bg-destructive/5 hover:bg-destructive/10")}>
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
        {/* The columns below fold into the name on a narrow screen. */}
        <div class="text-[11px] text-muted-foreground md:hidden">
          {[version(), props.item.profile].filter(Boolean).join(" · ")}
        </div>
      </td>
      <td class="px-4 py-1.5 text-xs text-muted-foreground max-md:hidden">{version()}</td>
      <td class="px-4 py-1.5 text-xs max-md:hidden">{props.item.profile}</td>
      <td class="px-4 py-1.5">
        <Show
          when={outdated()}
          fallback={<ActionBadge action={props.item.action} />}
        >
          <Badge variant="warning-light">Outdated</Badge>
        </Show>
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
  onRefresh: () => void;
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

  /** The active backend's own housekeeping: brew doctor, mise prune, … */
  const [upkeep] = createResource(
    () => backend() ?? undefined,
    (b) => api.maintenance(b),
  );
  const [pendingUpkeep, setPendingUpkeep] = createSignal<MaintenanceInfo | null>(null);
  const [upkeepRunning, setUpkeepRunning] = createSignal(false);
  const [upkeepResult, setUpkeepResult] = createSignal<string | null>(null);

  const runUpkeep = async (info: MaintenanceInfo) => {
    setPendingUpkeep(null);
    setUpkeepRunning(true);
    setError(null);
    setReport(null);
    setUpkeepResult(null);
    applyLog.begin(info.label);
    try {
      const outcome = await api.runMaintenance(info.action, applyLog.onEvent);
      setUpkeepResult(
        outcome === "reported" ? `${info.label} reported findings.` : `${info.label} finished.`,
      );
      props.onRefresh();
    } catch (e) {
      applyLog.push({ kind: "error", text: errorMessage(e) });
      setError(errorMessage(e));
    } finally {
      setUpkeepRunning(false);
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
          <Badge variant="destructive-light">{removals().length} to prune</Badge>
        </Show>
        <Show when={backendChanges() > 0}>
          <Button size="sm" onClick={reconcile} disabled={applying()}>
            {applying() ? "Reconciling…" : `Reconcile ${currentBackend()?.label}`}
          </Button>
        </Show>
      </PageHeader>
      <Show when={applying() || upkeepRunning()}>
        <ApplyProgressBar
          title={upkeepRunning() ? "Maintaining" : "Reconciling"}
          progress={applyLog.progress()}
          onShowLog={() => applyLog.setOpen(true)}
        />
      </Show>
      <Show when={upkeepResult()}>
        <Banner
          tone="success"
          actions={
            <>
              <Button variant="ghost" size="sm" onClick={() => applyLog.setOpen(true)}>
                Log
              </Button>
              <Button variant="ghost" size="sm" onClick={() => setUpkeepResult(null)}>
                Dismiss
              </Button>
            </>
          }
        >
          {upkeepResult()}
        </Banner>
      </Show>
      <Show when={report()}>
        {(r) => (
          <Banner
            tone="success"
            actions={
              <>
                <Button variant="ghost" size="sm" onClick={() => applyLog.setOpen(true)}>
                  Log
                </Button>
                <Button variant="ghost" size="sm" onClick={() => setReport(null)}>
                  Dismiss
                </Button>
              </>
            }
          >
            Applied {r().results.filter((x) => x.outcome === "applied").length}, skipped{" "}
            {r().results.filter((x) => x.outcome === "skipped").length}, failed{" "}
            {r().results.filter((x) => x.outcome === "failed").length}.
          </Banner>
        )}
      </Show>
      <Show when={error()}>
        <Banner
          tone="destructive"
          actions={
            <Button variant="ghost" size="sm" onClick={() => applyLog.setOpen(true)}>
              Log
            </Button>
          }
        >
          {error()}
        </Banner>
      </Show>
      <Show
        when={activeBackends().length > 0}
        fallback={
          <EmptyState icon={<Package />} title="No packages yet">
            Add <span class="font-mono">packages.brew</span> or{" "}
            <span class="font-mono">packages.mise</span> to a profile in loadout.yaml.
          </EmptyState>
        }
      >
        <Tabs
          value={backend() ?? ""}
          onChange={(id) => setBackend(id as PackageBackend)}
          class="gap-0"
        >
          <TabsList class="mx-4 mt-3 self-start">
            <For each={activeBackends()}>
              {(b) => (
                <TabsTrigger value={b.id}>
                  {b.label}
                  <Badge variant="secondary">{rowsOf(b.kinds).length}</Badge>
                  <Show when={alertOf(b.kinds)}>
                    <span class="size-1.5 rounded-full bg-destructive" title="Has pending changes" />
                  </Show>
                </TabsTrigger>
              )}
            </For>
          </TabsList>
          <Show when={(upkeep()?.length ?? 0) > 0}>
            <div class="mt-3 flex flex-wrap items-center gap-1.5 border-y px-4 py-1.5">
              <span class="mr-1 text-[11px] font-medium text-muted-foreground">Maintenance</span>
              <For each={upkeep()}>
                {(m) => (
                  <Button
                    size="sm"
                    variant="outline"
                    title={m.description}
                    disabled={applying() || upkeepRunning()}
                    onClick={() => setPendingUpkeep(m)}
                  >
                    {m.label}
                  </Button>
                )}
              </For>
            </div>
          </Show>
          <Show when={subTabs().length > 1}>
            <Tabs
              value={kind() ?? ""}
              onChange={(id) => setKind(id as PackageKind)}
              class="mt-2"
            >
              <TabsList variant="line" class="px-4">
                <For each={subTabs()}>
                  {(t) => (
                    <TabsTrigger value={t.kind}>
                      {kindLabels[t.kind]}
                      <Badge variant="secondary">{t.rows.length}</Badge>
                      <Show when={t.rows.some((i) => i.action !== "ok")}>
                        <span class="size-1.5 rounded-full bg-destructive" title="Has pending changes" />
                      </Show>
                    </TabsTrigger>
                  )}
                </For>
              </TabsList>
            </Tabs>
          </Show>
          <div class="flex-1 overflow-auto">
            <table class="w-full text-left">
              <thead class="sticky top-0 bg-background text-[11px] text-muted-foreground">
                <tr class="border-b">
                  <th class="px-4 py-2 font-medium">Name</th>
                  <th class="px-4 py-2 font-medium max-md:hidden">Version</th>
                  <th class="px-4 py-2 font-medium max-md:hidden">Profile</th>
                  <th class="px-4 py-2 font-medium">Status</th>
                </tr>
              </thead>
              <tbody class="divide-y">
                <For each={declared()}>{(i) => <PackageRow item={i} />}</For>
                <Show when={pruned().length > 0}>
                  <tr class="bg-destructive/5">
                    <td colspan={4} class="px-4 py-1.5 text-[11px] font-medium text-destructive">
                      Installed but not listed · {pruned().length} will be pruned
                    </td>
                  </tr>
                  <For each={pruned()}>{(i) => <PackageRow item={i} />}</For>
                </Show>
              </tbody>
            </table>
          </div>
        </Tabs>
      </Show>
      <Dialog
        open={pendingUpkeep() !== null}
        onOpenChange={(open) => {
          if (!open) setPendingUpkeep(null);
        }}
      >
        <DialogContent class="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{pendingUpkeep()?.label ?? "Maintenance"}</DialogTitle>
            <DialogDescription>{pendingUpkeep()?.description}</DialogDescription>
          </DialogHeader>
          <p class="selectable rounded-md bg-muted/40 px-2.5 py-1.5 font-mono text-[11px] text-muted-foreground">
            {pendingUpkeep()?.command}
          </p>
          <DialogFooter>
            <Button size="sm" variant="outline" onClick={() => setPendingUpkeep(null)}>
              Cancel
            </Button>
            <Button
              size="sm"
              onClick={() => {
                const info = pendingUpkeep();
                if (info) runUpkeep(info);
              }}
            >
              Run
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <ApplyLogDialog
        open={applyLog.open()}
        title={`${applyLog.progress()?.label ?? currentBackend()?.label ?? "Packages"} log`}
        lines={applyLog.log()}
        onClose={() => applyLog.setOpen(false)}
      />
    </div>
  );
}
