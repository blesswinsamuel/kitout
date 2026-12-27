import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowUpCircle, RefreshCcw, Snowflake, TriangleAlert } from "lucide-react";
import { ApplyErrorBanner, ApplyProgressBar } from "@/components/apply-log";
import { EmptyState, ErrorState, LoadingState, PageHeader, StatusStrip } from "@/components/page";
import { CommandBlock, RunCommandDialog } from "@/components/run-command-dialog";
import { ToneBadge, type Tone } from "@/components/tone-badge";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardAction,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  Dialog,
  DialogContent,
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
import {
  api,
  errorMessage,
  type ClosureChangeKind,
  type NixAction,
  type NixFlavor,
  type NixSwitchPlan,
} from "@/lib/api";
import { jobs, useJobs } from "@/lib/jobs";

const flavors: Record<NixFlavor, string> = {
  darwin: "nix-darwin",
  nixos: "NixOS",
  nix: "Nix",
};

const actions: {
  id: NixAction;
  label: string;
  description: string;
  command: string;
  destructive?: boolean;
}[] = [
  {
    id: "updateFlake",
    label: "Update flake inputs",
    description:
      "Update the repo's flake.lock to the latest commits of each input. Switch the system afterward to apply them.",
    command: "nix flake update --flake <repo>",
  },
  {
    id: "collectGarbage",
    label: "Collect garbage",
    description:
      "Delete store paths that no profile, generation or other root points at. Everything still reachable is kept.",
    command: "nix store gc",
    destructive: true,
  },
  {
    id: "wipeGenerations",
    label: "Delete old generations",
    description:
      "Keep only the current user profile generation. Older generations can no longer be rolled back to.",
    command: "nix-env --delete-generations old",
    destructive: true,
  },
];

function date(unix: number | null): string | null {
  if (!unix) return null;
  return new Date(unix * 1000).toLocaleDateString(undefined, {
    year: "numeric",
    month: "short",
    day: "numeric",
  });
}

const changeTones: Record<ClosureChangeKind, Tone> = {
  added: "success",
  removed: "danger",
  changed: "warning",
};

const changeLabels: Record<ClosureChangeKind, string> = {
  added: "added",
  removed: "removed",
  changed: "changed",
};

function changeVersions(from: string | null, to: string | null): string {
  if (from && to) return `${from} → ${to}`;
  if (to) return to;
  if (from) return from;
  return "size changed";
}

const changeOrder: ClosureChangeKind[] = ["added", "changed", "removed"];

function countChanges(plan: NixSwitchPlan, kind: ClosureChangeKind): number {
  return plan.changes.filter((c) => c.kind === kind).length;
}

function orderedChanges(plan: NixSwitchPlan) {
  return changeOrder.flatMap((kind) => plan.changes.filter((c) => c.kind === kind));
}

