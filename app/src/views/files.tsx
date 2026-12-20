import { FileText } from "lucide-solid";
import { For, Show } from "solid-js";
import { ActionBadge } from "../components/action";
import { EmptyState, PageHeader } from "../components/page";
import type { Plan } from "../lib/api";

export function FilesView(props: { plan: Plan | undefined }) {
  const items = () =>
    (props.plan?.items ?? []).filter(
      (i) => i.source || i.mode === "generated" || i.mode === "merge",
    );
  const sourceOf = (i: NonNullable<Plan["items"]>[number]) =>
    i.source ?? (i.mode === "merge" ? "merged" : "generated");
  return (
    <div class="flex h-full flex-col">
      <PageHeader title="Files" subtitle={`${items().length} managed`} />
      <Show
        when={items().length > 0}
        fallback={
          <EmptyState icon={<FileText />} title="No managed files yet">
            Add files to <span class="font-mono">loadout.yaml</span> to see them here.
          </EmptyState>
        }
      >
        <div class="flex-1 overflow-auto">
          <table class="w-full text-left">
            <thead class="sticky top-0 z-10 bg-background/95 text-[11px] text-muted-foreground backdrop-blur">
              <tr class="border-b">
                <th class="px-4 py-2 font-medium">Target</th>
                <th class="px-4 py-2 font-medium max-md:hidden">Source</th>
                <th class="px-4 py-2 font-medium max-md:hidden">Mode</th>
                <th class="px-4 py-2 font-medium max-md:hidden">Profile</th>
                <th class="px-4 py-2 font-medium">Status</th>
              </tr>
            </thead>
            <tbody class="divide-y">
              <For each={items()}>
                {(i) => (
                  <tr class="transition-colors hover:bg-accent/40">
                    <td class="selectable px-4 py-1.5 font-mono text-[12px]">
                      {i.target}
                      {/* The columns to the right fold in here on a narrow screen. */}
                      <div class="font-sans text-[11px] text-muted-foreground md:hidden">
                        {[sourceOf(i), i.mode, i.profile].filter(Boolean).join(" · ")}
                      </div>
                    </td>
                    <td class="selectable px-4 py-1.5 font-mono text-[12px] text-muted-foreground max-md:hidden">
                      {sourceOf(i)}
                    </td>
                    <td class="px-4 py-1.5 text-xs max-md:hidden">{i.mode}</td>
                    <td class="px-4 py-1.5 text-xs max-md:hidden">{i.profile}</td>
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
