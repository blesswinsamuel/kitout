import { createEffect, createMemo, createSignal, For, Show } from "solid-js";
import { ActionBadge } from "../components/action";
import { PageHeader } from "../components/page";
import { Tabs } from "../components/ui/tabs";
import type { PackageKind, Plan } from "../lib/api";

const groups: { kind: PackageKind; label: string }[] = [
  { kind: "formula", label: "Homebrew formulae" },
  { kind: "cask", label: "Homebrew casks" },
  { kind: "tap", label: "Homebrew taps" },
  { kind: "mas", label: "Mac App Store" },
  { kind: "mise", label: "mise tools" },
];

export function PackagesView(props: { plan: Plan | undefined }) {
  const items = () => props.plan?.packages ?? [];
  const pending = () => items().filter((i) => i.action !== "ok").length;

  const tabs = createMemo(() =>
    groups
      .map((g) => ({ ...g, rows: items().filter((i) => i.kind === g.kind) }))
      .filter((g) => g.rows.length > 0),
  );
  const [active, setActive] = createSignal<PackageKind | null>(null);

  createEffect(() => {
    const ids = tabs().map((t) => t.kind);
    if (!active() || !ids.includes(active() as PackageKind)) setActive(ids[0] ?? null);
  });

  const current = () => tabs().find((t) => t.kind === active());

  return (
    <div class="flex h-full flex-col">
      <PageHeader
        title="Packages"
        subtitle={pending() > 0 ? `${pending()} pending of ${items().length}` : `${items().length} managed`}
      />
      <Show
        when={tabs().length > 0}
        fallback={
          <div class="px-4 py-6 text-xs text-muted-foreground">
            No packages yet. Add <span class="font-mono">packages.brew</span> or{" "}
            <span class="font-mono">packages.mise</span> to a profile in loadout.yaml.
          </div>
        }
      >
        <Tabs
          value={active()}
          onChange={(id) => setActive(id as PackageKind)}
          tabs={tabs().map((t) => ({
            id: t.kind,
            label: t.label,
            count: t.rows.length,
            alert: t.rows.some((r) => r.action !== "ok"),
          }))}
        />
        <div class="flex-1 overflow-auto">
          <Show when={current()}>
            {(group) => (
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
                  <For each={group().rows}>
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
            )}
          </Show>
        </div>
      </Show>
    </div>
  );
}