export function NixView() {
  const { current: currentJob, lines: jobLines, running: jobRunning } = useJobs();
  const nixQuery = useQuery({
    queryKey: ["nixStatus"],
    queryFn: () => api.nixStatus(),
  });

  const status = nixQuery.data;
  const [pending, setPending] = useState<NixAction | null>(null);
  const [error, setError] = useState<string | null>(null);

  const [switchOpen, setSwitchOpen] = useState(false);
  const [switchPhase, setSwitchPhase] = useState<
    "idle" | "previewing" | "preview" | "switching" | "error"
  >("idle");
  const [switchPlan, setSwitchPlan] = useState<NixSwitchPlan | null>(null);
  const [switchError, setSwitchError] = useState<string | null>(null);
  const switching = switchPhase === "previewing" || switchPhase === "switching";

  const openSwitch = async () => {
    setError(null);
    setSwitchPlan(null);
    setSwitchError(null);
    setSwitchPhase("previewing");
    setSwitchOpen(true);
    try {
      const done = await jobs.start({ type: "nixPlanSwitch" });
      if (done.status === "succeeded") {
        setSwitchPlan(done.result as NixSwitchPlan);
        setSwitchPhase("preview");
      } else {
        setSwitchError(done.error ?? "Previewing the switch failed.");
        setSwitchPhase("error");
      }
    } catch (e) {
      setSwitchError(errorMessage(e));
      setSwitchPhase("error");
    }
  };

  const applySwitch = async () => {
    if (!switchPlan) return;
    setSwitchError(null);
    setSwitchPhase("switching");
    try {
      const done = await jobs.start({ type: "nixSwitch", fingerprint: switchPlan.fingerprint });
      if (done.status === "succeeded") {
        setSwitchPlan(null);
        setSwitchPhase("idle");
        setSwitchOpen(false);
      } else {
        setSwitchError(done.error ?? "Switching the system failed.");
        setSwitchPhase("error");
      }
    } catch (e) {
      setSwitchError(errorMessage(e));
      setSwitchPhase("error");
    }
  };

  const closeSwitch = () => {
    if (switchPhase === "switching") return;
    setSwitchOpen(false);
  };

  const actionOf = (id: NixAction | null) => actions.find((a) => a.id === id);
  const commandOf = (id: NixAction | null) => {
    const action = actionOf(id);
    if (!action) return "";
    if (action.id !== "updateFlake") return action.command;
    const repo = status?.flake?.path.replace(/\/flake\.lock$/, "");
    return repo ? `nix flake update --flake ${repo}` : action.command;
  };

  const subtitle = !status
    ? "reading…"
    : !status.installed
      ? "not installed"
      : [flavors[status.flavor], status.version].filter(Boolean).join(" ");

  const run = async (action: NixAction) => {
    setPending(null);
    setError(null);
    try {
      await jobs.start({ type: "nix", action });
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  const system = status?.system ?? null;

  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Nix" subtitle={subtitle}>
        <Button
          size="sm"
          variant="outline"
          onClick={() => void nixQuery.refetch()}
          disabled={nixQuery.isFetching}
        >
          <RefreshCcw className={nixQuery.isFetching ? "size-3.5 animate-spin" : "size-3.5"} />
          <span className="max-sm:hidden">Refresh</span>
        </Button>
      </PageHeader>

      {error && <ApplyErrorBanner message={error} onDismiss={() => setError(null)} />}

      {nixQuery.isError ? (
        <ErrorState
          icon={<Snowflake />}
          title="Could not read nix"
          message={errorMessage(nixQuery.error)}
          action={
            <Button variant="outline" onClick={() => void nixQuery.refetch()}>
              Try again
            </Button>
          }
        />
      ) : nixQuery.isLoading ? (
        <LoadingState label="Reading nix…" />
      ) : status && !status.installed ? (
        <EmptyState icon={<Snowflake />} title="Nix is not installed">
          kitout does not install Nix. Its packages come from the repo&apos;s flake, applied with
          nix-darwin.
        </EmptyState>
      ) : status ? (
        <div className="flex-1 overflow-auto">
          <div className="mx-auto w-full max-w-5xl space-y-4 p-4 sm:p-5">
            <StatusStrip
              items={[
                { label: "Version", value: status.version ?? "—" },
                {
                  label: "Generation",
                  value:
                    system?.generation == null
                      ? "—"
                      : `${system.generation} / ${system.count} kept`,
                },
                { label: "Closure size", value: system?.size ?? "—" },
                { label: "Updated", value: date(system?.created ?? null) ?? "—" },
              ]}
            />

            <Card className="gap-0 py-0">
              <CardHeader className="gap-1 px-4 py-3">
                <CardTitle className="text-sm">System &amp; housekeeping</CardTitle>
                <CardDescription className="text-xs">
                  Installed by {flavors[status.flavor]} from the repo&apos;s flake; kitout reads
                  it, it does not write it.
                </CardDescription>
                <CardAction className="flex flex-wrap justify-end gap-1.5">
                  {status.flavor !== "nix" && (
                    <Button
                      size="sm"
                      disabled={jobRunning || switching || switchOpen}
                      onClick={() => void openSwitch()}
                    >
                      <ArrowUpCircle className="size-3.5" />
                      Switch system
                    </Button>
                  )}
                  {actions.map((a) => (
                    <Button
                      key={a.id}
                      size="sm"
                      variant="outline"
                      disabled={jobRunning || switching}
                      onClick={() => setPending(a.id)}
                    >
                      {a.label}
                    </Button>
                  ))}
                </CardAction>
              </CardHeader>
            </Card>

            {status.generations.length > 0 && (
              <Card className="gap-0 py-0">
                <CardHeader className="gap-1 border-b px-4 py-3 [.border-b]:pb-3">
                  <CardTitle className="text-sm">User profile generations</CardTitle>
                  <CardDescription className="text-xs">
                    From nix-env. The current one is what “Delete old generations” keeps.
                  </CardDescription>
                </CardHeader>
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead className="pl-4">Generation</TableHead>
                      <TableHead>Created</TableHead>
                      <TableHead className="pr-4 text-right">Status</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {status.generations.map((g) => (
                      <TableRow key={g.number}>
                        <TableCell className="pl-4 font-mono text-xs tabular-nums">{g.number}</TableCell>
                        <TableCell className="text-xs text-muted-foreground">{g.date}</TableCell>
                        <TableCell className="pr-4 text-right">
                          {g.current && <ToneBadge tone="success">current</ToneBadge>}
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              </Card>
            )}

            {status.packages.length > 0 && (
              <Card className="gap-0 py-0">
                <CardHeader className="gap-1 border-b px-4 py-3 [.border-b]:pb-3">
                  <CardTitle className="text-sm">Profile packages</CardTitle>
                  <CardDescription className="text-xs">
                    Installed with nix profile, outside the repo&apos;s flake.
                  </CardDescription>
                </CardHeader>
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead className="pl-4">Name</TableHead>
                      <TableHead>Version</TableHead>
                      <TableHead className="pr-4 text-right">Status</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {status.packages.map((p) => (
                      <TableRow key={p.name}>
                        <TableCell className="pl-4 font-mono text-xs">{p.name}</TableCell>
                        <TableCell className="text-xs text-muted-foreground">
                          {p.version ?? "—"}
                        </TableCell>
                        <TableCell className="pr-4 text-right">
                          {!p.active && <ToneBadge tone="warning">inactive</ToneBadge>}
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              </Card>
            )}

            {(status.flake?.inputs.length ?? 0) > 0 && (
              <Card className="gap-0 py-0">
                <CardHeader className="gap-1 border-b px-4 py-3 [.border-b]:pb-3">
                  <CardTitle className="text-sm">Flake inputs</CardTitle>
                  <CardDescription className="text-xs">
                    Locked versions in {status.flake!.path}/flake.lock.
                  </CardDescription>
                </CardHeader>
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead className="pl-4">Input</TableHead>
                      <TableHead>Source</TableHead>
                      <TableHead className="pr-4 text-right max-sm:hidden">Updated</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {status.flake!.inputs.map((input) => (
                      <TableRow key={input.name}>
                        <TableCell className="pl-4 font-mono text-xs">{input.name}</TableCell>
                        <TableCell className="whitespace-normal break-all font-mono text-xs text-muted-foreground">
                          {input.source}
                        </TableCell>
                        <TableCell className="pr-4 text-right text-xs text-muted-foreground max-sm:hidden">
                          {date(input.lastModified) ?? "—"}
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              </Card>
            )}
          </div>
        </div>
      ) : null}

      <RunCommandDialog
        open={pending !== null}
        onOpenChange={(open) => !open && setPending(null)}
        title={actionOf(pending)?.label ?? "Nix"}
        description={actionOf(pending)?.description}
        command={commandOf(pending)}
        destructive={actionOf(pending)?.destructive}
        onConfirm={() => pending && void run(pending)}
      />

      <Dialog open={switchOpen} onOpenChange={(open) => !open && closeSwitch()}>
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>Switch system</DialogTitle>
          </DialogHeader>
          {switching && (
            <ApplyProgressBar
              className="rounded-md border"
              label={
                currentJob?.label ??
                (switchPhase === "previewing" ? "Preview switch" : "Switch system")
              }
              progress={currentJob?.progress ?? null}
              onShowLog={() => jobs.setLogOpen(true)}
            />
          )}
          <div className="space-y-3 text-xs">
            {switchPhase === "previewing" && (
              <p className="text-muted-foreground">
                Building the system from the repo&apos;s flake and comparing it with the running
                one…
              </p>
            )}
            {switchError && (
              <Alert variant="destructive">
                <TriangleAlert className="size-4" />
                <AlertDescription>{switchError}</AlertDescription>
              </Alert>
            )}
            {switchPlan && (
              <>
                <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
                  <span className="font-mono">{switchPlan.flake}</span>
                  {switchPlan.currentGeneration != null && switchPlan.nextGeneration != null && (
                    <span>
                      generation {switchPlan.currentGeneration} → {switchPlan.nextGeneration}
                    </span>
                  )}
                  {switchPlan.sizeBefore && switchPlan.sizeAfter && (
                    <span>
                      closure {switchPlan.sizeBefore} → {switchPlan.sizeAfter}
                    </span>
                  )}
                </div>
                <CommandBlock command={switchPlan.command} />
                {switchPlan.warnings.length > 0 && (
                  <div className="space-y-1 rounded-md border border-warning-foreground/25 bg-warning px-3 py-2 text-warning-foreground">
                    {switchPlan.warnings.map((warning, idx) => (
                      <div key={idx} className="flex items-start gap-1.5">
                        <TriangleAlert className="mt-0.5 size-3.5 shrink-0" />
                        <span>{warning}</span>
                      </div>
                    ))}
                  </div>
                )}
                {switchPlan.upToDate ? (
                  <p className="text-muted-foreground">
                    Already running the system this repo builds.
                  </p>
                ) : switchPlan.changes.length === 0 ? (
                  <p className="text-muted-foreground">No package changes in the closure.</p>
                ) : (
                  <div className="overflow-hidden rounded-md border">
                    <div className="flex flex-wrap items-center gap-1.5 border-b bg-muted/40 px-2 py-1.5">
                      {changeOrder.map((kind) => {
                        const n = countChanges(switchPlan, kind);
                        if (n === 0) return null;
                        return (
                          <ToneBadge key={kind} tone={changeTones[kind]}>
                            {n} {changeLabels[kind]}
                          </ToneBadge>
                        );
                      })}
                    </div>
                    <div className="max-h-56 divide-y overflow-auto">
                      {orderedChanges(switchPlan).map((change, idx) => (
                        <div key={`${change.name}-${idx}`} className="flex items-baseline gap-2 px-2.5 py-1.5">
                          <div className="min-w-0 flex-1">
                            <span className="font-mono text-xs">{change.name}</span>
                            <span className="ml-2 text-muted-foreground">
                              {changeVersions(change.from, change.to)}
                            </span>
                          </div>
                          <ToneBadge tone={changeTones[change.kind]}>
                            {changeLabels[change.kind]}
                          </ToneBadge>
                          <span className="w-20 shrink-0 text-right font-mono text-xs tabular-nums text-muted-foreground">
                            {change.sizeDelta ?? ""}
                          </span>
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </>
            )}
          </div>
          <DialogFooter>
            {switchError && jobLines.length > 0 && (
              <Button size="sm" variant="ghost" onClick={() => jobs.setLogOpen(true)}>
                Log
              </Button>
            )}
            <Button
              size="sm"
              variant="ghost"
              disabled={switchPhase === "switching"}
              onClick={closeSwitch}
            >
              Close
            </Button>
            {switchPhase === "error" && (
              <Button size="sm" variant="outline" onClick={() => void openSwitch()}>
                Preview again
              </Button>
            )}
            {switchPhase === "preview" && switchPlan && !switchPlan.upToDate && (
              <Button size="sm" onClick={() => void applySwitch()}>
                {switchPlan.nextGeneration == null
                  ? "Switch system"
                  : `Switch to generation ${switchPlan.nextGeneration}`}
              </Button>
            )}
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
