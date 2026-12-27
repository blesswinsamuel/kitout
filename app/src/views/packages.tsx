import { useEffect, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Package, RotateCw } from "lucide-react";
import { toast } from "sonner";
import { ActionBadge } from "@/components/action";
import { ApplyErrorBanner } from "@/components/apply-log";
import { EmptyState, PageHeader } from "@/components/page";
import { CommandBlock, RunCommandDialog } from "@/components/run-command-dialog";
import { ToneBadge } from "@/components/tone-badge";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import {
  api,
  errorMessage,
  type Action,
  type MaintenanceInfo,
  type PackageBackend,
  type PackageItem,
  type PackageKind,
  type Plan,
} from "@/lib/api";
import { jobs, useJobs } from "@/lib/jobs";
import { cn } from "@/lib/utils";

const backends: { id: PackageBackend; label: string; kinds: PackageKind[] }[] = [
  { id: "brew", label: "Homebrew", kinds: ["formula", "cask", "tap"] },
  { id: "mas", label: "Mac App Store", kinds: ["mas"] },
  { id: "mise", label: "mise", kinds: ["mise"] },
];

const isChange = (action: Action) =>
  action === "create" || action === "update" || action === "remove";

const kindLabels: Record<PackageKind, string> = {
  formula: "Formulae",
  cask: "Casks",
  tap: "Taps",
  mas: "Apps",
  mise: "Tools",
};

const labelOf = (item: PackageItem) => item.displayName ?? item.name;

function PackageRow({
  item,
  disabled,
  onUpgrade,
  onPin,
}: {
  item: PackageItem;
  disabled: boolean;
  onUpgrade: (item: PackageItem) => void;
  onPin: (item: PackageItem) => void;
}) {
  const { current: currentJob } = useJobs();
  const pruned = item.action === "remove";
  const outdated = item.action === "ok" && item.latest !== null;
  const upgrade = item.upgrade;
  const running =
    currentJob?.status === "running" &&
    currentJob.kind === "upgradePackage" &&
    currentJob.label === `Upgrade ${item.name}`;

  const version =
    item.latest && item.version
      ? `${item.version} → ${item.latest}`
      : (item.version ?? item.latest);

  return (
    <TableRow className={cn(pruned && "bg-destructive/5 hover:bg-destructive/10")}>
      <TableCell className="whitespace-normal pl-4 text-xs">
        {item.displayName ? (
          <>
            <div className="font-medium">{item.displayName}</div>
            <div className="font-mono text-[11px] text-muted-foreground">{item.name}</div>
          </>
        ) : (
          <span className="font-mono">{item.name}</span>
        )}
        {item.reason && <div className="mt-0.5 text-[11px] text-muted-foreground">{item.reason}</div>}
        <div className="mt-0.5 text-[11px] text-muted-foreground md:hidden">
          {[version, item.profile].filter(Boolean).join(" · ")}
        </div>
      </TableCell>
      <TableCell className="font-mono text-xs text-muted-foreground max-md:hidden">
        {version}
      </TableCell>
      <TableCell className="text-xs max-md:hidden">{item.profile}</TableCell>
      <TableCell className="pr-4">
        <div className="flex flex-wrap items-center justify-end gap-1.5">
          {outdated ? (
            <ToneBadge tone="warning">Outdated</ToneBadge>
          ) : (
            <ActionBadge action={item.action} />
          )}
          {upgrade &&
            (upgrade.kind === "run" ? (
              <Button
                size="sm"
                variant="outline"
                className="h-7 px-2 text-xs"
                disabled={disabled}
                onClick={() => onUpgrade(item)}
              >
                {running ? "Upgrading…" : "Upgrade"}
              </Button>
            ) : (
              <Button
                size="sm"
                variant="outline"
                className="h-7 px-2 text-xs"
                disabled={disabled}
                onClick={() => onPin(item)}
              >
                Update pin
              </Button>
            ))}
        </div>
      </TableCell>
    </TableRow>
  );
}

