import { FileText } from "lucide-solid";
import { For, Show } from "solid-js";
import { ActionBadge } from "../components/action";
import { EmptyState, PageHeader } from "../components/page";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "../components/ui/table";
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
            Add files to <span class="font-mono">kitout.yaml</span> to see them here.
          </EmptyState>
        }
      >
        <div class="flex-1 overflow-auto">
          <Table>
            <TableHeader class="sticky top-0 z-10 bg-background/95 backdrop-blur">
              <TableRow>
                <TableHead>Target</TableHead>
                <TableHead class="max-md:hidden">Source</TableHead>
                <TableHead class="max-md:hidden">Mode</TableHead>
                <TableHead class="max-md:hidden">Profile</TableHead>
                <TableHead>Status</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              <For each={items()}>
                {(i) => (
                  <TableRow>
                    <TableCell class="selectable whitespace-normal font-mono">
                      {i.target}
                      {/* The columns to the right fold in here on a narrow screen. */}
                      <div class="font-sans text-muted-foreground md:hidden">
                        {[sourceOf(i), i.mode, i.profile].filter(Boolean).join(" · ")}
                      </div>
                    </TableCell>
                    <TableCell class="selectable font-mono text-muted-foreground max-md:hidden">
                      {sourceOf(i)}
                    </TableCell>
                    <TableCell class="max-md:hidden">{i.mode}</TableCell>
                    <TableCell class="max-md:hidden">{i.profile}</TableCell>
                    <TableCell>
                      <ActionBadge action={i.action} />
                    </TableCell>
                  </TableRow>
                )}
              </For>
            </TableBody>
          </Table>
        </div>
      </Show>
    </div>
  );
}
