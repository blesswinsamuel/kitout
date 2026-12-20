import { createResource, createSignal, For, Show } from "solid-js";
import { ArrowUpCircle, RefreshCcw, Snowflake, TriangleAlert } from "lucide-solid";
import {
  ApplyErrorBanner,
  ApplyLogDialog,
  ApplyProgressBar,
  useApplyLog,
} from "../components/apply-log";
import { Banner } from "../components/banner";
import { EmptyState, ErrorState, LoadingState, PageHeader } from "../components/page";
import { CommandBlock, RunCommandDialog } from "../components/run-command-dialog";
import { Alert, AlertDescription } from "../components/ui/alert";
import { Badge } from "../components/ui/badge";
import { Button } from "../components/ui/button";
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "../components/ui/card";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "../components/ui/dialog";
import {
  api,
  errorMessage,
  type ClosureChangeKind,
  type NixAction,
  type NixFlavor,
  type NixStatus,
  type NixSwitchPlan,
} from "../lib/api";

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

const changeBadges: Record<ClosureChangeKind, "success-light" | "destructive-light" | "warning-light"> = {
  added: "success-light",
  removed: "destructive-light",
  changed: "warning-light",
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

function Stat(props: { label: string; children: string | number | null | undefined }) {
  return (
    <div>
      <div class="text-[11px] text-muted-foreground">{props.label}</div>
      <div class="tabular-nums">{props.children ?? "—"}</div>
    </div>
  );
}

interface NixState {
  status: NixStatus | null;
  error: string | null;
}

export function NixView() {
  const [state, { refetch }] = createResource(async (): Promise<NixState> => {
    try {
      return { status: await api.nixStatus(), error: null };
    } catch (e) {
      return { status: null, error: errorMessage(e) };
    }
  });
  const status = () => state()?.status ?? undefined;
  const statusError = () => state()?.error ?? null;
  const loading = () => state.loading;
  const [pending, setPending] = createSignal<NixAction | null>(null);
  const [running, setRunning] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [notice, setNotice] = createSignal<string | null>(null);
  const applyLog = useApplyLog();

  const [switchOpen, setSwitchOpen] = createSignal(false);
  const [switchPhase, setSwitchPhase] = createSignal<
    "idle" | "previewing" | "preview" | "switching" | "error"
  >("idle");
  const [switchPlan, setSwitchPlan] = createSignal<NixSwitchPlan | null>(null);
  const [switchError, setSwitchError] = createSignal<string | null>(null);
  const switchLog = useApplyLog();
  const switching = () => switchPhase() === "previewing" || switchPhase() === "switching";

  const openSwitch = async () => {
    setNotice(null);
    setError(null);
    setSwitchPlan(null);
    setSwitchError(null);
    setSwitchPhase("previewing");
    setSwitchOpen(true);
    switchLog.begin("Preview switch");
    try {
      const plan = await api.nixPlanSwitch(switchLog.onEvent);
      setSwitchPlan(plan);
      setSwitchPhase("preview");
    } catch (e) {
      setSwitchError(errorMessage(e));
      setSwitchPhase("error");
    }
  };

  const applySwitch = async () => {
    const plan = switchPlan();
    if (!plan) return;
    setSwitchError(null);
    setSwitchPhase("switching");
    switchLog.begin("Switch system");
    try {
      await api.nixSwitch(plan.fingerprint, switchLog.onEvent);
      setSwitchOpen(false);
      switchLog.reset();
      setNotice(
        plan.nextGeneration == null
          ? "Switched to the system the repo builds."
          : `Switched to generation ${plan.nextGeneration}.`,
      );
      await refetch();
    } catch (e) {
      setSwitchError(errorMessage(e));
      setSwitchPhase("error");
    }
  };

  const closeSwitch = () => {
    if (switchPhase() === "switching") return;
    setSwitchOpen(false);
  };

  const actionOf = (id: NixAction | null) => actions.find((a) => a.id === id);
  const commandOf = (id: NixAction | null) => {
    const action = actionOf(id);
    if (!action) return "";
    if (action.id !== "updateFlake") return action.command;
    const repo = status()?.flake?.path.replace(/\/flake\.lock$/, "");
    return repo ? `nix flake update --flake ${repo}` : action.command;
  };
  const system = () => status()?.system ?? null;

  const subtitle = () => {
    const s = status();
    if (!s) return "reading…";
    if (!s.installed) return "not installed";
    return [flavors[s.flavor], s.version].filter(Boolean).join(" ");
  };

  const run = async (action: NixAction) => {
    setPending(null);
    setRunning(true);
    setError(null);
    setNotice(null);
    applyLog.begin(actionOf(action)?.label ?? "Nix");
    try {
      await api.runNix(action, applyLog.onEvent);
      if (action === "updateFlake") {
        setNotice("Flake inputs updated. Switch the system to apply them.");
      }
      await refetch();
    } catch (e) {
      applyLog.push({ kind: "error", text: errorMessage(e) });
      setError(errorMessage(e));
    } finally {
      setRunning(false);
    }
  };

  return (
    <div class="flex h-full flex-col">
      <PageHeader title="Nix" subtitle={subtitle()}>
        <Button
          size="sm"
          variant="outline"
          onClick={() => refetch()}
          disabled={loading()}
        >
          <RefreshCcw class={loading() ? "animate-spin" : ""} />
          Refresh
        </Button>
      </PageHeader>
      <Show when={running()}>
        <ApplyProgressBar
          title="Running"
          progress={applyLog.progress()}
          onShowLog={() => applyLog.setOpen(true)}
        />
      </Show>
      <Show when={error()}>
        {(message) => (
          <ApplyErrorBanner
            message={message()}
            onShowLog={() => applyLog.setOpen(true)}
            onDismiss={() => setError(null)}
          />
        )}
      </Show>
      <Show when={notice()}>
        <Banner
          tone="success"
          actions={
            <Button variant="ghost" size="sm" onClick={() => setNotice(null)}>
              Dismiss
            </Button>
          }
        >
          {notice()}
        </Banner>
      </Show>
      <Show when={statusError()}>
        {(err) => (
          <ErrorState
            icon={<Snowflake />}
            title="Could not read nix"
            message={err()}
            action={
              <Button variant="outline" onClick={() => void refetch()}>
                Try again
              </Button>
            }
          />
        )}
      </Show>
      <Show when={!state() && loading()}>
        <LoadingState label="Reading nix…" />
      </Show>
      <Show when={status()}>
        {(s) => (
          <Show
            when={s().installed}
            fallback={
              <EmptyState icon={<Snowflake />} title="Nix is not installed">
                loadout does not install Nix. Its packages come from the repo's flake, applied
                with nix-darwin.
              </EmptyState>
            }
          >
            <div class="flex-1 overflow-auto">
              <div class="mx-auto w-full max-w-5xl space-y-4 p-4 sm:p-5">
              <Card class="gap-0">
                <CardHeader class="border-b">
                  <CardTitle>System</CardTitle>
                  <CardDescription>
                    Installed by {flavors[s().flavor]} from the repo's flake; loadout reads it, it
                    does not write it.
                  </CardDescription>
                  <CardAction class="flex flex-wrap justify-end gap-1.5">
                    <Show when={s().flavor !== "nix"}>
                      <Button
                        size="sm"
                        disabled={running() || switching() || switchOpen()}
                        onClick={openSwitch}
                      >
                        <ArrowUpCircle />
                        Switch system
                      </Button>
                    </Show>
                    <For each={actions}>
                      {(a) => (
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={running() || switching()}
                          onClick={() => setPending(a.id)}
                        >
                          {a.label}
                        </Button>
                      )}
                    </For>
                  </CardAction>
                </CardHeader>
                <CardContent class="grid grid-cols-2 gap-x-6 gap-y-2 text-xs sm:grid-cols-4">
                  <Stat label="Version">{s().version}</Stat>
                  <Stat label="Generation">
                    {system()?.generation == null
                      ? null
                      : `${system()!.generation} of ${system()!.count} kept`}
                  </Stat>
                  <Stat label="Closure size">{system()?.size}</Stat>
                  <Stat label="Updated">{date(system()?.created ?? null)}</Stat>
                </CardContent>
              </Card>

              <Show when={s().generations.length > 0}>
                <Card class="gap-0">
                  <CardHeader class="border-b">
                    <CardTitle>User profile generations</CardTitle>
                    <CardDescription>
                      From nix-env. The current one is what “Delete old generations” keeps.
                    </CardDescription>
                  </CardHeader>
                  <table class="w-full text-left">
                    <thead class="text-[11px] text-muted-foreground">
                      <tr class="border-b">
                        <th class="px-4 py-1.5 font-medium">Generation</th>
                        <th class="px-4 py-1.5 font-medium">Created</th>
                        <th class="px-4 py-1.5 font-medium">Status</th>
                      </tr>
                    </thead>
                    <tbody class="divide-y">
                      <For each={s().generations}>
                        {(g) => (
                          <tr class="hover:bg-accent/40">
                            <td class="px-4 py-1.5 font-mono text-[12px] tabular-nums">
                              {g.number}
                            </td>
                            <td class="px-4 py-1.5 text-xs text-muted-foreground">{g.date}</td>
                            <td class="px-4 py-1.5">
                              <Show when={g.current}>
                                <Badge variant="success-light">current</Badge>
                              </Show>
                            </td>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </table>
                </Card>
              </Show>

              <Show when={s().packages.length > 0}>
                <Card class="gap-0">
                  <CardHeader class="border-b">
                    <CardTitle>Profile packages</CardTitle>
                    <CardDescription>Installed with nix profile, outside the repo's flake.</CardDescription>
                  </CardHeader>
                  <table class="w-full text-left">
                    <thead class="text-[11px] text-muted-foreground">
                      <tr class="border-b">
                        <th class="px-4 py-1.5 font-medium">Name</th>
                        <th class="px-4 py-1.5 font-medium">Version</th>
                        <th class="px-4 py-1.5 font-medium">Status</th>
                      </tr>
                    </thead>
                    <tbody class="divide-y">
                      <For each={s().packages}>
                        {(p) => (
                          <tr class="hover:bg-accent/40">
                            <td class="px-4 py-1.5 font-mono text-[12px]">{p.name}</td>
                            <td class="px-4 py-1.5 text-xs text-muted-foreground">
                              {p.version ?? "—"}
                            </td>
                            <td class="px-4 py-1.5">
                              <Show when={!p.active}>
                                <Badge variant="warning-light">inactive</Badge>
                              </Show>
                            </td>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </table>
                </Card>
              </Show>

              <Show when={(s().flake?.inputs.length ?? 0) > 0}>
                <Card class="gap-0">
                  <CardHeader class="border-b">
                    <CardTitle>Flake inputs</CardTitle>
                    <CardDescription>Locked versions in {s().flake!.path}/flake.lock.</CardDescription>
                  </CardHeader>
                  <table class="w-full text-left">
                    <thead class="text-[11px] text-muted-foreground">
                      <tr class="border-b">
                        <th class="px-4 py-1.5 font-medium">Input</th>
                        <th class="px-4 py-1.5 font-medium">Source</th>
                        <th class="px-4 py-1.5 font-medium">Updated</th>
                      </tr>
                    </thead>
                    <tbody class="divide-y">
                      <For each={s().flake?.inputs ?? []}>
                        {(input) => (
                          <tr class="hover:bg-accent/40">
                            <td class="px-4 py-1.5 font-mono text-[12px]">{input.name}</td>
                            <td class="selectable px-4 py-1.5 font-mono text-[12px] break-all text-muted-foreground">
                              {input.source}
                            </td>
                            <td class="px-4 py-1.5 text-xs text-muted-foreground">
                              {date(input.lastModified) ?? "—"}
                            </td>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </table>
                </Card>
              </Show>
              </div>
            </div>
          </Show>
        )}
      </Show>

      <RunCommandDialog
        open={pending() !== null}
        onOpenChange={(open) => {
          if (!open) setPending(null);
        }}
        title={actionOf(pending())?.label ?? "Nix"}
        description={actionOf(pending())?.description}
        command={commandOf(pending())}
        destructive={actionOf(pending())?.destructive}
        onConfirm={() => {
          const action = pending();
          if (action) void run(action);
        }}
      />

      <Dialog
        open={switchOpen()}
        onOpenChange={(open) => {
          if (!open) closeSwitch();
        }}
      >
        <DialogContent class="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>Switch system</DialogTitle>
          </DialogHeader>
          <Show when={switching()}>
            <ApplyProgressBar
              class="rounded-md border"
              title={switchPhase() === "previewing" ? "Building" : "Switching"}
              progress={switchLog.progress()}
              onShowLog={() => switchLog.setOpen(true)}
            />
          </Show>
          <div class="space-y-3 text-xs">
            <Show when={switchPhase() === "previewing"}>
              <p class="text-muted-foreground">
                Building the system from the repo's flake and comparing it with the running one…
              </p>
            </Show>
            <Show when={switchError()}>
              <Alert variant="destructive" class="selectable">
                <TriangleAlert />
                <AlertDescription>{switchError()}</AlertDescription>
              </Alert>
            </Show>
            <Show when={switchPlan()}>
              {(plan) => (
                <>
                  <div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px] text-muted-foreground">
                    <span class="selectable font-mono">{plan().flake}</span>
                    <Show
                      when={
                        plan().currentGeneration != null && plan().nextGeneration != null
                      }
                    >
                      <span>
                        generation {plan().currentGeneration} → {plan().nextGeneration}
                      </span>
                    </Show>
                    <Show when={plan().sizeBefore && plan().sizeAfter}>
                      <span>
                        closure {plan().sizeBefore} → {plan().sizeAfter}
                      </span>
                    </Show>
                  </div>
                  <CommandBlock command={plan().command} />
                  <Show when={plan().warnings.length > 0}>
                    <div class="space-y-1 rounded-md border border-warning-foreground/25 bg-warning px-3 py-2 text-warning-foreground">
                      <For each={plan().warnings}>
                        {(warning) => (
                          <div class="flex items-start gap-1.5">
                            <TriangleAlert class="mt-0.5 size-3.5 shrink-0" />
                            <span class="selectable">{warning}</span>
                          </div>
                        )}
                      </For>
                    </div>
                  </Show>
                  <Show
                    when={plan().upToDate}
                    fallback={
                      <Show
                        when={plan().changes.length > 0}
                        fallback={
                          <p class="text-muted-foreground">No package changes in the closure.</p>
                        }
                      >
                        <div class="overflow-hidden rounded-md border">
                          <div class="flex flex-wrap items-center gap-1.5 border-b bg-muted/40 px-2 py-1.5">
                            <For each={changeOrder}>
                              {(kind) => (
                                <Show when={countChanges(plan(), kind) > 0}>
                                  <Badge variant={changeBadges[kind]}>
                                    {countChanges(plan(), kind)} {changeLabels[kind]}
                                  </Badge>
                                </Show>
                              )}
                            </For>
                          </div>
                          <div class="max-h-56 divide-y overflow-auto">
                            <For each={orderedChanges(plan())}>
                              {(change) => (
                                <div class="flex items-baseline gap-2 px-2 py-1">
                                  <div class="min-w-0 flex-1">
                                    <span class="font-mono text-[12px]">{change.name}</span>
                                    <span class="ml-2 text-muted-foreground">
                                      {changeVersions(change.from, change.to)}
                                    </span>
                                  </div>
                                  <Badge variant={changeBadges[change.kind]}>
                                    {changeLabels[change.kind]}
                                  </Badge>
                                  <span class="w-20 shrink-0 text-right font-mono text-[11px] tabular-nums text-muted-foreground">
                                    {change.sizeDelta ?? ""}
                                  </span>
                                </div>
                              )}
                            </For>
                          </div>
                        </div>
                      </Show>
                    }
                  >
                    <p class="text-muted-foreground">
                      Already running the system this repo builds.
                    </p>
                  </Show>
                </>
              )}
            </Show>
          </div>
          <DialogFooter>
            <Show when={switchError() && switchLog.log().length > 0}>
              <Button size="sm" variant="ghost" onClick={() => switchLog.setOpen(true)}>
                Log
              </Button>
            </Show>
            <Button
              size="sm"
              variant="ghost"
              disabled={switchPhase() === "switching"}
              onClick={closeSwitch}
            >
              Close
            </Button>
            <Show when={switchPhase() === "error"}>
              <Button size="sm" variant="outline" onClick={openSwitch}>
                Preview again
              </Button>
            </Show>
            <Show when={switchPhase() === "preview" && switchPlan() && !switchPlan()!.upToDate}>
              <Button size="sm" onClick={applySwitch}>
                {switchPlan()!.nextGeneration == null
                  ? "Switch system"
                  : `Switch to generation ${switchPlan()!.nextGeneration}`}
              </Button>
            </Show>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <ApplyLogDialog
        open={applyLog.open()}
        title={`${applyLog.progress()?.label ?? "Nix"} log`}
        lines={applyLog.log()}
        onClose={() => applyLog.setOpen(false)}
      />
      <ApplyLogDialog
        open={switchLog.open()}
        title={`${switchLog.progress()?.label ?? "Switch"} log`}
        lines={switchLog.log()}
        onClose={() => switchLog.setOpen(false)}
      />
    </div>
  );
}
