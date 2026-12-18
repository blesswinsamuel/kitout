import { For, Show } from "solid-js";
import { ActionBadge } from "../components/action";
import { PageHeader } from "../components/page";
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

  return (
    <div class="flex h-full flex-col">
      <PageHeader
        title="Packages"
        subtitle={pending() > 0 ? `${pending()} pending of ${items().length}` : `${items().length} managed`}
      />
      <div class="flex-1 overflow-auto">
        <For each={groups}>
          {(group) => {
            const rows = () => items().filter((i) => i.kind === group.kind);
            return (
              <Show when={rows().length > 0}>
                <div class="border-b">
                  <div class="bg-background px-4 py-2 text-[11px] font-medium text-muted-foreground">
                    {group.label} · {rows().length}
                  </div>
                  <table class="w-full text-left">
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
            );
          }}
        </For>
        <Show when={items().length === 0}>
          <div class="px-4 py-6 text-xs text-muted-foreground">
            No packages yet. Add <span class="font-mono">packages.brew</span> or{" "}
            <span class="font-mono">packages.mise</span> to a profile in loadout.yaml.
          </div>
        </Show>
      </div>
    </div>
  );
}
