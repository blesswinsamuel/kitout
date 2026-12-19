import { createResource, createSignal, For, Show } from "solid-js";
import { RefreshCcw, Snowflake } from "lucide-solid";
import { ApplyLogDialog, ApplyProgressBar, useApplyLog } from "../components/apply-log";
import { EmptyState, PageHeader } from "../components/page";
import { Badge } from "../components/ui/badge";
import { Button } from "../components/ui/button";
import { Card, CardHeader } from "../components/ui/card";
import { Dialog } from "../components/ui/dialog";
import { api, errorMessage, type NixAction, type NixFlavor, type NixStatus } from "../lib/api";

const flavors: Record<NixFlavor, string> = {
  darwin: "nix-darwin",
  nixos: "NixOS",
  nix: "Nix",
};

const actions: { id: NixAction; label: string; description: string; command: string }[] = [
  {
    id: "collectGarbage",
    label: "Collect garbage",
    description:
      "Delete store paths that no profile, generation or other root points at. Everything still reachable is kept.",
    command: "nix store gc",
  },
  {
    id: "wipeGenerations",
    label: "Delete old generations",
    description:
      "Keep only the current user profile generation. Older generations can no longer be rolled back to.",
    command: "nix-env --delete-generations old",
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

function Stat(props: { label: string; children: string | number | null | undefined }) {
  return (
    <div>
      <div class="text-[11px] text-muted-foreground">{props.label}</div>
      <div class="tabular-nums">{props.children ?? "—"}</div>
    </div>
  );
}

export function NixView() {
  const [status, { refetch }] = createResource<NixStatus>(api.nixStatus);
  const [pending, setPending] = createSignal<NixAction | null>(null);
  const [running, setRunning] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const applyLog = useApplyLog();

  const actionOf = (id: NixAction | null) => actions.find((a) => a.id === id);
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
    applyLog.begin(actionOf(action)?.label ?? "Nix");
    try {
      await api.runNix(action, applyLog.onEvent);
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
          disabled={status.loading}
        >
          <RefreshCcw class={status.loading ? "animate-spin" : ""} />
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
        <div class="flex items-center justify-between gap-4 border-b bg-danger/10 px-4 py-2 text-xs text-danger">
          <span class="selectable">{error()}</span>
          <Button variant="ghost" size="sm" onClick={() => applyLog.setOpen(true)}>
            Log
          </Button>
        </div>
      </Show>
      <Show when={status.error}>
        {(err) => (
          <EmptyState icon={<Snowflake />} title="Could not read nix">
            <p class="selectable font-mono">{errorMessage(err())}</p>
          </EmptyState>
        )}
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
            <div class="flex-1 space-y-4 overflow-auto p-4">
              <Card>
                <CardHeader
                  title="System"
                  description={`Installed by ${flavors[s().flavor]} from the repo's flake; loadout reads it, it does not write it.`}
                >
                  <div class="flex shrink-0 gap-1.5 max-sm:w-full max-sm:flex-wrap">
                    <For each={actions}>
                      {(a) => (
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={running()}
                          onClick={() => setPending(a.id)}
                        >
                          {a.label}
                        </Button>
                      )}
                    </For>
                  </div>
                </CardHeader>
                <div class="grid grid-cols-2 gap-x-6 gap-y-2 px-4 py-3 text-xs sm:grid-cols-4">
                  <Stat label="Version">{s().version}</Stat>
                  <Stat label="Generation">
                    {system()?.generation == null
                      ? null
                      : `${system()!.generation} of ${system()!.count} kept`}
                  </Stat>
                  <Stat label="Closure size">{system()?.size}</Stat>
                  <Stat label="Updated">{date(system()?.created ?? null)}</Stat>
                </div>
              </Card>

              <Show when={s().generations.length > 0}>
                <Card>
                  <CardHeader
                    title="User profile generations"
                    description="From nix-env. The current one is what “Delete old generations” keeps."
                  />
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
                                <Badge tone="success">current</Badge>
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
                <Card>
                  <CardHeader
                    title="Profile packages"
                    description="Installed with nix profile, outside the repo's flake."
                  />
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
                                <Badge tone="warning">inactive</Badge>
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
                <Card>
                  <CardHeader
                    title="Flake inputs"
                    description={`Locked versions in ${s().flake!.path}/flake.lock.`}
                  />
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
          </Show>
        )}
      </Show>

      <Dialog
        open={pending() !== null}
        title={actionOf(pending())?.label ?? "Nix"}
        onClose={() => setPending(null)}
      >
        <div class="space-y-3 p-4 text-xs">
          <p>{actionOf(pending())?.description}</p>
          <p class="font-mono text-[11px] text-muted-foreground">{actionOf(pending())?.command}</p>
          <div class="flex justify-end gap-2 pt-1">
            <Button size="sm" variant="ghost" onClick={() => setPending(null)}>
              Cancel
            </Button>
            <Button
              size="sm"
              variant="destructive"
              onClick={() => {
                const action = pending();
                if (action) run(action);
              }}
            >
              Run
            </Button>
          </div>
        </div>
      </Dialog>

      <ApplyLogDialog
        open={applyLog.open()}
        title={`${applyLog.progress()?.label ?? "Nix"} log`}
        lines={applyLog.log()}
        onClose={() => applyLog.setOpen(false)}
      />
    </div>
  );
}
