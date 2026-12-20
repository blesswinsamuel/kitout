import { Package, RotateCw } from "lucide-solid";
import { createEffect, createMemo, createResource, createSignal, For, Show } from "solid-js";
import { ActionBadge } from "../components/action";
import { ApplyErrorBanner } from "../components/apply-log";
import { EmptyState, PageHeader } from "../components/page";
import { CommandBlock, RunCommandDialog } from "../components/run-command-dialog";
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
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "../components/ui/table";
import { Tabs, TabsList, TabsTrigger } from "../components/ui/tabs";
import {
  api,
  errorMessage,
  type Action,
  type MaintenanceInfo,
  type PackageBackend,
  type PackageItem,
  type PackageKind,
  type Plan,
} from "../lib/api";
import { jobs } from "../lib/jobs";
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

const labelOf = (item: PackageItem) => item.displayName ?? item.name;

function PackageRow(props: {
  item: PackageItem;
  disabled: boolean;
  onUpgrade: (item: PackageItem) => void;
  onPin: (item: PackageItem) => void;
}) {
  const pruned = () => props.item.action === "remove";
  const outdated = () => props.item.action === "ok" && props.item.latest !== null;
  const upgrade = () => props.item.upgrade;
  const running = () => {
    const job = jobs.current();
    return (
      job?.status === "running" &&
      job.kind === "upgradePackage" &&
      job.label === `Upgrade ${props.item.name}`
    );
  };
  const version = () =>
    props.item.latest && props.item.version
      ? `${props.item.version} → ${props.item.latest}`
      : (props.item.version ?? props.item.latest);
  return (
    <TableRow class={cn(pruned() && "bg-destructive/5 hover:bg-destructive/10")}>
      <TableCell class="selectable whitespace-normal">
        <Show
          when={props.item.displayName}
          fallback={<span class="font-mono">{props.item.name}</span>}
        >
          {(name) => (
            <>
              <div>{name()}</div>
              <div class="font-mono text-muted-foreground">{props.item.name}</div>
            </>
          )}
        </Show>
        <Show when={props.item.reason}>
          <div class="text-muted-foreground">{props.item.reason}</div>
        </Show>
        {/* The columns below fold into the name on a narrow screen. */}
        <div class="text-muted-foreground md:hidden">
          {[version(), props.item.profile].filter(Boolean).join(" · ")}
        </div>
      </TableCell>
      <TableCell class="text-muted-foreground max-md:hidden">{version()}</TableCell>
      <TableCell class="max-md:hidden">{props.item.profile}</TableCell>
      <TableCell>
        <div class="flex items-center justify-end gap-1.5">
          <Show
            when={outdated()}
            fallback={<ActionBadge action={props.item.action} />}
          >
            <Badge variant="warning-light">Outdated</Badge>
          </Show>
          <Show when={upgrade()}>
            {(hint) => (
              <Show
                when={hint().kind === "run"}
                fallback={
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={props.disabled}
                    onClick={() => props.onPin(props.item)}
                  >
                    Update pin
                  </Button>
                }
              >
                <Button
                  size="sm"
                  variant="outline"
                  disabled={props.disabled}
                  onClick={() => props.onUpgrade(props.item)}
                >
                  {running() ? "Upgrading…" : "Upgrade"}
                </Button>
              </Show>
            )}
          </Show>
        </div>
      </TableCell>
    </TableRow>
  );
}

