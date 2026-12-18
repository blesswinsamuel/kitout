import { createEffect, createMemo, createSignal, For, Show } from "solid-js";
import { ActionBadge } from "../components/action";
import { PageHeader } from "../components/page";
import { SegmentedTabs, Tabs } from "../components/ui/tabs";
import type { PackageKind, Plan } from "../lib/api";

const backends: { id: string; label: string; kinds: PackageKind[] }[] = [
  { id: "brew", label: "Homebrew", kinds: ["formula", "cask", "tap"] },
  { id: "mas", label: "Mac App Store", kinds: ["mas"] },
  { id: "mise", label: "mise", kinds: ["mise"] },
];

const kindLabels: Record<PackageKind, string> = {
  formula: "Formulae",
  cask: "Casks",
  tap: "Taps",
  mas: "Apps",
  mise: "Tools",
};

export function PackagesView(props: { plan: Plan | undefined }) {
  const items = () => props.plan?.packages ?? [];
  const pending = () => items().filter((i) => i.action !== "ok").length;
  const rowsOf = (kinds: PackageKind[]) => items().filter((i) => kinds.includes(i.kind));
  const alertOf = (kinds: PackageKind[]) => rowsOf(kinds).some((i) => i.action !== "ok");

  const activeBackends = createMemo(() => backends.filter((b) => rowsOf(b.kinds).length > 0));
  const [backend, setBackend] = createSignal<string | null>(null);

  createEffect(() => {
    const ids = activeBackends().map((b) => b.id);
    if (!backend() || !ids.includes(backend() as string)) setBackend(ids[0] ?? null);
  });

  const currentBackend = () => activeBackends().find((b) => b.id === backend());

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

  return (
    <div class="flex h-full flex-col">
      <PageHeader
        title="Packages"
        subtitle={pending() > 0 ? `${pending()} pending of ${items().length}` : `${items().length} managed`}
      />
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
          onChange={setBackend}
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
              <For each={rows()}>
                {(i) => (
                  <tr class="hover:bg-accent/40">
                    <td class="selectable px-4 py-1.5 font-mono text-[12px]">
                      {i.name}
                      <Show when={i.reason}>
                        <div class="text-[11px] text-muted-foreground">{i.reason}</div>
                      </Show>
                    </td>
                    <td class="px-4 py-1.5 text-xs text-muted-foreground">{i.version}</td>
                    <td class="px-4 py-1.5 text-xs">{i.profile}</td>
                    <td class="px-4 py-1.5">
                      <ActionBadge action={i.action} />
                    </td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </Show>
    </div>
  );
}