export function PackagesView({
  plan,
  loading,
  onRefresh,
}: {
  plan: Plan | undefined;
  loading: boolean;
  onRefresh: () => void;
}) {
  const { current: currentJob, running: jobRunning } = useJobs();
  const items = useMemo(() => plan?.packages ?? [], [plan]);
  const pending = items.filter((i) => i.action !== "ok").length;
  const removals = items.filter((i) => i.action === "remove");

  const rowsOf = (kinds: PackageKind[]) => items.filter((i) => kinds.includes(i.kind));
  const alertOf = (kinds: PackageKind[]) => rowsOf(kinds).some((i) => i.action !== "ok");

  const activeBackends = useMemo(
    () => backends.filter((b) => items.some((i) => b.kinds.includes(i.kind))),
    [items],
  );
  const [backend, setBackend] = useState<PackageBackend | null>(null);

  useEffect(() => {
    const ids = activeBackends.map((b) => b.id);
    if (!backend || !ids.includes(backend)) {
      setBackend(ids[0] ?? null);
    }
  }, [activeBackends, backend]);

  const currentBackend = activeBackends.find((b) => b.id === backend);
  const [error, setError] = useState<string | null>(null);

  const reconciling =
    currentJob?.status === "running" &&
    currentJob.kind === "applyPackages" &&
    currentJob.label === `Reconcile ${currentBackend?.label}`;

  const backendChanges = currentBackend
    ? rowsOf(currentBackend.kinds).filter((i) => isChange(i.action)).length
    : 0;

  const reconcile = async () => {
    if (!currentBackend) return;
    setError(null);
    try {
      await jobs.start({ type: "applyPackages", backend: currentBackend.id });
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  const upkeepQuery = useQuery({
    queryKey: ["maintenance", backend],
    queryFn: () => api.maintenance(backend!),
    enabled: backend !== null,
  });

  const [pendingUpkeep, setPendingUpkeep] = useState<MaintenanceInfo | null>(null);
  const [pendingUpgrade, setPendingUpgrade] = useState<PackageItem | null>(null);
  const [pendingPin, setPendingPin] = useState<PackageItem | null>(null);
  const [pinning, setPinning] = useState(false);

  const runUpkeep = async (info: MaintenanceInfo) => {
    setPendingUpkeep(null);
    setError(null);
    try {
      await jobs.start({ type: "maintenance", action: info.action });
    } catch (e) {
      setError(errorMessage(e));
    }
  };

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
      toast.success(`Pinned ${item.name} to ${upgrade.version} in kitout.yaml.`);
      onRefresh();
    } catch (e) {
      setPendingPin(null);
      setError(errorMessage(e));
    } finally {
      setPinning(false);
    }
  };

  const subTabs = useMemo(
    () =>
      (currentBackend?.kinds ?? [])
        .map((k) => ({ kind: k, rows: items.filter((i) => i.kind === k) }))
        .filter((t) => t.rows.length > 0),
    [currentBackend, items],
  );
  const [kind, setKind] = useState<PackageKind | null>(null);

  useEffect(() => {
    const ids = subTabs.map((t) => t.kind);
    if (!kind || !ids.includes(kind)) {
      setKind(ids[0] ?? null);
    }
  }, [subTabs, kind]);

  const rows = items.filter((i) => i.kind === kind);
  const declared = rows.filter((i) => i.action !== "remove");
  const pruned = rows.filter((i) => i.action === "remove");

  const pinChange =
    pendingPin && pendingPin.upgrade?.kind === "pin"
      ? `packages.mise.tools.${pendingPin.name} = "${pendingPin.upgrade.version}"`
      : "";

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="Packages"
        subtitle={
          pending > 0 ? `${pending} pending of ${items.length}` : `${items.length} managed`
        }
      >
        {removals.length > 0 && (
          <ToneBadge tone="danger">{removals.length} to prune</ToneBadge>
        )}
        <Button
          variant="ghost"
          size="icon"
          className="size-8 md:size-7"
          title="Refresh"
          onClick={onRefresh}
          disabled={loading}
        >
          <RotateCw className={cn("size-3.5", loading && "animate-spin")} />
        </Button>
        {backendChanges > 0 && (
          <Button size="sm" onClick={() => void reconcile()} disabled={jobRunning}>
            {reconciling ? "Reconciling…" : `Reconcile ${currentBackend?.label}`}
          </Button>
        )}
      </PageHeader>

      {error && <ApplyErrorBanner message={error} onDismiss={() => setError(null)} />}

      {activeBackends.length === 0 ? (
        <EmptyState icon={<Package />} title="No packages yet">
          Add <span className="font-mono">packages.brew</span> or{" "}
          <span className="font-mono">packages.mise</span> to a profile in kitout.yaml.
        </EmptyState>
      ) : (
        <div className="flex min-h-0 flex-1 flex-col">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-2.5">
            <Tabs
              value={backend ?? ""}
              onValueChange={(id) => setBackend(id as PackageBackend)}
            >
              <TabsList>
                {activeBackends.map((b) => (
                  <TabsTrigger key={b.id} value={b.id} className="gap-1.5 text-xs">
                    {b.label}
                    <Badge variant="secondary" className="h-4.5 px-1.5 text-[10px]">
                      {rowsOf(b.kinds).length}
                    </Badge>
                    {alertOf(b.kinds) && (
                      <span
                        className="size-1.5 rounded-full bg-destructive"
                        title="Has pending changes"
                      />
                    )}
                  </TabsTrigger>
                ))}
              </TabsList>
            </Tabs>

            {(upkeepQuery.data?.length ?? 0) > 0 && (
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="mr-0.5 text-[11px] font-medium uppercase tracking-wider text-muted-foreground">
                  Maintenance
                </span>
                {upkeepQuery.data!.map((m) => (
                  <Button
                    key={m.action}
                    size="sm"
                    variant="outline"
                    className="h-7 px-2 text-xs"
                    title={m.description}
                    disabled={jobRunning}
                    onClick={() => setPendingUpkeep(m)}
                  >
                    {m.label}
                  </Button>
                ))}
              </div>
            )}
          </div>

          {subTabs.length > 1 && (
            <div className="border-b px-4 py-1.5">
              <Tabs
                value={kind ?? ""}
                onValueChange={(id) => setKind(id as PackageKind)}
              >
                <TabsList variant="line">
                  {subTabs.map((t) => (
                    <TabsTrigger key={t.kind} value={t.kind} className="gap-1.5 text-xs">
                      {kindLabels[t.kind]}
                      <Badge variant="secondary" className="h-4.5 px-1.5 text-[10px]">
                        {t.rows.length}
                      </Badge>
                      {t.rows.some((i) => i.action !== "ok") && (
                        <span
                          className="size-1.5 rounded-full bg-destructive"
                          title="Has pending changes"
                        />
                      )}
                    </TabsTrigger>
                  ))}
                </TabsList>
              </Tabs>
            </div>
          )}

          <div className="min-h-0 flex-1 overflow-auto">
            <Table>
              <TableHeader className="sticky top-0 z-10 bg-background/95 backdrop-blur">
                <TableRow>
                  <TableHead className="pl-4">Name</TableHead>
                  <TableHead className="max-md:hidden">Version</TableHead>
                  <TableHead className="max-md:hidden">Profile</TableHead>
                  <TableHead className="pr-4 text-right">Status</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {declared.map((i) => (
                  <PackageRow
                    key={i.id}
                    item={i}
                    disabled={jobRunning || pinning}
                    onUpgrade={setPendingUpgrade}
                    onPin={setPendingPin}
                  />
                ))}
                {pruned.length > 0 && (
                  <>
                    <TableRow className="bg-destructive/5 hover:bg-destructive/5">
                      <TableCell colSpan={4} className="pl-4 text-xs font-medium text-destructive">
                        Installed but not listed · {pruned.length} will be pruned
                      </TableCell>
                    </TableRow>
                    {pruned.map((i) => (
                      <PackageRow
                        key={i.id}
                        item={i}
                        disabled={jobRunning || pinning}
                        onUpgrade={setPendingUpgrade}
                        onPin={setPendingPin}
                      />
                    ))}
                  </>
                )}
              </TableBody>
            </Table>
          </div>
        </div>
      )}

      <RunCommandDialog
        open={pendingUpkeep !== null}
        onOpenChange={(open) => !open && setPendingUpkeep(null)}
        title={pendingUpkeep?.label ?? "Maintenance"}
        description={pendingUpkeep?.description}
        command={pendingUpkeep?.command ?? ""}
        onConfirm={() => pendingUpkeep && void runUpkeep(pendingUpkeep)}
      />

      <RunCommandDialog
        open={pendingUpgrade !== null}
        onOpenChange={(open) => !open && setPendingUpgrade(null)}
        title={`Upgrade ${pendingUpgrade ? labelOf(pendingUpgrade) : ""}`}
        description={
          pendingUpgrade
            ? `${labelOf(pendingUpgrade)}: ${pendingUpgrade.version ?? "installed"} → ${pendingUpgrade.latest ?? "latest"}`
            : undefined
        }
        command={
          pendingUpgrade?.upgrade?.kind === "run" ? pendingUpgrade.upgrade.command : ""
        }
        onConfirm={() => pendingUpgrade && void runUpgrade(pendingUpgrade)}
      />

      <Dialog
        open={pendingPin !== null}
        onOpenChange={(open) => !open && setPendingPin(null)}
      >
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>
              Update pin for {pendingPin ? labelOf(pendingPin) : ""}
            </DialogTitle>
            <DialogDescription>
              This rewrites the version in kitout.yaml
              {pendingPin?.profile ? ` (profile ${pendingPin.profile})` : ""}. Reconcile mise
              afterwards to install it.
            </DialogDescription>
          </DialogHeader>
          <CommandBlock command={pinChange} />
          <DialogFooter>
            <Button size="sm" variant="outline" onClick={() => setPendingPin(null)}>
              Cancel
            </Button>
            <Button
              size="sm"
              disabled={pinning}
              onClick={() => pendingPin && void updatePin(pendingPin)}
            >
              {pinning ? "Updating…" : "Update pin"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