export function PackagesView(props: {
  plan: Plan | undefined;
  loading: boolean;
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

  const [error, setError] = createSignal<string | null>(null);
  const reconciling = () => {
    const job = jobs.current();
    return (
      job?.status === "running" &&
      job.kind === "applyPackages" &&
      job.label === `Reconcile ${currentBackend()?.label}`
    );
  };

  const backendChanges = () => {
    const b = currentBackend();
    return b ? rowsOf(b.kinds).filter((i) => isChange(i.action)).length : 0;
  };

  const reconcile = async () => {
    const b = currentBackend();
    if (!b) return;
    setError(null);
    try {
      await jobs.start({ type: "applyPackages", backend: b.id });
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  /** The active backend's own housekeeping: brew doctor, mise prune, … */
  const [upkeep] = createResource(
    () => backend() ?? undefined,
    async (b): Promise<MaintenanceInfo[]> => {
      try {
        return await api.maintenance(b);
      } catch (e) {
        setError(errorMessage(e));
        return [];
      }
    },
  );
  const [pendingUpkeep, setPendingUpkeep] = createSignal<MaintenanceInfo | null>(null);

  const runUpkeep = async (info: MaintenanceInfo) => {
    setPendingUpkeep(null);
    setError(null);
    try {
      await jobs.start({ type: "maintenance", action: info.action });
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  const [pendingUpgrade, setPendingUpgrade] = createSignal<PackageItem | null>(null);
  const [pendingPin, setPendingPin] = createSignal<PackageItem | null>(null);
  const [pinning, setPinning] = createSignal(false);

  const runUpgrade = async (item: PackageItem) => {
    setPendingUpgrade(null);
    setError(null);
    try {
      await jobs.start({ type: "upgradePackage", kind: item.kind, name: item.name });
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  const updatePin = async (item: PackageItem) => {
    const upgrade = item.upgrade;
    if (!upgrade || upgrade.kind !== "pin") return;
    setPinning(true);
    setError(null);
    try {
      await api.setMisePin(item.name, upgrade.version);
      setPendingPin(null);
      props.onRefresh();
    } catch (e) {
      setPendingPin(null);
      setError(errorMessage(e));
    } finally {
      setPinning(false);
    }
  };

  const upgradeDescription = () => {
    const item = pendingUpgrade();
    if (!item) return undefined;
    return `${labelOf(item)}: ${item.version ?? "installed"} → ${item.latest ?? "latest"}`;
  };

  const pinChange = () => {
    const item = pendingPin();
    const upgrade = item?.upgrade;
    if (!item || upgrade?.kind !== "pin") return "";
    return `packages.mise.tools.${item.name} = "${upgrade.version}"`;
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
        <Button
          variant="ghost"
          size="icon"
          title="Refresh"
          onClick={props.onRefresh}
          disabled={props.loading}
        >
          <RotateCw class={cn(props.loading && "animate-spin")} />
        </Button>
        <Show when={backendChanges() > 0}>
          <Button size="sm" onClick={reconcile} disabled={jobs.running()}>
            {reconciling() ? "Reconciling…" : `Reconcile ${currentBackend()?.label}`}
          </Button>
        </Show>
      </PageHeader>
      <Show when={error()}>
        {(message) => (
          <ApplyErrorBanner message={message()} onDismiss={() => setError(null)} />
        )}
      </Show>
      <Show
        when={activeBackends().length > 0}
        fallback={
          <EmptyState icon={<Package />} title="No packages yet">
            Add <span class="font-mono">packages.brew</span> or{" "}
            <span class="font-mono">packages.mise</span> to a profile in kitout.yaml.
          </EmptyState>
        }
      >
        <Tabs
          value={backend() ?? ""}
          onChange={(id) => setBackend(id as PackageBackend)}
          class="min-h-0 flex-1 gap-0"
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
              <span class="mr-1 text-xs font-medium text-muted-foreground">Maintenance</span>
              <For each={upkeep()}>
                {(m) => (
                  <Button
                    size="sm"
                    variant="outline"
                    title={m.description}
                    disabled={jobs.running()}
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
              class="mt-2 shrink-0"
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
          <div class="min-h-0 flex-1 overflow-auto">
            <Table>
              <TableHeader class="sticky top-0 z-10 bg-background/95 backdrop-blur">
                <TableRow>
                  <TableHead>Name</TableHead>
                  <TableHead class="max-md:hidden">Version</TableHead>
                  <TableHead class="max-md:hidden">Profile</TableHead>
                  <TableHead class="text-right">Status</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                <For each={declared()}>
                  {(i) => (
                    <PackageRow
                      item={i}
                      disabled={jobs.running() || pinning()}
                      onUpgrade={setPendingUpgrade}
                      onPin={setPendingPin}
                    />
                  )}
                </For>
                <Show when={pruned().length > 0}>
                  <TableRow class="bg-destructive/5 hover:bg-destructive/5">
                    <TableCell colspan={4} class="font-medium text-destructive">
                      Installed but not listed · {pruned().length} will be pruned
                    </TableCell>
                  </TableRow>
                  <For each={pruned()}>
                    {(i) => (
                      <PackageRow
                        item={i}
                        disabled={jobs.running() || pinning()}
                        onUpgrade={setPendingUpgrade}
                        onPin={setPendingPin}
                      />
                    )}
                  </For>
                </Show>
              </TableBody>
            </Table>
          </div>
        </Tabs>
      </Show>
      <RunCommandDialog
        open={pendingUpkeep() !== null}
        onOpenChange={(open) => {
          if (!open) setPendingUpkeep(null);
        }}
        title={pendingUpkeep()?.label ?? "Maintenance"}
        description={pendingUpkeep()?.description}
        command={pendingUpkeep()?.command ?? ""}
        onConfirm={() => {
          const info = pendingUpkeep();
          if (info) void runUpkeep(info);
        }}
      />
      <RunCommandDialog
        open={pendingUpgrade() !== null}
        onOpenChange={(open) => {
          if (!open) setPendingUpgrade(null);
        }}
        title={`Upgrade ${pendingUpgrade() ? labelOf(pendingUpgrade()!) : ""}`}
        description={upgradeDescription()}
        command={
          pendingUpgrade()?.upgrade?.kind === "run"
            ? (pendingUpgrade()!.upgrade as { kind: "run"; command: string }).command
            : ""
        }
        onConfirm={() => {
          const item = pendingUpgrade();
          if (item) void runUpgrade(item);
        }}
      />
      <Dialog
        open={pendingPin() !== null}
        onOpenChange={(open) => {
          if (!open) setPendingPin(null);
        }}
      >
        <DialogContent class="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>
              Update pin for {pendingPin() ? labelOf(pendingPin()!) : ""}
            </DialogTitle>
            <DialogDescription>
              This rewrites the version in kitout.yaml
              {pendingPin()?.profile ? ` (profile ${pendingPin()!.profile})` : ""}. Reconcile
              mise afterwards to install it.
            </DialogDescription>
          </DialogHeader>
          <CommandBlock command={pinChange()} />
          <DialogFooter>
            <Button size="sm" variant="outline" onClick={() => setPendingPin(null)}>
              Cancel
            </Button>
            <Button
              size="sm"
              disabled={pinning()}
              onClick={() => {
                const item = pendingPin();
                if (item) void updatePin(item);
              }}
            >
              {pinning() ? "Updating…" : "Update pin"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
