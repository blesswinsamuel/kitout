import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ArrowUpCircle,
  Download,
  FileDiff,
  Play,
  Plus,
  RefreshCcw,
  Server,
  Terminal,
  Trash2,
  Wrench,
} from "lucide-react";
import { toast } from "sonner";
import { ActionBadge } from "@/components/action";
import { DiffView } from "@/components/diff-view";
import { OptionSelect } from "@/components/option-select";
import { EmptyState, ErrorState, LoadingState, PageHeader, StatusStrip } from "@/components/page";
import { ResponsiveDialog } from "@/components/responsive-dialog";
import { ToneBadge } from "@/components/tone-badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  api,
  errorMessage,
  type ApplyLayer,
  type Plan,
  type RemoteMachine,
  type RemoteStatus,
  type Resolution,
} from "@/lib/api";

const ALL_LAYERS: { id: ApplyLayer; label: string }[] = [
  { id: "files", label: "Files" },
  { id: "packages", label: "Packages" },
  { id: "macos", label: "macOS" },
];

export function MachinesView() {
  const queryClient = useQueryClient();
  const [addOpen, setAddOpen] = useState(false);
  const [name, setName] = useState("");
  const [target, setTarget] = useState("");
  const [port, setPort] = useState("");
  const [binary, setBinary] = useState("");
  const [saving, setSaving] = useState(false);

  const [removeTarget, setRemoveTarget] = useState<RemoteMachine | null>(null);
  const [removing, setRemoving] = useState(false);

  const [installTarget, setInstallTarget] = useState<RemoteMachine | null>(null);
  const [installIsUpgrade, setInstallIsUpgrade] = useState(false);
  const [installing, setInstalling] = useState(false);

  const [setupTarget, setSetupTarget] = useState<RemoteMachine | null>(null);
  const [setupHost, setSetupHost] = useState("");
  const [setupDest, setSetupDest] = useState("");
  const [settingUp, setSettingUp] = useState(false);

  const [planTarget, setPlanTarget] = useState<string | null>(null);
  const [remotePlan, setRemotePlan] = useState<Plan | null>(null);
  const [planLoading, setPlanLoading] = useState(false);
  const [layers, setLayers] = useState<ApplyLayer[]>(["files", "packages", "macos"]);
  const [resolutions, setResolutions] = useState<Record<string, Resolution>>({});
  const [applying, setApplying] = useState(false);

  const listQuery = useQuery({
    queryKey: ["remotes"],
    queryFn: () => api.remotesList(),
  });

  const overviewQuery = useQuery({
    queryKey: ["overview"],
    queryFn: () => api.overview(),
  });

  const knownHosts = overviewQuery.data?.hosts ?? [];
  const remotes = listQuery.data ?? [];

  const statusQuery = useQuery({
    queryKey: ["remote-status", remotes.map((r) => `${r.name}:${r.target}:${r.port ?? ""}`).join(",")],
    queryFn: () => api.remoteStatus(),
    enabled: remotes.length > 0,
    retry: false,
  });

  const statuses = statusQuery.data ?? [];
  const statusByName = new Map<string, RemoteStatus>(statuses.map((s) => [s.name, s]));

  const onlineCount = statuses.filter((s) => s.reachable).length;
  const totalPending = statuses.reduce((acc, s) => acc + s.pendingCount, 0);
  const totalConflicts = statuses.reduce((acc, s) => acc + s.conflictCount, 0);

  const resetAddForm = () => {
    setName("");
    setTarget("");
    setPort("");
    setBinary("");
  };

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmedPort = port.trim();
    const parsedPort = trimmedPort ? Number(trimmedPort) : null;
    if (parsedPort !== null && (!Number.isInteger(parsedPort) || parsedPort < 1 || parsedPort > 65535)) {
      toast.error("Port must be between 1 and 65535.");
      return;
    }
    setSaving(true);
    try {
      await api.remotesAdd({
        name: name.trim(),
        target: target.trim(),
        port: parsedPort,
        binary: binary.trim() || null,
      });
      toast.success(`Added ${name.trim()}`);
      setAddOpen(false);
      resetAddForm();
      await queryClient.invalidateQueries({ queryKey: ["remotes"] });
      await queryClient.invalidateQueries({ queryKey: ["remote-status"] });
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setSaving(false);
    }
  };

  const handleRemove = async () => {
    if (!removeTarget) return;
    setRemoving(true);
    try {
      await api.remotesRemove(removeTarget.name);
      toast.success(`Removed ${removeTarget.name}`);
      setRemoveTarget(null);
      await queryClient.invalidateQueries({ queryKey: ["remotes"] });
      await queryClient.invalidateQueries({ queryKey: ["remote-status"] });
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setRemoving(false);
    }
  };

  const openInstall = (remote: RemoteMachine, isUpgrade: boolean) => {
    setInstallTarget(remote);
    setInstallIsUpgrade(isUpgrade);
  };

  const handleInstall = async () => {
    if (!installTarget) return;
    setInstalling(true);
    try {
      const res = await api.remoteInstall(installTarget.name);
      toast.success(`Installed kitout v${res.version} on ${res.name} (${res.path})`);
      setInstallTarget(null);
      await queryClient.invalidateQueries({ queryKey: ["remote-status"] });
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setInstalling(false);
    }
  };

  const openSetup = (remote: RemoteMachine) => {
    setSetupTarget(remote);
    const match = knownHosts.find((h) => h.name === remote.name);
    setSetupHost(match?.name ?? knownHosts[0]?.name ?? "");
    setSetupDest("");
  };

  const handleSetup = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!setupTarget || !setupHost.trim()) return;
    setSettingUp(true);
    try {
      const res = await api.remoteSetup(
        setupTarget.name,
        setupHost.trim(),
        setupDest.trim() || undefined,
      );
      toast.success(`Configured ${res.name} as ${res.host} (${res.dest})`);
      setSetupTarget(null);
      await queryClient.invalidateQueries({ queryKey: ["remote-status"] });
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setSettingUp(false);
    }
  };

  const openPlan = async (machineName: string) => {
    setPlanTarget(machineName);
    setRemotePlan(null);
    setResolutions({});
    setLayers(["files", "packages", "macos"]);
    setPlanLoading(true);
    try {
      const plan = await api.remotePlan(machineName);
      setRemotePlan(plan);
    } catch (err) {
      toast.error(errorMessage(err));
      setPlanTarget(null);
    } finally {
      setPlanLoading(false);
    }
  };

  const toggleLayer = (layer: ApplyLayer, checked: boolean) => {
    setLayers((prev) =>
      checked ? [...new Set([...prev, layer])] : prev.filter((item) => item !== layer),
    );
  };

  const handleApply = async () => {
    if (!planTarget || layers.length === 0) return;
    setApplying(true);
    try {
      const report = await api.remoteApply(
        planTarget,
        resolutions,
        layers.length === ALL_LAYERS.length ? undefined : layers,
      );
      const applied = report.results.filter((r) => r.outcome === "applied").length;
      const failed = report.results.filter((r) => r.outcome === "failed").length;
      if (failed > 0) {
        toast.warning(`${planTarget}: ${applied} applied, ${failed} failed`);
      } else {
        toast.success(`${planTarget}: ${applied} applied`);
      }
      setPlanTarget(null);
      setRemotePlan(null);
      await queryClient.invalidateQueries({ queryKey: ["remote-status"] });
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setApplying(false);
    }
  };

  const planItems = remotePlan
    ? [
        ...remotePlan.items
          .filter((i) => i.action !== "ok")
          .map((i) => ({
            id: i.id,
            label: i.target,
            action: i.action,
            reason: i.reason,
            diff: i.diff,
            layer: "files" as const,
            canResolve: i.action === "conflict",
          })),
        ...remotePlan.packages
          .filter((p) => p.action !== "ok")
          .map((p) => ({
            id: p.id,
            label: p.displayName ?? p.name,
            action: p.action,
            reason: p.reason,
            diff: null,
            layer: "packages" as const,
            canResolve: false,
          })),
        ...remotePlan.macos
          .filter((m) => m.action !== "ok")
          .map((m) => ({
            id: m.id,
            label: m.target,
            action: m.action,
            reason: m.reason,
            diff: m.diff,
            layer: "macos" as const,
            canResolve: false,
          })),
      ]
    : [];

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="Machines"
        subtitle={remotes.length > 0 ? `${remotes.length} configured` : undefined}
        overflow={
          remotes.length > 0
            ? [
                {
                  label: "Refresh",
                  icon: <RefreshCcw className={statusQuery.isFetching ? "animate-spin" : undefined} />,
                  disabled: statusQuery.isFetching,
                  onSelect: () => {
                    void listQuery.refetch();
                    void statusQuery.refetch();
                  },
                },
              ]
            : undefined
        }
      >
        {remotes.length > 0 && (
          <Button
            size="sm"
            variant="outline"
            className="max-sm:hidden"
            disabled={statusQuery.isFetching}
            onClick={() => {
              void listQuery.refetch();
              void statusQuery.refetch();
            }}
          >
            <RefreshCcw className={statusQuery.isFetching ? "animate-spin" : undefined} />
            <span>Refresh</span>
          </Button>
        )}
        <Button size="sm" onClick={() => setAddOpen(true)}>
          <Plus />
          <span>Add machine</span>
        </Button>
      </PageHeader>

      {listQuery.isLoading ? (
        <LoadingState label="Loading machines…" />
      ) : listQuery.error ? (
        <ErrorState
          icon={<Server />}
          title="Could not load machines"
          message={errorMessage(listQuery.error)}
        />
      ) : remotes.length === 0 ? (
        <EmptyState icon={<Server />} title="No remote machines yet">
          <div className="space-y-3">
            <p>
              Add any host reachable via SSH with <span className="font-mono">kitout</span> installed
              to inspect its drift, preview plans, and apply changes over{" "}
              <span className="font-mono">kitout rpc --stdio</span>.
            </p>
            <Button size="sm" onClick={() => setAddOpen(true)}>
              <Plus />
              <span>Add machine</span>
            </Button>
          </div>
        </EmptyState>
      ) : (
        <div className="flex-1 overflow-auto p-4">
          <div className="mx-auto max-w-4xl space-y-4">
            <StatusStrip
              items={[
                { label: "Machines", value: remotes.length },
                {
                  label: "Online",
                  value: statusQuery.isFetching ? "…" : `${onlineCount} / ${remotes.length}`,
                  tone:
                    onlineCount === remotes.length && statuses.length > 0
                      ? "text-primary"
                      : undefined,
                },
                { label: "Pending", value: statusQuery.isFetching ? "…" : totalPending },
                {
                  label: "Conflicts",
                  value: statusQuery.isFetching ? "…" : totalConflicts,
                  tone: totalConflicts > 0 ? "text-amber-500" : undefined,
                },
              ]}
            />

            <div className="grid gap-3">
              {remotes.map((remote) => {
                const status = statusByName.get(remote.name);
                const checking = statusQuery.isFetching && !status;
                return (
                  <Card key={remote.name}>
                    <CardHeader className="flex-row items-start justify-between gap-3 space-y-0">
                      <div className="min-w-0 space-y-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <CardTitle className="text-sm">{remote.name}</CardTitle>
                          {checking ? (
                            <ToneBadge tone="neutral">Checking…</ToneBadge>
                          ) : status?.reachable ? (
                            <ToneBadge tone="success">Online</ToneBadge>
                          ) : status?.needsSetup ? (
                            <ToneBadge tone="warning">Needs setup</ToneBadge>
                          ) : status ? (
                            <ToneBadge tone="danger">Offline</ToneBadge>
                          ) : (
                            <ToneBadge tone="neutral">Unknown</ToneBadge>
                          )}
                          {status?.reachable && status.outdated && (
                            <ToneBadge tone="warning">Update available</ToneBadge>
                          )}
                        </div>
                        <CardDescription className="flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-xs">
                          <span className="inline-flex items-center gap-1">
                            <Terminal className="size-3" />
                            {remote.target}
                            {remote.port ? `:${remote.port}` : ""}
                          </span>
                          {status?.host && <span>host · {status.host}</span>}
                          {status?.version && <span>v{status.version}</span>}
                        </CardDescription>
                      </div>
                      <div className="flex shrink-0 items-center gap-1.5">
                        {status?.needsSetup && (
                          <Button
                            size="sm"
                            onClick={() => openSetup(remote)}
                            title="Clone your repo and run kitout use on the remote"
                          >
                            <Wrench />
                            <span className="max-sm:hidden">Set up</span>
                          </Button>
                        )}
                        <Button
                          size="sm"
                          variant={
                            status && ((!status.reachable && !status.needsSetup) || status.outdated)
                              ? "default"
                              : "outline"
                          }
                          onClick={() => openInstall(remote, Boolean(status?.outdated))}
                          title={
                            status?.outdated
                              ? "Upgrade kitout CLI over SSH"
                              : "Install or update kitout CLI over SSH"
                          }
                        >
                          {status?.outdated ? <ArrowUpCircle /> : <Download />}
                          <span className="max-sm:hidden">
                            {status?.outdated ? "Upgrade CLI" : "Install CLI"}
                          </span>
                        </Button>
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={!status?.reachable}
                          onClick={() => void openPlan(remote.name)}
                        >
                          <FileDiff />
                          <span className="max-sm:hidden">Plan & apply</span>
                        </Button>
                        <Button
                          size="icon-sm"
                          variant="ghost"
                          aria-label={`Remove ${remote.name}`}
                          onClick={() => setRemoveTarget(remote)}
                        >
                          <Trash2 className="text-muted-foreground" />
                        </Button>
                      </div>
                    </CardHeader>
                    {(status?.reachable || status?.error) && (
                      <CardContent className="pt-0">
                        {status.reachable && (
                          <div className="flex flex-wrap gap-3 text-xs text-muted-foreground">
                            <span>
                              <strong className="font-medium text-foreground tabular-nums">
                                {status.pendingCount}
                              </strong>{" "}
                              pending
                            </span>
                            <span>
                              <strong className="font-medium text-foreground tabular-nums">
                                {status.conflictCount}
                              </strong>{" "}
                              conflicts
                            </span>
                            <span>
                              <strong className="font-medium text-foreground tabular-nums">
                                {status.blockedCount}
                              </strong>{" "}
                              blocked
                            </span>
                            <span>
                              <strong className="font-medium text-foreground tabular-nums">
                                {status.okCount}
                              </strong>{" "}
                              ok
                            </span>
                          </div>
                        )}
                        {status.error && (
                          <p className="mt-1.5 break-words font-mono text-xs text-destructive">
                            {status.error}
                          </p>
                        )}
                      </CardContent>
                    )}
                  </Card>
                );
              })}
            </div>
          </div>
        </div>
      )}

      <ResponsiveDialog
        open={addOpen}
        onOpenChange={(open) => {
          if (!saving) {
            setAddOpen(open);
            if (!open) resetAddForm();
          }
        }}
        title="Add remote machine"
        description="Uses your existing ~/.ssh/config, SSH agent, and keys. No daemon or open port required."
        className="sm:max-w-md"
        footer={
          <>
            <Button
              size="sm"
              variant="outline"
              disabled={saving}
              onClick={() => setAddOpen(false)}
            >
              Cancel
            </Button>
            <Button
              size="sm"
              type="submit"
              form="add-remote-form"
              disabled={saving || !name.trim() || !target.trim()}
            >
              {saving ? "Saving…" : "Save machine"}
            </Button>
          </>
        }
      >
        <form id="add-remote-form" onSubmit={(e) => void handleAdd(e)} className="space-y-3">
          <div className="space-y-1.5">
            <Label htmlFor="remote-name">Name</Label>
            <Input
              id="remote-name"
              placeholder="dev-box"
              value={name}
              onChange={(e) => setName(e.target.value)}
              required
            />
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="remote-target">SSH target</Label>
            <Input
              id="remote-target"
              placeholder="user@host or ssh alias"
              value={target}
              onChange={(e) => setTarget(e.target.value)}
              required
            />
          </div>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div className="space-y-1.5">
              <Label htmlFor="remote-port">Port (optional)</Label>
              <Input
                id="remote-port"
                inputMode="numeric"
                placeholder="22"
                value={port}
                onChange={(e) => setPort(e.target.value)}
              />
            </div>
            <div className="space-y-1.5">
              <Label htmlFor="remote-bin">Remote kitout path (optional)</Label>
              <Input
                id="remote-bin"
                placeholder="~/.local/bin/kitout"
                value={binary}
                onChange={(e) => setBinary(e.target.value)}
              />
            </div>
          </div>
        </form>
      </ResponsiveDialog>

      <ResponsiveDialog
        open={setupTarget !== null}
        onOpenChange={(open) => !settingUp && !open && setSetupTarget(null)}
        title={`Set up ${setupTarget?.name ?? "remote"}`}
        description="Clones this machine's git repo on the remote (if not already present) and runs kitout use with the selected host id."
        className="sm:max-w-md"
        footer={
          <>
            <Button
              size="sm"
              variant="outline"
              disabled={settingUp}
              onClick={() => setSetupTarget(null)}
            >
              Cancel
            </Button>
            <Button
              size="sm"
              type="submit"
              form="setup-remote-form"
              disabled={settingUp || !setupHost.trim()}
            >
              <Wrench />
              <span>{settingUp ? "Setting up…" : "Set up"}</span>
            </Button>
          </>
        }
      >
        <form id="setup-remote-form" onSubmit={(e) => void handleSetup(e)} className="space-y-3">
          <div className="space-y-1.5">
            <Label htmlFor="setup-host">Host id</Label>
            {knownHosts.length > 0 ? (
              <>
                <OptionSelect
                  value={setupHost}
                  onChange={setSetupHost}
                  ariaLabel="Host id"
                  className="w-full"
                  options={knownHosts.map((h) => ({
                    value: h.name,
                    label: h.name,
                  }))}
                />
                {(() => {
                  const selected = knownHosts.find((h) => h.name === setupHost);
                  return selected ? (
                    <p className="truncate font-mono text-xs text-muted-foreground">
                      {selected.profiles.join(" → ")}
                    </p>
                  ) : null;
                })()}
              </>
            ) : (
              <Input
                id="setup-host"
                placeholder="work-mbp"
                value={setupHost}
                onChange={(e) => setSetupHost(e.target.value)}
                required
              />
            )}
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="setup-dest">Remote repo path (optional)</Label>
            <Input
              id="setup-dest"
              placeholder="Defaults to ~/<repo-dir-name>"
              value={setupDest}
              onChange={(e) => setSetupDest(e.target.value)}
            />
          </div>
        </form>
      </ResponsiveDialog>

      <ResponsiveDialog
        open={installTarget !== null}
        onOpenChange={(open) => !installing && !open && setInstallTarget(null)}
        title={
          installIsUpgrade
            ? `Upgrade kitout CLI on ${installTarget?.name ?? "remote"}`
            : `Install kitout CLI on ${installTarget?.name ?? "remote"}`
        }
        description="Downloads the matching GitHub Release tarball over SSH, verifies its SHA-256 checksum, and installs it to the remote path."
        className="sm:max-w-md"
        footer={
          <>
            <Button
              size="sm"
              variant="outline"
              disabled={installing}
              onClick={() => setInstallTarget(null)}
            >
              Cancel
            </Button>
            <Button
              size="sm"
              disabled={installing}
              onClick={() => void handleInstall()}
            >
              {installIsUpgrade ? <ArrowUpCircle /> : <Download />}
              <span>
                {installing
                  ? installIsUpgrade
                    ? "Upgrading…"
                    : "Installing…"
                  : installIsUpgrade
                    ? "Upgrade"
                    : "Install"}
              </span>
            </Button>
          </>
        }
      >
        <div className="rounded-md border bg-muted/40 px-3 py-2 font-mono text-xs break-all">
          {installTarget?.target}
          {installTarget?.port ? `:${installTarget.port}` : ""} →{" "}
          {installTarget?.binary ?? "~/.local/bin/kitout"}
        </div>
      </ResponsiveDialog>

      <ResponsiveDialog
        open={removeTarget !== null}
        onOpenChange={(open) => !removing && !open && setRemoveTarget(null)}
        title={`Remove ${removeTarget?.name ?? "machine"}?`}
        description="Removes this entry from machine.yaml. Nothing on the remote host is touched."
        className="sm:max-w-md"
        footer={
          <>
            <Button
              size="sm"
              variant="outline"
              disabled={removing}
              onClick={() => setRemoveTarget(null)}
            >
              Cancel
            </Button>
            <Button
              size="sm"
              variant="destructive"
              disabled={removing}
              onClick={() => void handleRemove()}
            >
              {removing ? "Removing…" : "Remove"}
            </Button>
          </>
        }
      />

      <ResponsiveDialog
        open={planTarget !== null}
        onOpenChange={(open) => !applying && !open && setPlanTarget(null)}
        title={planTarget ? `Plan · ${planTarget}` : "Remote plan"}
        description="Computed on the remote machine over SSH."
        className="sm:max-w-2xl"
        footer={
          remotePlan ? (
            <div className="flex w-full flex-wrap items-center justify-between gap-3">
              <div className="flex flex-wrap items-center gap-3">
                {ALL_LAYERS.map((layer) => (
                  <label key={layer.id} className="flex items-center gap-1.5 text-xs">
                    <Checkbox
                      checked={layers.includes(layer.id)}
                      onCheckedChange={(checked) => toggleLayer(layer.id, checked === true)}
                    />
                    <span>{layer.label}</span>
                  </label>
                ))}
              </div>
              <div className="flex items-center gap-2">
                <Button
                  size="sm"
                  variant="outline"
                  disabled={applying}
                  onClick={() => setPlanTarget(null)}
                >
                  Close
                </Button>
                <Button
                  size="sm"
                  disabled={applying || layers.length === 0 || planItems.length === 0}
                  onClick={() => void handleApply()}
                >
                  <Play />
                  <span>{applying ? "Applying…" : "Apply remotely"}</span>
                </Button>
              </div>
            </div>
          ) : undefined
        }
      >
        {planLoading ? (
          <LoadingState label="Computing remote plan…" className="min-h-40" />
        ) : planItems.length === 0 ? (
          <p className="py-6 text-center text-sm text-muted-foreground">
            Everything on {planTarget} is up to date.
          </p>
        ) : (
          <div className="max-h-[55vh] space-y-2.5 overflow-y-auto pr-1">
            {planItems.map((item) => (
              <div key={`${item.layer}:${item.id}`} className="space-y-2 rounded-md border p-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <ActionBadge action={item.action} />
                      <span className="truncate font-mono text-xs">{item.label}</span>
                    </div>
                    {item.reason && (
                      <p className="mt-1 text-xs text-muted-foreground">{item.reason}</p>
                    )}
                  </div>
                  {item.canResolve && (
                    <div className="flex shrink-0 items-center gap-1">
                      {(["skip", "overwrite"] as const).map((choice) => (
                        <Button
                          key={choice}
                          size="sm"
                          variant={(resolutions[item.id] ?? "skip") === choice ? "default" : "outline"}
                          onClick={() =>
                            setResolutions((prev) => ({ ...prev, [item.id]: choice }))
                          }
                        >
                          {choice === "overwrite" ? "Overwrite" : "Skip"}
                        </Button>
                      ))}
                    </div>
                  )}
                </div>
                {item.diff && <DiffView diff={item.diff} />}
              </div>
            ))}
          </div>
        )}
      </ResponsiveDialog>
    </div>
  );
}
